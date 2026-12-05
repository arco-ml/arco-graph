"""The real worker's hydration protocol and checkpoint invalidation, without downloading a model."""
import base64
from collections import Counter
import hashlib
from importlib.util import module_from_spec, spec_from_file_location
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import numpy as np


SPEC = spec_from_file_location("arco_test_e5_worker",
                               Path(__file__).resolve().parents[2] / "arco-graphd/src/semantic_worker.py")
worker = module_from_spec(SPEC)
SPEC.loader.exec_module(worker)


class Model:
    def __init__(self):
        self.encodes = Counter()

    def encode(self, texts, *, prompt, **kwargs):
        scalar = isinstance(texts, str)
        rows = [texts] if scalar else texts
        self.encodes.update((prompt, text) for text in rows)
        result = np.asarray([[1, 1 + hashlib.sha256(text.encode()).digest()[0]]
                             for text in rows], dtype=np.float32)
        return result[0] if scalar else result


def restarted(namespace):
    e = worker.Encoder.__new__(worker.Encoder)
    e.model = Model()
    e.identity = (namespace, 2)
    e.clear()
    return e


class Transport:
    """Rust owns the cache keyed by namespace + text; the worker requests visible positions."""
    def __init__(self):
        self.records = {}
        self.frames = []

    def request(self, encoder, passages, question="question"):
        def exchange(frame):
            self.frames.append(frame)
            if "lookup" in frame:
                nonlocal namespace
                namespace = frame["namespace"]
                return {"rows": [self.records.get((namespace, passages[i])) for i in frame["lookup"]]}
            for i, payload in frame["store"]:
                self.records[namespace, passages[i]] = payload
            return {"stored": True}
        namespace = None
        return encoder.rank(question, passages, len(passages), exchange)


class WorkerPersistenceTests(unittest.TestCase):
    def test_interrupted_population_resumes_at_the_missing_block(self):
        cache = Transport()
        texts = [f"passage {i}" for i in range(worker.CACHE_BLOCK + 3)]
        first = restarted("model")
        encode_rows = first.encode_rows

        def interrupt_after_one_block(passages):
            if len(passages) < worker.CACHE_BLOCK:
                raise RuntimeError("interrupted fixture")
            return encode_rows(passages)

        with patch.object(first, "encode_rows", side_effect=interrupt_after_one_block), \
                self.assertRaises(RuntimeError):
            cache.request(first, texts)
        self.assertEqual(len(cache.records), worker.CACHE_BLOCK)
        second = restarted("model")
        ranked = cache.request(second, texts)
        encoded = {t for (prompt, t) in second.model.encodes if prompt == worker.PASSAGE_PROMPT}
        self.assertEqual(encoded, set(texts[worker.CACHE_BLOCK:]))
        self.assertEqual(ranked, Transport().request(restarted("model"), texts))

    def test_blocks_reopen_edits_duplicates_and_reader_views(self):
        cache = Transport()
        a = restarted("model_1")
        texts = ["text-" + str(i) for i in range(90)] + ["text-0"]
        ranked = cache.request(a, texts)
        self.assertEqual([len(x["lookup"]) for x in cache.frames if "lookup" in x], [64, 26])
        self.assertEqual(sum(a.model.encodes[worker.PASSAGE_PROMPT, t] for t in set(texts)), 90)
        b = restarted("model_1")
        self.assertEqual(cache.request(b, texts), ranked)
        self.assertEqual(b.model.encodes, {(worker.QUERY_PROMPT, "question"): 1})
        frame_count = len(cache.frames)
        self.assertEqual(cache.request(b, list(reversed(texts)))[0][1], ranked[0][1])
        self.assertEqual(len(cache.frames), frame_count)
        cache.request(b, ["visible", "private"])
        self.assertEqual(cache.request(b, []), [])
        result = cache.request(b, ["visible", "visible"])
        self.assertEqual([i for i, _ in result], [0, 1])
        self.assertEqual(b.model.encodes[worker.PASSAGE_PROMPT, "visible"], 1)
        self.assertEqual(b.model.encodes[worker.PASSAGE_PROMPT, "private"], 1)
        self.assertTrue(all(k[1] != "question" for k in cache.records))
        c = restarted("model_2")
        self.assertEqual(cache.request(c, texts), ranked)
        self.assertEqual(sum(c.model.encodes[worker.PASSAGE_PROMPT, t] for t in set(texts)), 90)

    def test_cache_value_validation_recovers_by_computing_only_the_bad_row(self):
        cache = Transport()
        texts = ["safe", "repair"]
        target = cache.request(restarted("model"), texts)
        key = ("model", "repair")
        invalid = [None, "bad!", "!" * 12, base64.b64encode(b"tiny").decode()]
        for vector in ([float("nan"), 0], [1e30, 0], [0, 0]):
            invalid.append(base64.b64encode(np.asarray(vector, dtype="<f4")).decode())
        for bad in invalid:
            with self.subTest(value=bad):
                cache.records[key] = bad
                e = restarted("model")
                self.assertEqual(cache.request(e, texts), target)
                self.assertEqual(e.model.encodes[worker.PASSAGE_PROMPT, "repair"], 1)
                self.assertEqual(e.model.encodes[worker.PASSAGE_PROMPT, "safe"], 0)
                self.assertNotEqual(cache.records[key], bad)

    def test_invalid_fresh_vectors_are_never_published(self):
        e = restarted("model")
        e.model.encode = lambda *a, **k: np.zeros((1, 2), dtype="float32")
        cache = Transport()
        with self.assertRaises(ValueError):
            cache.request(e, ["broken"])
        self.assertEqual(cache.records, {})


class Transformer:
    pass


class CheckpointTests(unittest.TestCase):
    def test_incomplete_cache_metadata_falls_back_to_ram_after_successful_model_load(self):
        stub = SimpleNamespace(SentenceTransformer=lambda *args, **kwargs: Model())
        with patch.dict(sys.modules, {"sentence_transformers": stub}):
            with patch.object(worker, "checkpoint_files", side_effect=ValueError("incomplete")):
                e = worker.Encoder("fixture", persistent=True)
            self.assertIsNone(e.identity)
            self.assertEqual(e.rank("query", ["a"], 1)[0][0], 0)
            with patch.object(worker, "checkpoint_files", return_value={"metadata": ()}), \
                    patch.object(worker, "cache_identity", side_effect=ImportError("version unknown")):
                self.assertIsNone(worker.Encoder("fixture", persistent=True).identity)
            with patch.object(worker, "checkpoint_files", return_value={"metadata": ()}), \
                    patch.object(worker, "cache_identity", side_effect=worker.CheckpointChanged()):
                with self.assertRaises(worker.CheckpointChanged):
                    worker.Encoder("fixture", persistent=True)

    def identity(self, root, before=None, runtime="version", tokenizer="tokenizer"):
        model = SimpleNamespace(
            dtype="torch.float32", max_seq_length=16, children=lambda: [Transformer()],
            tokenizer=SimpleNamespace(is_fast=True, backend_tokenizer=SimpleNamespace(to_str=lambda: tokenizer)),
            get_sentence_embedding_dimension=lambda: 2)
        torch = SimpleNamespace(float32="torch.float32", get_num_threads=lambda: 2,
                                get_float32_matmul_precision=lambda: "high",
                                __config__=SimpleNamespace(show=lambda: "test build"),
                                backends=SimpleNamespace(cpu=SimpleNamespace(get_cpu_capability=lambda: "CPU")))
        modules = SimpleNamespace(Transformer=Transformer, Pooling=type("Pooling", (), {}),
                                  Normalize=type("Normalize", (), {}))
        with patch.dict(sys.modules, {"torch": torch, "sentence_transformers.models": modules}), \
                patch.object(worker, "version", return_value=runtime):
            return worker.cache_identity(root, model, worker.checkpoint_files(root) if before is None else before)

    def fixture(self, path):
        path.mkdir()
        (path / "1_Pooling").mkdir()
        (path / "model.safetensors.index.json").write_text(json.dumps({"weight_map": {"a": "shard.a"}}))
        (path / "shard.a").write_bytes(b"test weight")
        (path / "tokenizer.json").write_bytes(b"test tokenizer")
        (path / "modules.json").write_text(json.dumps([{"path": ""}, {"path": "1_Pooling"}]))
        (path / "1_Pooling/config.json").write_bytes(b"test pooling")
        return path

    def test_namespace_uses_contents_and_runtime_instead_of_local_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            a = self.fixture(Path(tmp) / "first")
            b = self.fixture(Path(tmp) / "moved")
            original = self.identity(a)
            self.assertIsNotNone(original)
            self.assertEqual(self.identity(b), original)
            (b / "benchmark-results.json").write_text("{}")
            self.assertEqual(self.identity(b), original)
            for relative in ("shard.a", "tokenizer.json", "1_Pooling/config.json"):
                with self.subTest(relative=relative):
                    file = b / relative
                    data = file.read_bytes()
                    file.write_bytes(bytes((x ^ 1 for x in data)))
                    self.assertNotEqual(self.identity(b), original)
                    file.write_bytes(data)
            self.assertNotEqual(self.identity(b, runtime="new"), original)
            self.assertNotEqual(self.identity(b, tokenizer="changed"), original)
            with patch.object(worker, "CACHE_FORMAT", "new"):
                self.assertNotEqual(self.identity(b), original)

    def test_changed_during_load_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.fixture(Path(tmp) / "checkpoint")
            before = worker.checkpoint_files(root)
            (root / "shard.a").write_bytes(b"replaced after initialization")
            with self.assertRaisesRegex(worker.CheckpointChanged, "changed"):
                self.identity(root, before=before)


if __name__ == "__main__":
    unittest.main()
