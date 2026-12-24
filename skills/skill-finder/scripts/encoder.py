"""Shared Jina retrieval recipe and normalization version 2."""

import re
import unicodedata

MODEL = "jinaai/jina-embeddings-v5-text-nano-retrieval"
REVISION = "ac5d898c8d382b17167c33e5c8af644a3519b47d"
CACHE = MODEL.replace("/", "_")
SNAPSHOT = "models--" + MODEL.replace("/", "--") + "/snapshots/" + REVISION
FILES = [
    "onnx/model_quantized.onnx",
    "onnx/model_quantized.onnx_data",
    "tokenizer.json",
    "tokenizer_config.json",
]
IDENTITY = dict(model=MODEL, dimensions=768, preprocessing_version=2)


def normalize(text):
    """Remove formatting while retaining code contents and visible link labels."""
    lines = text.splitlines()
    if lines[:1] == ["---"]:
        for i, line in enumerate(lines[1:50], 1):
            if line in ("---", "..."):
                lines = lines[i + 1 :]
                break
    parts = []
    for line in lines:
        line = re.sub(r"^#+\s*", "", line).replace("*", "").replace("_", "")
        if line.startswith("\x60" * 3) or re.fullmatch(
            r"\|.*\||\|?\s*[-:]+[-| :]*\|?", line.strip()
        ):
            continue
        line = re.sub(r"\[([^]]*)\]\([^)]*\)", r"\1", line)
        line = re.sub(r"https?://\S+", "", line)
        if not re.fullmatch(r"([=~-])\1{2,}", line.strip()):
            parts.append(re.sub("[\u2500-\u257f]", "", line))
    visible = "".join(c for c in " ".join(parts) if c.isprintable() or c.isspace())
    return " ".join(visible.split()).lower()


def key(text):
    """Compare semantic input ignoring spacing and punctuation."""
    return "".join(c for c in unicodedata.normalize("NFC", text).lower() if c.isalnum())


class Encoder:
    """Open only the fixed local snapshot and use its pooled result."""

    def __init__(self, models):
        from tokenizers import Tokenizer
        import onnxruntime

        cache = (models / CACHE).resolve()
        snapshot = cache / SNAPSHOT
        for name in FILES:
            path = snapshot / name
            if not path.resolve().is_relative_to(cache) or not path.is_file():
                raise FileNotFoundError(path)
        self.tokenizer = Tokenizer.from_file(str(snapshot / "tokenizer.json"))
        self.tokenizer.enable_truncation(max_length=8192, direction="right")
        self.tokenizer.enable_padding(pad_id=128001)
        self.session = onnxruntime.InferenceSession(
            str(snapshot / FILES[0]), providers=["CPUExecutionProvider"]
        )

    def embed(self, texts, query=False):
        """Return one packed binary float32 vector per prepared input."""
        import numpy as np

        prefix = "Query: " if query else "Document: "
        tokens = self.tokenizer.encode_batch([prefix + t for t in texts])
        feed = {
            name: np.array([getattr(t, attr) for t in tokens], dtype=np.int64)
            for name, attr in [
                ("input_ids", "ids"),
                ("attention_mask", "attention_mask"),
            ]
        }
        (result,) = self.session.run(["sentence_embedding"], feed)
        if result.shape != (len(texts), 768) or not np.isfinite(result).all():
            raise ValueError("sentence_embedding")
        return [v.astype("<f4").tobytes() for v in result]


def acquire(models):
    """Index only. Incomplete downloads never become the active model."""
    import shutil, urllib.request
    from storage import locked
    from messages import tr

    cache = models / CACHE
    partial = models / (CACHE + ".partial")
    if cache.is_dir() and not partial.exists():
        return
    with locked(models, "model"):
        if partial.exists():
            shutil.rmtree(partial)
        if cache.exists():
            return
        print(tr("indexing-embed-download-starting", model=MODEL, repository=MODEL))
        try:
            for name in FILES:
                target = partial / SNAPSHOT / name
                target.parent.mkdir(parents=True, exist_ok=True)
                url = f"https://huggingface.co/{MODEL}/resolve/{REVISION}/{name}"
                with (
                    urllib.request.urlopen(url, timeout=90) as source,
                    target.open("xb") as dest,
                ):
                    shutil.copyfileobj(source, dest)
                    if source.length:
                        raise OSError("Incomplete download")
            partial.rename(cache)
        except OSError:
            raise ValueError(
                tr("encoder-download-failed", model=MODEL, path=cache)
            ) from None
        print(tr("indexing-embed-download-completed", model=MODEL, path=cache))
