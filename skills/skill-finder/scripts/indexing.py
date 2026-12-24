"""Discovery, incremental embedding and publication."""

from collections import Counter
from fnmatch import fnmatchcase
from pathlib import Path
from time import perf_counter
import os, re, unicodedata
import yaml
from messages import tr, PACKAGE
from settings import DEFAULTS
from encoder import normalize, key, Encoder, IDENTITY, MODEL, CACHE, acquire
from storage import read, publish, locked, now


def frontmatter(path):
    if not path.is_file():
        raise ValueError("not_a_file")
    try:
        lines = path.read_text(encoding="utf8").splitlines()
    except UnicodeError:
        raise ValueError("not_utf8") from None
    if lines[:1] != ["---"]:
        raise ValueError("no_frontmatter")
    end = next(
        (i for i, line in enumerate(lines[1:], 1) if line in ("---", "...")), None
    )
    if not end:
        raise ValueError("unclosed_frontmatter")
    try:
        data = yaml.safe_load("\n".join(lines[1:end]))
    except yaml.YAMLError:
        raise ValueError("invalid_yaml") from None
    if not isinstance(data, dict):
        raise ValueError("invalid_yaml")
    errors = [
        "missing_" + k
        for k in ["name", "description"]
        if not isinstance(data.get(k), str) or not data[k].strip()
    ]
    if "missing_name" not in errors and unicodedata.normalize(
        "NFC", data["name"]
    ) != unicodedata.normalize("NFC", path.parent.name):
        errors.append("name_mismatch")
    if errors:
        raise ValueError("; ".join(errors))
    return dict(
        name=data["name"],
        description=data["description"],
        embedding_text=normalize(data["description"]),
    )


def rotations(log):
    return [log] + [
        log.with_name(
            f"index.log.{i}"
            if log.name == "index.log"
            else f"{log.stem}-{i}{log.suffix}"
        )
        for i in (1, 2, 3)
    ]


def diagnostic(cfg, severity, message):
    if not cfg.log:
        return
    cfg.log.parent.mkdir(parents=True, exist_ok=True)
    if cfg.log.exists() and cfg.log.stat().st_size > 10485760:
        files = rotations(cfg.log)
        for i in (2, 1, 0):
            if files[i].exists():
                files[i].replace(files[i + 1])
    with cfg.log.open("a", encoding="utf8") as f:
        print(
            f"{now()} [{severity}]",
            message.replace("\n", " ").replace("\r", " "),
            file=f,
        )


def warning_count(log):
    if not log:
        return "unavailable"
    current = completed = 0
    for path in reversed(rotations(log)):
        if not path.exists():
            continue
        with path.open(encoding="utf8", errors="replace") as f:
            for line in f:
                if line.rstrip().endswith("[INFO] BUILD START"):
                    current = 0
                elif line.rstrip().endswith("[INFO] BUILD COMPLETE"):
                    completed = current
                elif " [WARN] " in line:
                    current += 1
    return completed


def matches(rel, patterns, *, exclude=False):
    """A leading recursive wildcard may also match zero parent directories."""
    path = rel.as_posix()
    for raw in patterns:
        for pattern in (raw, raw.removeprefix("**/")):
            if fnmatchcase(path, pattern):
                return True
            if exclude and fnmatchcase(path + "/__discovery_probe__", pattern):
                return True
            if raw in DEFAULTS and rel.name == raw:
                return True
    return False


def scope(folder, c):
    if not re.fullmatch(r"\.[a-z0-9][a-z0-9-]*", folder.name):
        return None
    if folder.name[1:] in c.homes:
        return folder.name[1:]
    if folder.name not in DEFAULTS:
        for child in folder.iterdir():
            if (
                child.is_symlink()
                or child.name.lower() == "skill-finder"
                or matches(Path(folder.name) / child.name, c.exclude, exclude=True)
            ):
                continue
            try:
                frontmatter(child / "SKILL.md")
                return folder.name[1:]
            except ValueError:
                pass
    return None


def walk(c, root, seen, parent, depth=0, agent=None):
    for folder in sorted(parent.iterdir(), key=lambda p: p.name):
        if not folder.is_dir():
            continue
        real = folder.resolve()
        if real in seen or not real.is_relative_to(root) or real in c.roots:
            continue
        if folder.name.lower() == "skill-finder":
            seen.add(real)
            print(tr("settings-skip-build", path=folder.as_posix()))
            continue
        rel = folder.relative_to(root)
        if matches(rel, c.exclude, exclude=True) or real in (
            c.models,
            c.state,
            PACKAGE,
            PACKAGE / "scripts",
            PACKAGE / "bin",
        ):
            continue
        seen.add(real)
        name = scope(folder, c) if parent == root else None
        if name:
            yield from walk(c, root, seen, folder, 0, name)
            continue
        file = folder / "SKILL.md"
        if (
            (not c.depth or depth < c.depth or matches(rel, c.include))
            and file.exists()
            and file.resolve().is_relative_to(root)
        ):
            yield root, file, agent, int(depth > 0)
        if not c.depth or depth + 1 < c.depth or c.include:
            yield from walk(c, root, seen, folder, depth + 1, agent)


def discover(c, groups, warn):
    seen = set()
    rows = []
    for root in c.roots:
        if not root.is_dir():
            raise ValueError(tr("indexing-config-root-missing", path=root))
        for owner, path, agent, nested in walk(c, root, seen, root):
            groups[owner][path] = None
            try:
                row = frontmatter(path)
            except ValueError as e:
                warn(f"{path}: {e}")
                continue
            if nested:
                warn(
                    f"{path}: "
                    + tr("indexing-discovery-nested-skill")
                    + (f" in scope {agent}" if agent else "")
                )
            rows.append(
                dict(row, file=path.as_posix(), agent=agent, nested=nested, duplicate=0)
            )
    winners = {}
    for row in sorted(rows, key=lambda r: r["nested"]):
        winner = winners.setdefault((row["name"], row["agent"]), row)
        if winner is not row:
            row["duplicate"] = 1
            warn(
                tr(
                    "indexing-discovery-duplicate-skill",
                    winner=winner["file"],
                    loser=row["file"],
                )
            )
    print(tr("indexing-index-discovery-found", count=len(rows)))
    if not rows:
        raise ValueError(
            tr(
                "indexing-index-no-valid-skills" if c.log else "settings-no-skills",
                root="; ".join(map(str, c.roots)),
                log=c.log,
            )
        )
    return rows


def refresh(old, ownership, groups, warn):
    rows = []
    for r in old:
        path = Path(r["file"])
        owner = ownership.get(r["skill_id"]) or max(
            (p for p in groups if path.is_relative_to(p)),
            key=lambda p: len(p.parts),
            default=next(iter(groups)),
        )
        groups[owner][path] = None
        try:
            rows.append(r | frontmatter(path))
        except ValueError as e:
            warn(
                tr(
                    (
                        "errors-rebuild-invalid-source"
                        if path.exists()
                        else "errors-rebuild-missing-source"
                    ),
                    name=r["name"],
                    path=path,
                    reason=e,
                )
            )
    if not rows:
        raise ValueError(tr("errors-no-valid-rebuild-skills"))
    return rows


def prepare(rows, old, reuse):
    by_file = {r["file"]: r["skill_id"] for r in old}
    vectors = (
        {(r["file"], key(r["embedding_text"])): r["embedding"] for r in old}
        if reuse
        else {}
    )
    next_id = max(by_file.values(), default=0) + 1
    pending = []
    for r in rows:
        r["skill_id"] = by_file.get(r["file"], next_id)
        next_id += int(r["file"] not in by_file)
        vector = vectors.get((r["file"], key(r["embedding_text"])))
        if vector is None:
            pending.append(r)
        else:
            r["embedding"] = vector
    return pending


def encode(c, pending, times):
    acquire(c.models)
    if not pending:
        return
    try:
        model = Encoder(c.models)
    except ImportError:
        raise
    except Exception:
        raise ValueError(
            tr("encoder-activation-failed", model=MODEL, path=c.models / CACHE)
        ) from None
    for start in range(0, len(pending), 32):
        batch = pending[start : start + 32]
        for attempt in range(3):
            before = perf_counter()
            try:
                vectors = model.embed([r["embedding_text"] for r in batch])
                break
            except Exception:
                if attempt == 2:
                    raise ValueError(
                        tr("indexing-index-bad-vector", dimensions=768)
                    ) from None
            finally:
                share = (perf_counter() - before) / len(batch)
                for r in batch:
                    times[r["file"]] = times.get(r["file"], 0) + share
        for r, v in zip(batch, vectors, strict=True):
            r["embedding"] = v
        print(
            tr(
                "indexing-index-embedding-progress",
                done=start + len(batch),
                total=len(pending),
            )
        )


def output(groups, times):
    for root, files in groups.items():
        print(tr("settings-repository", path=root.as_posix()))
        for path in files:
            try:
                folder = Path(os.path.relpath(path.parent, root)).as_posix()
            except ValueError:
                folder = path.parent.as_posix()
            print(f"{folder}\t{times.get(path.as_posix(),0):.6f} s")


def summary(times, reused):
    timing = tr("indexing-summary-no-skills-embedded")
    if times:
        ms = [t * 1000 for t in times.values()]
        timing = tr(
            "indexing-summary-timing",
            minimum=f"{min(ms):.3f}",
            maximum=f"{max(ms):.3f}",
            average=f"{sum(ms)/len(ms):.3f}",
        )
    print(
        tr(
            "indexing-summary-block",
            model=MODEL,
            dimension=768 if times or reused else "n/a",
            attempted=len(times),
            reused=reused,
            timing=timing,
        )
    )


def build(c, a, seed=True):
    if hasattr(c, "name"):
        print("index:", c.name, c.index.as_posix())
    print(tr("maintenance-using-model", model=MODEL))
    print(tr("maintenance-index-file", name=c.index.name))
    print(tr("maintenance-index-location", path=c.index.parent.as_posix()))
    if c.log and any(
        path.resolve() in (c.index, c.state / ".lock") for path in rotations(c.log)
    ):
        raise ValueError(
            f"log.path conflicts with {c.index}. Select another log destination."
        )
    with locked(c.state, "index"):
        diagnostic(c, "INFO", "BUILD START")
        try:
            run(c, a)
        except Exception as e:
            diagnostic(c, "ERROR", str(e))
            diagnostic(c, "INFO", "BUILD FAILED")
            raise
        try:
            diagnostic(c, "INFO", "BUILD COMPLETE")
        except OSError as e:
            print(tr("indexing-index-completion-warning", path=c.log, error=e))
        if seed:
            c.seed()


def run(c, a):
    def warn(message):
        diagnostic(c, "WARN", message)
        print("Warning:", message)

    refresh_only = a["command"] == "rebuild"
    meta, old = {}, []
    if refresh_only or c.index.exists():
        try:
            meta, old = read(c.index)
        except ValueError as e:
            if refresh_only:
                raise
            warn(tr("indexing-index-invalid-snapshot", reason=e))
    ownership = {}
    roots = c.roots
    if refresh_only and "skill_roots" in meta:
        roots = [Path(r["path"]) for r in meta["skill_roots"]]
        ownership = {
            i: Path(r["path"]) for r in meta["skill_roots"] for i in r["skill_ids"]
        }
    groups = {r: {} for r in roots}
    times = {}
    reused = 0
    try:
        rows = (
            refresh(old, ownership, groups, warn)
            if refresh_only
            else discover(c, groups, warn)
        )
        pending = prepare(rows, old, meta.get("embedding_parameters") == IDENTITY)
        reused = len(rows) - len(pending)
        encode(c, pending, times)
        by_file = {Path(r["file"]): r["skill_id"] for r in rows}
        saved = [
            dict(
                path=root.as_posix(),
                skill_ids=[by_file[p] for p in paths if p in by_file],
            )
            for root, paths in groups.items()
        ]
        if refresh_only and "skill_roots" not in meta:
            saved = None
        desc = (
            meta.get("description")
            if meta
            else f"Global repository of all skills installed at {roots[0].as_posix()}"
        )
        publish(
            c.index,
            rows,
            saved,
            a.get(
                "description",
                c.description if getattr(c, "description", None) is not None else desc,
            ),
        )
    except Exception:
        if a.get("verbose"):
            output(groups, times)
        if a.get("summary"):
            summary(times, reused)
        raise
    if a.get("verbose"):
        output(groups, times)
    print(
        tr(
            "indexing-index-done",
            indexed=len(rows),
            broken=sum(map(len, groups.values())) - len(rows),
            nested=sum(r["nested"] for r in rows),
            duplicate=sum(r["duplicate"] for r in rows),
        )
    )
    counts = Counter(r["agent"] or "global" for r in rows)
    if counts.keys() - {"global"}:
        print(
            tr(
                "indexing-index-scopes",
                scopes=", ".join(
                    f"{k} {counts[k]}"
                    for k in ["global"] + sorted(counts.keys() - {"global"})
                ),
            )
        )
    if a.get("summary"):
        summary(times, reused)
