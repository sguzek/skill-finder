"""Transfer recorded skills while holding both index writers."""

from contextlib import ExitStack, redirect_stdout
from pathlib import Path
from collections import Counter
import hashlib, unicodedata, json, io, sys, os, sqlite3
from migration import (
    text_report,
    candidate,
    checklist,
    confirm,
    report,
    save,
    transfer,
    link,
    MOVE,
)
from indexing import walk, run, frontmatter, matches
from storage import read, locked, publish
from encoder import IDENTITY
from messages import tr


def recorded(src, agents, args):
    meta, rows = read(src.index)
    if meta["embedding_parameters"] != IDENTITY:
        raise ValueError(tr("errors-identity-mismatch", path=src.index))
    owners = {
        i: Path(root["path"])
        for root in meta.get("skill_roots", [])
        for i in root["skill_ids"]
    }
    for root in src.roots:
        if not root.is_dir() or not os.access(root, os.R_OK):
            raise ValueError(tr("indexing-config-root-missing", path=root))
    for record in rows:
        agent = record["agent"]
        if agents and agent not in agents:
            continue
        folder = Path(record["file"]).parent
        owner = owners.get(record["skill_id"])
        if not selected(record["name"], args):
            continue
        if (
            owner not in src.roots
            or not folder.resolve().is_relative_to(owner)
            or folder.resolve() == owner
        ):
            raise stale(src, folder)
        if not folder.is_relative_to(owner) or any(
            link(p) for p in folder.parents if p.is_relative_to(owner)
        ):
            raise stale(src, folder)
        row = candidate(folder, agent, args)
        if (
            not row
            or row["disposition"] == "skip_invalid"
            and "name_mismatch" in row["reason"]
        ):
            raise stale(src, folder)
        if not row["disposition"]:
            rel = folder.relative_to(owner)
            scope = rel.parts[0]
            if (
                unicodedata.normalize("NFC", folder.name)
                != unicodedata.normalize("NFC", record["name"])
                or frontmatter(folder / "SKILL.md")["name"] != record["name"]
                or (agent and scope != "." + agent)
                or (not agent and len(rel.parts) > 1 and scope.startswith("."))
            ):
                raise stale(src, folder)
            if any(path.parent != folder for path in folder.rglob("SKILL.md")):
                conflict(row, folder)
        yield row


def selected(name, args):
    from fnmatch import fnmatchcase

    if args.get("words"):
        match = fnmatchcase(name.lower(), args["words"][0].lower())
    elif "pattern" in args:
        match = args["pattern"].search(name, timeout=0.1)
    else:
        return True
    return bool(match) != bool(args.get("exclude"))


def stale(src, path):
    return ValueError(tr("python-stale", path=path, name=src.name))


def conflict(row, path):
    row.update(disposition="skip_conflict", reason=tr("python-conflict", path=path))


def destination(c, rows):
    root = getattr(c, "destination", c.roots[0])
    counts = Counter((r["name"], r["agent"]) for r in rows if not r["disposition"])
    occupied = set()
    with redirect_stdout(io.StringIO()):
        for base in c.roots:
            if base != root and not base.is_dir():
                raise ValueError(tr("indexing-config-root-missing", path=base))
            if base.exists():
                for _, path, agent, _ in walk(c, base, set(), base):
                    occupied.add((path.parent.name, agent))
    for r in rows:
        if r["disposition"]:
            continue
        agent = r["agent"]
        key = (r["name"], agent)
        rel = Path("." + agent if agent else "") / r["name"]
        dst = root / rel
        existing = next(
            (
                base / rel
                for base in c.roots
                if (base / rel).exists() or link(base / rel)
            ),
            None,
        )
        if (
            link(root)
            or existing
            or key in occupied
            or counts[key] > 1
            or link(dst.parent)
            or any(matches(p, c.exclude, exclude=True) for p in (rel, rel.parent))
        ):
            conflict(r, existing or dst)
        else:
            r.update(
                destination=dst.as_posix(),
                disposition="move_scope" if agent else "move_global",
            )
            r["class"] = "unique"


def preview(c, a, excluded=()):
    agents = a["agent"].split(",") if a.get("agent") else []
    rows = list(recorded(c.source, agents, a))
    for row in rows:
        if row["source"] in excluded:
            row.update(
                disposition="skip_unselected",
                reason=tr("migrate-plan-build-not-selected"),
            )
    destination(c, rows)
    sources = [
        (None, path, None) for path in sorted({Path(r["source"]).parent for r in rows})
    ]
    plan = report(c, a, sources, rows)
    remove = [
        dict(name=r["name"], agent=r["agent"], file=r["source"] + "/SKILL.md")
        for r in rows
        if r["disposition"] in MOVE
    ]
    plan.update(
        report_version=3,
        index_name=c.name,
        source_index_name=c.source.name,
        source_index_path=c.source.index.as_posix(),
        source_agents=agents,
        agents=[],
        source_index=dict(
            action="incremental_build" if remove else "none",
            index_missing=False,
            rebuild_first=False,
            reason=None,
            model=IDENTITY["model"],
            add=[],
            update=[],
            remove=remove,
        ),
    )
    return plan


def verify(c, path, scope):
    with redirect_stdout(io.StringIO()):
        if any(
            p.parent == path and agent == scope
            for root in c.roots
            for _, p, agent, _ in walk(c, root, set(), root)
        ):
            return
    raise stale(c, path)


def prune(src, removed):
    meta, old = read(src.index)
    rows = [r for r in old if Path(r["file"]).parent not in removed]
    ids = {r["skill_id"] for r in rows}
    roots = meta["skill_roots"]
    for root in roots:
        root["skill_ids"] = [i for i in root["skill_ids"] if i in ids]
    if rows:
        publish(src.index, rows, roots, meta.get("description"))
        return
    pending = pending_path(src)
    publish(pending, rows, roots, meta.get("description"))
    recover(src)


def pending_path(src):
    with src.index.open("rb") as db:
        checksum = hashlib.file_digest(db, "sha256").hexdigest()
    return src.state / f"pending-empty-{checksum}.sqlite"


def recover(src):
    """Publish only the verified empty snapshot of this still-unchanged source."""
    files = list(src.state.glob("pending-empty-*.sqlite"))
    if not files:
        return False
    pending = pending_path(src)
    if files != [pending] or link(pending):
        raise stale(src, src.index)
    meta, old = read(src.index)
    new, rows = read(pending)
    if (
        rows
        or not old
        or any(
            new.get(k) != meta.get(k)
            for k in ("embedding_parameters", "retrieval_profile", "description")
        )
    ):
        raise stale(src, pending)
    expected = [r | {"skill_ids": []} for r in meta.get("skill_roots", [])]
    if expected != new.get("skill_roots"):
        raise stale(src, pending)
    if any(os.path.lexists(Path(row["file"]).parent) for row in old):
        raise stale(src, src.index)
    if pending != pending_path(src):
        raise stale(src, src.index)
    pending.replace(src.index)
    return True


def apply(c, plan):
    removed = set()
    failed = False
    for row in plan["skills"]:
        if row["disposition"] not in MOVE:
            continue
        src, dst = Path(row["source"]), Path(row["destination"])
        try:
            if link(dst.parent) or dst.resolve() != dst:
                raise stale(c, dst)
            dst.parent.mkdir(parents=True, exist_ok=True)
            transfer(src, dst, row["digest"], lambda: verify(c, dst, row["agent"]))
            print(src, "moved", dst)
            removed.add(src)
        except (OSError, ValueError) as e:
            print(src, "failed", e)
            failed = True
    if removed:
        for target, refresh in [
            (c, lambda: run(c, dict(command="build"))),
            (c.source, lambda: prune(c.source, removed)),
        ]:
            try:
                refresh()
            except (ValueError, sqlite3.Error, OSError) as e:
                print(stale(target, target.index), e)
                failed = True
    return int(failed)


def migrate_index(c, a):
    dry = a.get("dry_run") or a.get("dry_run_json_report")
    if not dry and any(c.source.state.glob("pending-empty-*.sqlite")):
        with locked(c.source.state, "index"):
            if recover(c.source):
                print(tr("python-recovered", path=c.source.index))
                return 0
    excluded = set()
    if not dry and not a["words"] and "pattern" not in a:
        rows = list(
            recorded(
                c.source, a.get("agent", "").split(",") if a.get("agent") else [], a
            )
        )
        if not checklist(rows):
            return 0
        excluded = {r["source"] for r in rows if r["disposition"] == "skip_unselected"}
    plan = preview(c, a, excluded)
    if "persist_plan" in a:
        save(plan, a["persist_plan"])
        if dry:
            return 0
    if a.get("dry_run_json_report"):
        print(json.dumps(plan, ensure_ascii=False))
    else:
        print(text_report(plan))
    if dry or not plan["source_index"]["remove"]:
        return 0
    if plan["index"]["rebuild_first"] and not a.get("force_rebuild"):
        if not sys.stdin.isatty():
            print(tr("main-rebuild-needs-answer"))
            return 2
        if not confirm(tr("main-rebuild-question"), True):
            return 0
    if not a.get("no_confirm"):
        if not sys.stdin.isatty():
            print(tr("main-confirm-terminal-needed"))
            return 2
        if not confirm(
            tr("python-confirm", source=c.source.name, destination=c.name), False
        ):
            return 0
    with ExitStack() as locks:
        for target in sorted((c, c.source), key=lambda t: t.index):
            locks.enter_context(locked(target.state, "index"))
        current = preview(c, a, excluded)
        if any(plan[k] != current[k] for k in ("skills", "index", "source_index")):
            raise stale(c.source, c.source.index)
        if plan["index"]["rebuild_first"]:
            # Both writer locks are already held. Do not reacquire them via build().
            run(c, dict(command="rebuild"))
        return apply(c, plan)
