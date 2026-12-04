"""Embedded JSON-lines worker. Only the owning arco-graphd process talks to it."""
import hashlib
import json
import sys


def passage_key(passages):
    digest = hashlib.sha256()
    for passage in passages:
        data = passage.encode("utf-8")
        digest.update(len(data).to_bytes(8, "big"))
        digest.update(data)
    return digest.digest()


class Encoder:
    def __init__(self, path):
        from sentence_transformers import SentenceTransformer

        self.model = SentenceTransformer(path, device="cpu", local_files_only=True,
                                         trust_remote_code=False)
        self.key = None
        self.vectors = None

    def rank(self, query, passages, limit):
        import numpy as np

        key = passage_key(passages)
        if key != self.key:
            # Drop the old matrix before building the entire authorized sequence.
            self.vectors = None
            self.key = None
            vectors = self.model.encode(passages, prompt="passage: ", normalize_embeddings=True,
                                        show_progress_bar=False)
            self.vectors = vectors / np.linalg.norm(vectors, axis=1, keepdims=True)
            self.key = key
        question = self.model.encode(query, prompt="query: ", normalize_embeddings=True,
                                     show_progress_bar=False)
        scores = self.vectors @ (question / np.linalg.norm(question))
        if not np.isfinite(scores).all():
            raise ValueError("nonfinite cosine")
        scores = np.clip(scores, -1.0, 1.0)
        indices = np.argsort(-scores, kind="stable")[:limit]
        return [[int(i), float(scores[i])] for i in indices]


def serve():
    encoder = None
    for line in sys.stdin.buffer:
        try:
            if encoder is None:
                encoder = Encoder(sys.argv[1])
            request = json.loads(line)
            ranked = encoder.rank(request["query"], request["passages"], request["limit"])
            print(json.dumps({"ranked": ranked}, allow_nan=False), flush=True)
            del request, line
        except Exception:
            # Do not echo source passages, queries or library exception text.
            print(json.dumps({"error": "model" if encoder is None else "inference"}), flush=True)
            return


serve()
