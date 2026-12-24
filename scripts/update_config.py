"""Installer-only TOML upgrades. Called by install.sh after explicit consent."""
import os
from pathlib import Path
import re
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "skills/skill-finder/scripts"))
from config_move import MAIN, move, parse

FIXED = {
    "skills": ("root", "discovery_depth", "exclude_paths", "include_dirs"),
    "index": ("path",), "model": ("location",), "log": ("path", "name"),
    "output": ("max_results_default", "language"),
}


def add_defaults(text):
    """Validate each insertion to avoid editing headers inside multiline strings."""
    data = parse(text)
    for section, fields in FIXED.items():
        table = data.setdefault(section, {})
        if section == "index" and isinstance(table, list):
            # Each named index already defaults its path to its first root.
            continue
        missing = [name for name in fields if name not in table]
        if not missing:
            continue
        additions = "".join(f"{key} =  # Use default\n" for key in missing)
        table.update(dict.fromkeys(missing))
        header = re.compile(rf"(?m)^[ \t]*\[{section}\][ \t]*(?:#.*)?$")
        candidates = [text[:m.end()] + "\n" + additions + text[m.end():] for m in header.finditer(text)]
        candidates.append(text + f"\n[{section}]\n" + additions)
        for candidate in candidates:
            try:
                if parse(candidate) == data:
                    text = candidate
                    break
            except ValueError:
                continue
        else:
            raise ValueError(f"Cannot safely add keys in [{section}]. Review the table manually.")
    return text


def update(package):
    """Publish validated settings atomically, after checking for concurrent changes."""
    path = package / MAIN
    original = path.read_bytes()
    text = original.decode("utf8")
    newline = "\r\n" if "\r\n" in text else "\n"
    updated = add_defaults(text.replace("\r\n", "\n")).replace("\n", newline).encode("utf8")
    if original == updated:
        return
    with tempfile.TemporaryDirectory(dir=package) as folder:
        staged = Path(folder) / MAIN
        staged.write_bytes(updated)
        staged.chmod(path.stat().st_mode)
        if path.read_bytes() != original:
            raise ValueError(f"Concurrent edit at {path}. Review it and retry.")
        os.replace(staged, path)


if __name__ == "__main__":
    try:
        {"update": update, "move": move}[sys.argv[1]](Path(sys.argv[2]))
    except (OSError, ValueError, TypeError, AttributeError) as error:
        sys.exit(f"Cannot upgrade configuration in {sys.argv[2]} ({error}). Review TOML and retry.")
