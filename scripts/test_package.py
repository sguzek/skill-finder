"""Verify the local archive against the checkout and the pinned offline model."""
import hashlib
from pathlib import Path
import sys
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
SKILL = ROOT / "skills/skill-finder"
MODEL = "jinaai_jina-embeddings-v5-text-nano-retrieval"
REVISION = "ac5d898c8d382b17167c33e5c8af644a3519b47d"
SNAPSHOT = Path(MODEL) / ("models--" + MODEL.replace("_", "--", 1)) / "snapshots" / REVISION

# SHA256 of the four offline fixtures tested at the pinned revision.
ASSETS = {
    "tokenizer_config.json": "6c4640d432db970b2436a4386d3ee992b99e756b62c37446c3f581c8d09cbb05",
    "tokenizer.json": "98d4a1d32152d6cedf85b5e88f3b205106dca1fe72aaab34e0ac13c238421069",
    "onnx/model_quantized.onnx": "ac93a7417c216e5076e37da2b3599f7ef16513934098a477680440c09f735a08",
    "onnx/model_quantized.onnx_data": "ee7870eb143a7353be08b33f79992a51de3e32b41f684ccd82953a710c2f2f9c",
}


def check(archive, models):
    """Reject missing assets, extras, repeated names, machine settings and stale copies."""
    files = {name: ROOT / name for name in ("LICENSE", "README.md")}
    for name in ("SKILL.md", "bin/skill-finder.exe", "locales/skill-finder.en.ftl",
                 "onnxruntime-LICENSE.txt", "onnxruntime-ThirdPartyNotices.txt",
                 "scripts/requirements.txt"):
        files[name] = SKILL / name
    for file in (SKILL / "scripts").glob("*.py"):
        files["scripts/" + file.name] = file
    for name in ASSETS:
        files["models/" + SNAPSHOT.as_posix() + "/" + name] = models / SNAPSHOT / name
    for path in files.values():
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Missing or linked release file: {path.name}")
    for name, digest in ASSETS.items():
        with (models / SNAPSHOT / name).open("rb") as source:
            if hashlib.file_digest(source, "sha256").hexdigest() != digest:
                raise ValueError(f"Unexpected model asset at {REVISION}: {name}")
    with ZipFile(archive) as package:
        names = ["skill-finder/" + name for name in files]
        if sorted(names) != sorted(package.namelist()):
            raise ValueError("Unexpected package contents. Check the archive manifest.")
        for name, source in files.items():
            with package.open("skill-finder/" + name) as data, source.open("rb") as expected:
                if hashlib.file_digest(data, "sha256").digest() != hashlib.file_digest(expected, "sha256").digest():
                    raise ValueError("Wrong SHA256 for " + name)
        if "scripts/skill-finder.py" not in files:
            raise ValueError("Missing Python entry point.")
    with archive.open("rb") as data:
        print(len(files), "verified files. SHA256", hashlib.file_digest(data, "sha256").hexdigest())


if __name__ == "__main__":
    check(Path(sys.argv[1]), Path(sys.argv[2]))
