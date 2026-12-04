"""Embedded JSON-lines worker. Only the owning arco-graphd process talks to it."""
import hashlib
import json
import sys


class Encoder:
    def __init__(self, path):
        from sentence_transformers import SentenceTransformer

        self.model = SentenceTransformer(path, device="cpu", local_files_only=True,
                                         trust_remote_code=False)
        self.clear()

    def clear(self):
        self.keys = ()
        self.rows = {}
        self.vectors = None
        self.occurrences = None

    def update_passages(self, keys, passages):
        import numpy as np

        # The resident matrix belongs to this model instance and contains
        # exactly the distinct texts of the most recently requested view.
        texts = dict(zip(keys, passages))
        missing = [key for key in texts if key not in self.rows]
        fresh = ()
        if missing:
            # Each passage has the same padding and inference shape whether it
            # first arrived alone, in a bulk import, or on another reader's fork.
            fresh = self.model.encode([texts[key] for key in missing], batch_size=1,
                                      prompt="passage: ", normalize_embeddings=True,
                                      show_progress_bar=False)
            fresh = fresh / np.linalg.norm(fresh, axis=1, keepdims=True)
        if len(missing) == len(texts):
            vectors = fresh
        else:
            additions = iter(fresh)
            vectors = np.stack([self.vectors[self.rows[key]] if key in self.rows else next(additions)
                                for key in texts])
        rows = {key: i for i, key in enumerate(texts)}
        occurrences = np.fromiter((rows[key] for key in keys), dtype=np.intp, count=len(keys))
        self.keys, self.rows, self.vectors, self.occurrences = keys, rows, vectors, occurrences

    def rank(self, query, passages, limit):
        import numpy as np

        if not passages:
            self.clear()
            return []
        keys = tuple(hashlib.sha256(text.encode("utf-8")).digest() for text in passages)
        if keys != self.keys:
            self.update_passages(keys, passages)
        question = self.model.encode(query, prompt="query: ", normalize_embeddings=True,
                                     show_progress_bar=False)
        scores = (self.vectors @ (question / np.linalg.norm(question)))[self.occurrences]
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
