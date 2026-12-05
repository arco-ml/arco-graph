"""Embedded JSON-lines worker. Only the owning arco-graphd process talks to it."""
import base64
import binascii
import hashlib
from importlib.metadata import version
import json
from pathlib import Path
import platform
import sys


PASSAGE_PROMPT = "passage: "
QUERY_PROMPT = "query: "
CACHE_BLOCK = 64
MAX_DIMENSION = 4096
# Bump this when passage preprocessing, pooling, precision or normalization changes.
CACHE_FORMAT = "arco-e5-passage/f32le-v1"


class CheckpointChanged(RuntimeError):
    pass


def checkpoint_files(root):
    """Fingerprint inputs to the standard local HF transformer and pooling pipeline."""
    modules_file = root / "modules.json"
    directories = {root}
    if modules_file.is_file():
        for module in json.loads(modules_file.read_bytes()):
            path = Path(module["path"])
            if path.is_absolute() or ".." in path.parts:
                return {}
            directories.add(root / path)
    names = {"modules.json", "config.json", "config_sentence_transformers.json",
             "tokenizer.json", "tokenizer_config.json", "special_tokens_map.json",
             "added_tokens.json", "merges.txt", "vocab.txt", "vocab.json"}
    files = set()
    for directory in directories:
        if not directory.is_dir() or (directory / "adapter_config.json").exists():
            return {}
        for file in directory.iterdir():
            if not file.is_file():
                continue
            if (file.name in names or file.match("sentence_*_config.json")
                    or file.suffix in {".model", ".safetensors"} or file.match("pytorch_model*.bin")):
                files.add(file)
            elif file.name in {"model.safetensors.index.json", "pytorch_model.bin.index.json"}:
                files.add(file)
                for shard in set(json.loads(file.read_bytes())["weight_map"].values()):
                    path = Path(shard)
                    if path.is_absolute() or ".." in path.parts:
                        return {}
                    files.add(directory / path)
    if not any(f.name == "tokenizer.json" for f in files) or not any(
            f.suffix in {".safetensors", ".bin"} or f.name.endswith(".index.json") for f in files):
        return {}
    # Do not include timestamps/inodes in the identity. Compare them across loading and
    # hashing to reject a checkpoint replaced during either operation, even under a symlink.
    result = {}
    for file in sorted(files):
        s = file.stat()
        result[file] = (s.st_dev, s.st_ino, s.st_size, s.st_mtime_ns, s.st_ctime_ns)
    return result


def cache_identity(root, model, before):
    import torch

    if not before or not model.tokenizer.is_fast or model.dtype != torch.float32:
        return None
    from sentence_transformers.models import Normalize, Pooling, Transformer
    if not all(type(layer) in (Transformer, Pooling, Normalize) for layer in model.children()):
        return None
    dimension = model.get_sentence_embedding_dimension()
    if not isinstance(dimension, int) or not 1 <= dimension <= MAX_DIMENSION:
        return None
    fingerprint = []
    for path in before:
        digest = hashlib.sha256()
        with path.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
        fingerprint.append((path.relative_to(root).as_posix(), digest.hexdigest()))
    if before != checkpoint_files(root):
        raise CheckpointChanged("checkpoint changed during initialization")
    # CPU kernels, tokenizer implementation and max sequence length can affect results
    # even with byte-identical weights. Keep checkpoints on different runtimes distinct.
    tokenizer = hashlib.sha256(model.tokenizer.backend_tokenizer.to_str().encode()).hexdigest()
    settings = [CACHE_FORMAT, PASSAGE_PROMPT, QUERY_PROMPT, "cpu", dimension, model.max_seq_length,
                str(model.dtype), platform.system(), platform.release(), platform.machine(),
                platform.python_version(), torch.backends.cpu.get_cpu_capability(),
                torch.get_float32_matmul_precision(), torch.get_num_threads(), torch.__config__.show(),
                [version(package) for package in ("sentence-transformers", "transformers",
                                                  "tokenizers", "torch", "numpy", "safetensors")],
                tokenizer, fingerprint]
    encoded = json.dumps(settings, ensure_ascii=True, separators=(",", ":")).encode("ascii")
    return hashlib.sha256(encoded).hexdigest(), dimension


def cached_row(data, dimension):
    """A malformed/incompatible derived value is a miss. The vault also checks its digest."""
    import numpy as np

    if not isinstance(data, str) or len(data) != 4 * ((4 * dimension + 2) // 3):
        return None
    try:
        raw = base64.b64decode(data, validate=True)
    except (binascii.Error, ValueError):
        return None
    if len(raw) != 4 * dimension:
        return None
    row = np.frombuffer(raw, dtype="<f4")
    wide = row.astype(np.float64)
    return row if abs(float(wide @ wide) - 1.0) <= 0.001 else None


class Encoder:
    def __init__(self, path, persistent=False):
        from sentence_transformers import SentenceTransformer

        root = Path(path)
        try:
            before = checkpoint_files(root) if persistent else {}
        except (OSError, ValueError, KeyError, TypeError):
            before = {}
        self.model = SentenceTransformer(path, device="cpu", local_files_only=True,
                                         trust_remote_code=False)
        self.identity = None
        if before:
            try:
                self.identity = cache_identity(root, self.model, before)
            except CheckpointChanged:
                raise
            except (OSError, ValueError, LookupError, TypeError, AttributeError, ImportError):
                # This pipeline can still rank its visible bank in RAM when the
                # runtime cannot establish a compatible persistent representation.
                pass
        self.clear()

    def clear(self):
        self.keys = ()
        self.rows = {}
        self.vectors = None
        self.occurrences = None

    def encode_rows(self, passages):
        import numpy as np

        # Use the same padding/inference shape for isolated and bulk arrivals.
        fresh = self.model.encode(passages, batch_size=1, prompt=PASSAGE_PROMPT,
                                  normalize_embeddings=True, show_progress_bar=False)
        norms = np.linalg.norm(fresh, axis=1, keepdims=True)
        if not np.isfinite(norms).all() or (norms == 0).any():
            raise ValueError("invalid passage embedding")
        return fresh / norms

    def hydrate(self, positions, passages, exchange):
        namespace, dim = self.identity
        result = exchange({"lookup": positions, "namespace": namespace, "dimension": dim})
        raw = result["rows"]
        if not isinstance(raw, list) or len(raw) != len(positions):
            raise ValueError("invalid lookup reply")
        rows = [cached_row(value, dim) for value in raw]
        misses = [i for i, row in enumerate(rows) if row is None]
        if misses:
            fresh = self.encode_rows([passages[positions[i]] for i in misses])
            publish = []
            for i, row in zip(misses, fresh, strict=True):
                rows[i] = row
                if row.shape == (dim,) and row.dtype == "float32":
                    value = base64.b64encode(row.astype("<f4", copy=False)).decode("ascii")
                    publish.append((positions[i], value))
            if publish and exchange({"store": publish}) != {"stored": True}:
                raise ValueError("invalid store reply")
        return rows

    def update_passages(self, keys, passages, exchange):
        import numpy as np

        first = {}
        for i, key in enumerate(keys):
            first.setdefault(key, i)
        missing = [i for key, i in first.items() if key not in self.rows]
        restorations = {}
        if missing and self.identity and exchange:
            for start in range(0, len(missing), CACHE_BLOCK):
                block = missing[start:start + CACHE_BLOCK]
                restorations.update(zip(block, self.hydrate(block, passages, exchange)))
        elif missing:
            restorations = dict(zip(missing, self.encode_rows([passages[i] for i in missing])))
        vectors = np.stack([self.vectors[self.rows[key]] if key in self.rows else restorations[i]
                            for key, i in first.items()])
        rows = {key: i for i, key in enumerate(first)}
        occurrences = np.fromiter((rows[key] for key in keys), dtype=np.intp, count=len(keys))
        self.keys, self.rows, self.vectors, self.occurrences = keys, rows, vectors, occurrences

    def rank(self, query, passages, limit, exchange=None):
        import numpy as np

        if not passages:
            self.clear()
            return []
        keys = tuple(hashlib.sha256(text.encode("utf-8")).digest() for text in passages)
        if keys != self.keys:
            self.update_passages(keys, passages, exchange)
        question = self.model.encode(query, prompt=QUERY_PROMPT, normalize_embeddings=True,
                                     show_progress_bar=False)
        scores = (self.vectors @ (question / np.linalg.norm(question)))[self.occurrences]
        if not np.isfinite(scores).all():
            raise ValueError("nonfinite cosine")
        scores = np.clip(scores, -1.0, 1.0)
        indices = np.argsort(-scores, kind="stable")[:limit]
        return [[int(i), float(scores[i])] for i in indices]


def serve():
    frames = iter(sys.stdin.buffer)

    def exchange(message):
        print(json.dumps(message, separators=(",", ":"), allow_nan=False), flush=True)
        return json.loads(next(frames))

    encoder = None
    for line in frames:
        try:
            request = json.loads(line)
            persistent = request.get("persistent_cache") is True
            if encoder is None:
                encoder = Encoder(sys.argv[1], persistent)
            ranked = encoder.rank(request["query"], request["passages"], request["limit"],
                                  exchange if persistent else None)
            print(json.dumps({"ranked": ranked}, allow_nan=False), flush=True)
            del request, line
        except Exception:
            # Do not echo source passages, queries or library exception text.
            print(json.dumps({"error": "model" if encoder is None else "inference"}), flush=True)
            return


if __name__ == "__main__":
    serve()
