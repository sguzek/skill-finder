"""Standard-library TOML reader and consented native configuration transfer."""

import hashlib
import json
import os
from pathlib import Path
import re
import tempfile
import tomllib
import uuid

MAIN = "skill-finder.toml"
LOCAL = "skill-finder.local.toml"


def parse(text):
    """Repair only invalid TOML values at actual parser-reported blank assignments."""
    marker = str(uuid.uuid4())
    lines = text.splitlines(keepends=True)
    while True:
        try:
            data = tomllib.loads("".join(lines))
            break
        except tomllib.TOMLDecodeError as exc:
            if "Invalid value" not in str(exc):
                raise
            pos = re.search(r"line (\d+), column (\d+)", str(exc))
            number = int(pos[1]) - 1 if pos else len(lines) - 1
            line = lines[number]
            col = int(pos[2]) - 1 if pos else len(line)
            if not re.search(r"=[ \t]*$", line[:col]) or not re.fullmatch(
                r"(?:#.*)?\r?\n?", line[col:]
            ):
                raise
            lines[number] = line[:col] + json.dumps(marker) + line[col:]

    def clean(obj):
        if isinstance(obj, list):
            return [clean(v) for v in obj]
        if isinstance(obj, dict):
            return {k: clean(v) for k, v in obj.items()}
        return None if obj == marker else obj

    return clean(data)


def expand(value, key):
    def replace(match):
        name = match[1]
        if not os.getenv(name):
            raise ValueError(f"{key}: set %{name}% before running skill-finder.")
        return os.environ[name]

    return re.sub(r"%([^%]+)%", replace, value)


def rebase(text):
    """Check every edit against a fresh parse to avoid modifying quoted examples."""
    data = parse(text)
    for section, key in [("index", "path"), ("model", "location"), ("log", "path")]:
        tables = data.get(section, {})
        for table in tables if isinstance(tables, list) else [tables]:
            text = rebase_field(data, text, table, section, key)
    return text


def rebase_field(data, text, table, section, key):
    value = table.get(key)
    if value is None or (section == "log" and value == ""):
        return text
    field = section + "." + key
    if not isinstance(value, str) or not value:
        raise ValueError(field)
    if Path(expand(value, field)).is_absolute():
        return text
    # Try assignment lines individually, accepting only the intended semantic change.
    new = "bin/" + value
    table[key] = new
    for match in re.finditer(
        r"(?m)^[ \t]*(?:"
        + section
        + r"\s*\.\s*)?"
        + key
        + r'[ \t]*=[ \t]*(?:"(?:\\.|[^"\\])*"|\'[^\']*\')',
        text,
    ):
        candidate = (
            text[: match.start()]
            + match[0].split("=", 1)[0]
            + "= "
            + json.dumps(new, ensure_ascii=False)
            + text[match.end() :]
        )
        if parse(candidate) == data:
            text = candidate
            break
    else:
        raise ValueError(f"Cannot preserve {field}. Use an absolute path and retry.")
    return text


def transaction_prefix(payload):
    return ".skill-finder-pending-" + hashlib.sha256(payload).hexdigest() + "-"


def pending_overlay(package):
    """Recognize an unfinished move by inode and content, never by name alone."""
    overlay = package / LOCAL
    if (package / MAIN).exists() or not overlay.is_file() or overlay.is_symlink():
        return None
    prefix = transaction_prefix(overlay.read_bytes())
    for stage in package.glob(prefix + "*"):
        candidate = stage / LOCAL
        if (
            not stage.is_symlink()
            and not stage.is_junction()
            and candidate.is_file()
            and not candidate.is_symlink()
            and candidate.samefile(overlay)
        ):
            return stage
    return None


def move(package, validate=None):
    """Publish overlay first and main last, retaining originals until verified."""
    native = package / "bin"
    sources = [native / MAIN]
    if (native / LOCAL).exists():
        sources.insert(0, native / LOCAL)
    resume = pending_overlay(package)
    if os.path.lexists(package / MAIN) or (
        os.path.lexists(package / LOCAL) and not resume
    ):
        raise FileExistsError(package)
    if any(s.is_symlink() or not s.is_file() for s in sources):
        raise ValueError(str(native))
    originals = {s: s.read_bytes() for s in sources}
    contents = {
        s: rebase(b.decode("utf8")).encode("utf8") for s, b in originals.items()
    }
    payload = contents.get(native / LOCAL, b"")
    if resume and (
        native / LOCAL not in contents or (package / LOCAL).read_bytes() != payload
    ):
        raise FileExistsError(package / LOCAL)
    made = []
    with tempfile.TemporaryDirectory(
        dir=package, prefix=transaction_prefix(payload)
    ) as tmp:
        for s, b in contents.items():
            (Path(tmp) / s.name).write_bytes(b)
        try:
            for s in sources:
                if s.read_bytes() != originals[s]:
                    raise OSError(str(s))
                target = package / s.name
                if resume and s.name == LOCAL:
                    if pending_overlay(package) != resume:
                        raise FileExistsError(target)
                    continue
                os.link(Path(tmp) / s.name, target)
                made.append(target)
            for s, b in contents.items():
                if (package / s.name).read_bytes() != b:
                    raise OSError(str(s))
            if validate:
                validate()
        except BaseException:
            for target in reversed(made):
                if (
                    target.exists()
                    and target.samefile(Path(tmp) / target.name)
                    and target.read_bytes() == contents[native / target.name]
                ):
                    target.unlink()
            raise
    if resume:
        for s, b in contents.items():
            staged = resume / s.name
            if (
                staged.is_file()
                and not staged.is_symlink()
                and staged.read_bytes() == b
            ):
                staged.unlink()
        if not any(resume.iterdir()):
            resume.rmdir()
    for s in sources:
        if s.read_bytes() == originals[s]:
            s.unlink()
