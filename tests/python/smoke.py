import platform, sys, sqlite3, tempfile

print(platform.platform(), platform.machine(), sys.version)
import sqlite_vec, onnxruntime, tokenizers, numpy, yaml, portalocker

with tempfile.TemporaryDirectory() as tmp:
    with portalocker.Lock(tmp + "/lock", timeout=0):
        db = sqlite3.connect(tmp + "/index.db")
        db.enable_load_extension(True)
        sqlite_vec.load(db)
        db.enable_load_extension(False)
        assert db.execute("select vec_version()").fetchone()[0] == "v0.1.9"
        db.execute(
            "create virtual table vectors using vec0(v float[768] distance_metric=cosine)"
        )
        db.close()

# Exercise the installed scripts from another directory without a bin folder.
if len(sys.argv) > 1:
    from pathlib import Path
    import shutil, subprocess, json, os

    models = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as work:
        home = Path(work)
        package = Path(__file__).resolve().parents[2] / "skills/skill-finder"
        for folder in ("scripts", "locales"):
            shutil.copytree(package / folder, home / "package" / folder)
        (home / "skills/example").mkdir(parents=True)
        (home / "skills/example/SKILL.md").write_text(
            "---\nname: example\ndescription: example search\n---\n"
        )
        environment = os.environ.copy()
        environment.pop("SKILL_ROOT", None)
        environment.update(
            HF_HUB_OFFLINE="1",
            HTTPS_PROXY="http://127.0.0.1:1",
            HTTP_PROXY="http://127.0.0.1:1",
            NO_PROXY="",
        )
        config = home / "package/skill-finder.toml"
        config.write_text(
            f"[skills]\nroot='{home/'skills'}'\n[model]\nlocation='{models}'\n"
        )
        for args in [["build"], ["search", "example"]]:
            result = subprocess.run(
                [sys.executable, home / "package/scripts/skill-finder.py", *args],
                cwd=work,
                check=True,
                capture_output=True,
                text=True,
                env=environment,
            )
        assert json.loads(result.stdout)["results"][0]["skill_name"] == "example"
        assert not (home / "package/bin").exists()
