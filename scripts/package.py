"""Assemble the Windows and Python offline distribution from explicit release inputs."""
import argparse
from pathlib import Path
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile

from test_package import ROOT, SKILL, SNAPSHOT, check


def build(models, output):
    """Keep local settings and generated state out of the portable package."""
    source = models / SNAPSHOT
    files = [
        SKILL / path for path in (
            "SKILL.md", "README.md", "LICENSE", "bin/skill-finder.exe",
            "onnxruntime-LICENSE.txt", "onnxruntime-ThirdPartyNotices.txt",
            "locales/skill-finder.en.ftl", "scripts/requirements.txt",
        )
    ]
    modules = ("commands", "config_move", "encoder", "finder", "indexing", "messages",
               "migration", "settings", "skill-finder", "storage", "transfers")
    files.extend(SKILL / "scripts" / (name + ".py") for name in modules)
    output.parent.mkdir(exist_ok=True, parents=True)
    if output.exists():
        raise FileExistsError(f"Choose a new output filename. {output} already exists.")
    with tempfile.TemporaryDirectory(dir=output.parent) as folder:
        path = Path(folder) / "package.zip"
        with ZipFile(path, "x", compression=ZIP_DEFLATED, compresslevel=3) as archive:
            for file in files:
                archive.write(file, Path("skill-finder") / file.relative_to(SKILL))
            for name in ("tokenizer.json", "tokenizer_config.json",
                         "onnx/model_quantized.onnx", "onnx/model_quantized.onnx_data"):
                archive.write(source / name, Path("skill-finder/models") / SNAPSHOT / name)
        check(path, models)
        path.rename(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--models", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=ROOT / "temp/skill-finder.zip")
    options = parser.parse_args()
    build(options.models, options.output)
