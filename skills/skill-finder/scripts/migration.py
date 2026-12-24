"""Plan migration from disposable snapshots of source metadata before modifying files."""

from collections import Counter, defaultdict
from datetime import datetime
from contextlib import redirect_stdout
from pathlib import Path
import hashlib, io, json, os, re, shutil, sys, tempfile, unicodedata, uuid
from encoder import IDENTITY, key
from indexing import build, frontmatter, walk
from messages import PACKAGE, tr
from settings import read as settings_file
from storage import read

MOVE = {"move_global", "move_scope", "remove_duplicate"}
IGNORED = set(
    "git ssh gnupg config cache local npm pnpm-store yarn bun deno nvm volta vscode vscode-insiders vscode-server idea vs cargo rustup docker gradle m2 nuget dotnet azure aws kube minikube terraform.d pyenv conda virtualenvs pki android jupyter ipython matplotlib streamlit ollama oh-my-zsh vim omnisharp templateengine openjfx gitkraken".split()
)


def link(path):
    return path.is_symlink() or path.is_junction()


def file_checksums(folder):
    """Match native folder digest, rejecting links before traversal."""
    if link(folder) or not folder.is_dir():
        raise ValueError(f"Cannot verify {folder}. Check for links or missing folders.")
    lines = []
    for base, dirs, files in folder.walk(on_error=fail):
        for name in dirs + files:
            if link(base / name):
                raise ValueError(f"{base/name}: contains a link")
        for name in files:
            path = base / name
            if not path.is_file():
                raise ValueError(f"{path}: not a regular file")
            with path.open("rb") as f:
                checksum = hashlib.file_digest(f, "md5").hexdigest()
            lines.append((path.relative_to(folder).as_posix(), checksum))
    return dict(lines)


def digest(folder):
    lines = file_checksums(folder).items()
    return hashlib.md5(
        "".join(f"{p}\t{h}\n" for p, h in sorted(lines)).encode(), usedforsecurity=False
    ).hexdigest()


def fail(error):
    raise error


def transfer(source, destination, expected, verify=None):
    """Verify an existing or newly copied tree before removing the source."""
    if (
        source.resolve() == destination.resolve()
        or link(destination.parent)
        or link(source)
    ):
        raise ValueError(f"Unsafe migration destination: {destination}")
    if verify and destination.exists():
        raise ValueError(str(destination))
    if not destination.exists():
        temp = destination.with_name(
            destination.name + ".migrating-" + uuid.uuid4().hex
        )
        try:
            shutil.copytree(source, temp, symlinks=True)
            if digest(temp) != expected or destination.exists():
                raise ValueError(f"Copy verification failed: {destination}")
            temp.rename(destination)
        finally:
            if temp.is_dir() and not link(temp):
                shutil.rmtree(temp)
    if digest(destination) != expected or digest(source) != expected:
        raise ValueError(f"Different contents: {destination}. Source kept.")
    if verify:
        verify()
    # Detach the verified directory before the final check. New writes at the old
    # path then cannot enter the tree being removed. Retain changed data on error.
    retired = source.with_name(".skill-finder-retiring-" + uuid.uuid4().hex)
    source.rename(retired)
    try:
        if digest(retired) != expected or digest(destination) != expected:
            raise ValueError(f"Source changed during migration: {source}")
        # Remove only entries also present and still byte-identical at destination.
        for directory, dirs, files in retired.walk(top_down=False, on_error=fail):
            for name in files:
                entry = directory / name
                copy = destination / entry.relative_to(retired)
                if link(entry) or link(copy) or not identical(entry, copy):
                    raise ValueError(f"Source changed during migration: {source}")
                entry.unlink()
            directory.rmdir()
    except BaseException as error:
        if not os.path.lexists(source):
            retired.rename(source)
        else:
            raise OSError(
                f"Source changed. Recover retained files from {retired}."
            ) from error
        raise


def identical(left, right):
    with left.open("rb") as src, right.open("rb") as dst:
        while True:
            block = src.read(1024 * 1024)
            if block != dst.read(1024 * 1024):
                return False
            if not block:
                return True


def candidate(folder, agent, a):
    row = dict(
        name=folder.name,
        agent=agent,
        source=folder.as_posix(),
        digest=None,
        disposition="",
        reason=None,
        destination=None,
        owner=None,
    )
    row["class"] = "none"

    def skip(kind, reason):
        return row | dict(disposition="skip_" + kind, reason=reason)

    if folder.name.lower() == "skill-finder":
        suffix = "" if folder.name == "skill-finder" else " " + tr("settings-case")
        return skip(
            "bootstrap", tr("settings-skip-migrate", path=folder.as_posix()) + suffix
        )
    if link(folder):
        row["owner"] = folder.resolve().as_posix()
        return skip("link", tr("migrate-classify-link-elsewhere"))
    if not (folder / "SKILL.md").exists():
        return None
    for owner in (folder, *folder.parents):
        if owner.name == "plugins" or any(
            (owner / p).is_file()
            for p in [
                "plugin.json",
                ".claude-plugin/plugin.json",
                ".codex-plugin/plugin.json",
            ]
        ):
            row["owner"] = owner.name
            return skip("plugin", "Plugin-managed. Keep the native registration.")
    try:
        row["digest"] = digest(folder)
    except ValueError as e:
        return skip("link", str(e))
    try:
        frontmatter(folder / "SKILL.md")
    except ValueError as e:
        return skip("invalid", str(e))
    if a.get("words"):
        from fnmatch import fnmatchcase

        if fnmatchcase(folder.name.lower(), a["words"][0].lower()) == bool(
            a.get("exclude")
        ):
            return skip("unselected", tr("migrate-plan-build-not-selected"))
    if "pattern" in a and bool(a["pattern"].search(folder.name, timeout=0.1)) == bool(
        a.get("exclude")
    ):
        return skip("unselected", tr("migrate-plan-build-not-selected"))
    return row


def classify(rows, root):
    grouped = defaultdict(list)
    for row in rows:
        if not row["disposition"]:
            grouped[unicodedata.normalize("NFC", row["name"])].append(row)
    for _, copies in grouped.items():
        different = len({r["digest"] for r in copies}) > 1
        for i, row in enumerate(copies):
            row["class"] = (
                "differing"
                if different
                else "unique" if len(copies) == 1 else "identical"
            )
            if different and not row["agent"]:
                row.update(
                    disposition="skip_conflict",
                    reason=tr("migrate-plan-build-copies-differ"),
                )
                continue
            base = root / ("." + row["agent"]) if different else root
            dest = base / copies[0]["name"]
            row.update(
                destination=dest.as_posix(),
                disposition=(
                    "move_scope"
                    if different
                    else "remove_duplicate" if i else "move_global"
                ),
            )
            if row["disposition"] == "remove_duplicate":
                keeper = (
                    copies[0]["agent"] or Path(copies[0]["source"]).parent.as_posix()
                )
                row["reason"] = tr("migrate-plan-build-identical-kept", keeper=keeper)
            if dest.exists() or link(dest):
                try:
                    equal = digest(dest) == row["digest"]
                except ValueError:
                    equal = False
                row.update(
                    disposition="remove_duplicate" if equal else "skip_conflict",
                    destination=dest.as_posix() if equal else None,
                    reason=(
                        tr(
                            "migrate-plan-build-in-scope"
                            if different
                            else "migrate-plan-build-in-root"
                        )
                        if equal
                        else tr("migrate-plan-build-root-differs")
                    ),
                )


def discovered(name):
    if name in IGNORED or name.startswith(("bash", "zsh")):
        return None
    homes = []
    for home in (Path.home() / ("." + name), Path.home() / ".config" / name):
        skills = home / "skills"
        if any(link(p) for p in (home.parent, home, skills)) or not skills.is_dir():
            continue
        for child in skills.iterdir():
            if link(child) or child.name.startswith("."):
                continue
            try:
                frontmatter(child / "SKILL.md")
                homes.append(home)
                break
            except ValueError:
                pass
    return homes[0] if len(homes) == 1 else None


def agents(c, a):
    if "agent" not in a:
        for raw in a["skill_source"]:
            if os.name == "nt":
                raw = raw.replace("\\", "/")
            p = (
                Path.home() / raw.split("/", 1)[1]
                if raw.startswith(("~/", "$HOME/"))
                else Path(raw)
            )
            yield None, p.resolve(), None
        return
    for name in a["agent"].split(","):
        home = Path.home() / c.homes[name] if name in c.homes else discovered(name)
        if not home:
            raise ValueError(
                tr("errors-unknown-agent", value=name, list=", ".join(c.homes))
            )
        variable, _, tail = c.redirects.get(name, "").partition("/")
        if variable and Path(os.getenv(variable, "")).is_absolute():
            home = Path(os.environ[variable]) / tail
        else:
            variable = None
        yield name, (home / "skills").resolve(), variable


def overlap(a, b):
    return a.is_relative_to(b) or b.is_relative_to(a)


def select(c, a):
    if not (c.established or "skills_root" in a or c.index.is_file()):
        raise ValueError(tr("migrate-plan-build-no-root"))
    for root in c.roots[1:]:
        if not root.is_dir() or not os.access(root, os.R_OK):
            raise ValueError(tr("indexing-config-root-missing", path=root))
    if c.roots[0].exists() and not c.roots[0].is_dir():
        raise ValueError(tr("indexing-config-root-missing", path=c.roots[0]))
    sources = list(agents(c, a))
    seen = list(c.roots)
    missing = []
    for name, path, var in sources:
        if (
            path.is_relative_to(PACKAGE)
            and path != PACKAGE
            or PACKAGE.is_relative_to(path)
            and PACKAGE != path / "skill-finder"
            and path != PACKAGE
        ):
            raise ValueError(tr("migrate-sources-overlap", path=path, other=PACKAGE))
        if path.name.lower() == "skill-finder":
            raise ValueError(tr("migrate-sources-bootstrap", path=path))
        if path == Path("/etc/codex/skills").resolve() or (
            os.getenv("ProgramData")
            and path == Path(os.environ["ProgramData"]) / "Windsurf/skills"
        ):
            raise ValueError(tr("migrate-sources-administrator", path=path))
        if not path.is_dir() or not os.access(path, os.R_OK):
            if not var:
                missing.append(str(path))
            continue
        for other in seen:
            if overlap(path, other):
                raise ValueError(tr("migrate-sources-overlap", path=path, other=other))
        seen.append(path)
    if missing:
        raise ValueError(
            ", ".join(missing)
            + ": Nothing was changed. If the skills are in another folder, run: skill-finder migrate --skill-source PATH. Migrate then moves the skills from that folder and installs the skill-finder skill there."
        )
    return sources


def scan(sources, a):
    rows = []
    for name, path, _ in sources:
        if path.is_dir():
            for folder in sorted(path.iterdir()):
                if (
                    folder.name.startswith(".")
                    or folder.name in ("plugins", "commands", "prompts")
                    or not folder.is_dir()
                ):
                    continue
                row = candidate(folder, name, a)
                if row:
                    rows.append(row)
    return rows


def bootstrap(folder):
    existing = folder / "skill-finder"
    if existing.resolve() == PACKAGE:
        return None, None
    if not existing.exists():
        return existing, None
    if digest(existing) == digest(PACKAGE):
        return None, None
    backup = (
        folder
        / ".archive/skill-finder-backups"
        / datetime.now().strftime("%Y%m%d-%H%M%S-%f")
    )
    if link(folder / ".archive") or link(backup.parent):
        raise ValueError(f"Linked backup path: {backup}")
    return existing, backup


def install(target, backup):
    """Stage a complete package and keep a recoverable copy before replacement."""
    if target.resolve() == PACKAGE or PACKAGE.is_relative_to(target.resolve()):
        raise ValueError(f"Unsafe bootstrap path: {target}")
    with tempfile.TemporaryDirectory(dir=target.parent) as tmp:
        staged = Path(tmp) / "skill-finder"
        shutil.copytree(PACKAGE, staged, symlinks=True)
        if digest(staged) != digest(PACKAGE):
            raise ValueError(f"Bootstrap copy failed verification: {target}")
        if backup:
            backup.parent.mkdir(parents=True, exist_ok=True)
            target.rename(backup)
        try:
            staged.rename(target)
        except OSError:
            if backup:
                backup.rename(target)
            raise


def index_plan(c, moves):
    meta, old = {}, []
    reason = None
    try:
        meta, old = read(c.index)
    except ValueError as e:
        reason = str(e)
    rebuild = bool(meta and meta["embedding_parameters"] != IDENTITY)
    if rebuild:
        reason = tr("migrate-plan-index-different-encoder")
    by_file = {r["file"]: r for r in old}
    new = {}
    with redirect_stdout(io.StringIO()):
        seen = set()
        for root in c.roots:
            if not root.exists():
                continue
            for _, path, agent, _ in walk(c, root, seen, root):
                try:
                    new[path.as_posix()] = frontmatter(path) | dict(agent=agent)
                except ValueError:
                    pass
    for row in moves:
        path = Path(row["destination"]) / "SKILL.md"
        new[path.as_posix()] = frontmatter(Path(row["source"]) / "SKILL.md") | dict(
            agent=row["agent"] if path.parent.parent != c.roots[0] else None
        )

    def entries(paths, source):
        return [
            dict(file=p, name=source[p]["name"], agent=source[p]["agent"])
            for p in sorted(paths)
        ]

    changed = [
        p
        for p in new.keys() & by_file.keys()
        if rebuild or key(new[p]["embedding_text"]) != key(by_file[p]["embedding_text"])
    ]
    if not c.index.exists():
        reason = (
            tr("migrate-plan-index-missing", path=c.index.as_posix())
            if new
            else tr("migrate-plan-index-no-index-or-skills")
        )
    return dict(
        action="incremental_build" if moves else "none",
        index_missing=not c.index.exists() and bool(new) and bool(moves),
        rebuild_first=rebuild,
        reason=reason,
        model=meta.get("embedding_parameters", {}).get("model"),
        add=entries(new.keys() - by_file.keys(), new) if moves else [],
        update=entries(changed, new) if moves else [],
        remove=entries(by_file.keys() - new.keys(), by_file) if moves else [],
    )


def quote_argument(value):
    """Single-quoted PowerShell literals retain backslashes, dollar signs and spaces."""
    return "'" + value.replace("'", "''") + "'"


def report(c, a, sources, rows):
    root = getattr(c, "destination", c.roots[0])
    moves = [r for r in rows if r["disposition"] in MOVE]
    index = index_plan(c, moves)
    actions = []
    warnings = []

    def action(op, src=None, dst=None, checksum=None):
        actions.append(
            dict(
                seq=len(actions) + 1,
                op=op,
                source=src,
                destination=dst,
                digest=checksum,
            )
        )

    def warn(code, message, agent=None):
        warnings.append(dict(code=code, message=message, skill=None, agent=agent))

    for row in rows:
        if row["disposition"] == "skip_conflict":
            message = tr(
                "migrate-plan-build-conflict-stays",
                name=row["name"],
                holder=row["agent"] or Path(row["source"]).parent.as_posix(),
                reason=row["reason"].rstrip("."),
            )
            warnings.append(
                dict(
                    code="conflict",
                    message=message,
                    agent=row["agent"],
                    skill=row["name"],
                )
            )
    if not root.exists():
        action("create_dir", dst=root.as_posix())
    if (
        "source" not in a
        and "agent" in a
        and not c.pending
        and "agents.home" not in settings_file(c.path)
    ):
        action("seed_config", dst=c.path.as_posix())
    extra = sum(len(arg.split(";")) for arg in a.get("skills_root", [])) - 1
    if extra > 0:
        warn(
            "extra_skill_roots",
            tr("settings-extra-roots", path=root.as_posix(), count=extra),
        )
    if "source" not in a and not (PACKAGE / "SKILL.md").is_file():
        warn(
            "bootstrap_source_missing",
            tr("migrate-plan-build-bootstrap-source-missing", path=PACKAGE),
        )
    source_info = []
    for name, path, var in sources:
        held = [r for r in rows if Path(r["source"]).parent == path]
        selected = [r for r in held if r["disposition"] in MOVE]
        info = dict(
            skill_folder=path.as_posix(),
            candidates=len(held),
            selected=len(selected),
            skipped=len(held) - len(selected),
        )
        if name:
            scope = root / ("." + name)
            if link(scope) or scope.exists() and not scope.is_dir():
                raise ValueError(f"Unsafe scope folder: {scope}")
            info.update(
                name=name,
                home=path.parent.as_posix(),
                redirect_variable=var,
                found=path.is_dir(),
                scope_folder=scope.as_posix(),
            )
            if not path.is_dir():
                warn(
                    "missing_agent",
                    tr(
                        "migrate-plan-build-agent-redirect",
                        agent=name,
                        variable=var,
                        home=path.parent.as_posix(),
                    ),
                    name,
                )
            elif not scope.exists():
                action("create_dir", dst=scope.as_posix())
        source_info.append(info)
        for r in selected:
            src, dst, rhash = r["source"], r["destination"], r["digest"]
            if r["disposition"] != "remove_duplicate":
                temporary = dst + ".migrating-" + uuid.uuid4().hex
                action("copy", src, temporary, rhash)
                action("verify", temporary, src, rhash)
                action("rename", temporary, dst, rhash)
            else:
                action("verify", src, dst, rhash)
            action("remove", src, checksum=rhash)
        if selected and "source" not in a:
            target, backup = bootstrap(path)
            if backup:
                action("backup", target.as_posix(), backup.as_posix())
            if target:
                action("install_bootstrap", PACKAGE.as_posix(), target.as_posix())
    for item in actions:
        if item["destination"] and any(
            Path(item["destination"]).resolve().is_relative_to(r)
            for r in c.roots
            if r != root
        ):
            raise ValueError(
                "Planned write inside another skills root: " + item["destination"]
            )
    totals = Counter(r["disposition"] for r in rows)
    totals = {k: totals[k] for k in sorted(MOVE)} | dict(
        not_moved=len(rows) - len(moves)
    )
    totals.update({"index_" + k: len(index[k]) for k in ("add", "update", "remove")})
    explicit = "skill_source" in a
    base = "skill-finder migrate"
    base += (
        " --source " + quote_argument(a["source"])
        if "source" in a
        else (
            "".join(
                " --skill-source " + quote_argument(p.as_posix()) for _, p, _ in sources
            )
            if explicit
            else " --agent " + a["agent"]
        )
    )
    if "source" in a and "agent" in a:
        base += " --agent " + a["agent"]
    if "index_name" in a:
        base += " --index-name " + quote_argument(a["index_name"])
    if a.get("words"):
        base += (
            " "
            + quote_argument(a["words"][0])
            + (" --exclude" if a.get("exclude") else "")
        )
    for opt in ("config", "index_path"):
        if opt in a:
            base += (
                " --"
                + opt.replace("_", "-")
                + " "
                + quote_argument(Path(a[opt]).resolve().as_posix())
            )
    if "skills_root" in a:
        base += " --skill-root " + quote_argument(root.as_posix())
    if "regex" in a:
        base += (
            " --regex "
            + quote_argument(a["regex"])
            + (" --exclude" if a.get("exclude") else "")
        )
    dry = bool(a.get("dry_run") or a.get("dry_run_json_report"))
    command = base
    for flag in ("no_confirm", "force_rebuild", "dry_run", "dry_run_json_report"):
        if a.get(flag):
            command += " --" + flag.replace("_", "-")
    real = (
        base
        + ("" if "regex" in a or a.get("words") or not dry else ' --regex ".*"')
        + " --no-confirm"
        + (
            " --force-rebuild"
            if index["rebuild_first"] or a.get("force_rebuild")
            else ""
        )
    )
    plan = dict(
        report_version=2 if explicit else 1,
        dry_run=dry,
        command=command,
        real_command=real,
        skills_root=root.as_posix(),
        skills_roots=[r.as_posix() for r in c.roots],
        index_path=c.index.as_posix(),
        agents=[] if explicit else source_info,
        selection=dict(
            mode=(
                "regex_exclude"
                if a.get("exclude")
                else "regex" if "regex" in a else "all"
            ),
            regex=a.get("regex"),
            exclude=bool(a.get("exclude")),
        ),
        skills=rows,
        fs_actions=actions,
        index=index,
        warnings=warnings,
        totals=totals,
        exit_code=0,
    )
    if a.get("words"):
        plan["selection"].update(
            mode="wildcard_exclude" if a.get("exclude") else "wildcard",
            wildcard=a["words"][0],
        )
    if explicit:
        plan["sources"] = source_info
    return plan


def message(identifier, **values):
    return tr("migrate-report-text-" + identifier, **values)


def source_lines(plan):
    for info in plan.get("sources", plan["agents"]):
        counts = message("source-counts", **info)
        if "name" in info:
            yield message("agent-line", name=info["name"], counts=counts, note="")
            yield "  " + info["home"]
            yield "  " + message("skills-folder", folder=info["skill_folder"])
            if info["redirect_variable"]:
                note = (
                    "home-redirected" if info["found"] else "skipped-redirect-missing"
                )
                yield "  " + message(note, variable=info["redirect_variable"])
        else:
            yield info["skill_folder"]
            yield "  " + counts


def scope_details(copies):
    files = [file_checksums(Path(r["source"])) for r in copies]
    names = sorted(set().union(*files))
    different = [name for name in names if len({f.get(name) for f in files}) > 1]
    return message(
        "scope-differs",
        name=copies[0]["name"],
        agents=", ".join(r["agent"] for r in copies),
        files=", ".join(different),
    )


def move_lines(plan, disposition):
    groups = defaultdict(list)
    scoped = defaultdict(list)
    for row in plan["skills"]:
        if row["disposition"] != disposition:
            continue
        groups[(Path(row["source"]).parent, Path(row["destination"]).parent)].append(
            row["name"]
        )
        if disposition == "move_scope":
            scoped[row["name"]].append(row)
    if disposition == "remove_duplicate" and groups:
        yield message(
            "remove-intro-source" if "sources" in plan else "remove-intro-agent"
        )
    for copies in scoped.values():
        yield scope_details(copies)
    for (source, destination), names in groups.items():
        yield message("from", folder=source.as_posix())
        yield "  " + message("to", root=destination.as_posix())
        for name in names:
            yield "    " + name


def skipped_lines(rows):
    groups = defaultdict(list)
    for row in rows:
        if row["disposition"] in MOVE:
            continue
        kind = row["disposition"].removeprefix("skip_")
        if kind == "conflict":
            kind = (
                "conflict-root"
                if row["reason"] == tr("migrate-plan-build-root-differs")
                else "conflict-explicit"
            )
        groups[kind].append(row)
    for kind, copies in groups.items():
        yield message("group-heading", title=message("group-" + kind))
        for row in copies:
            if kind == "bootstrap":
                yield "  " + row["reason"]
            elif row["owner"]:
                yield "  " + message(
                    "link-owner",
                    name=row["name"],
                    owner=row["owner"],
                    reason=row["reason"],
                )
            else:
                yield "  " + message(
                    "skill-reason", name=row["name"], reason=row["reason"]
                )


def other_lines(plan):
    backups = {
        a["source"]: a["destination"] for a in plan["fs_actions"] if a["op"] == "backup"
    }
    for item in plan["fs_actions"]:
        op = item["op"]
        dest = item["destination"]
        if op == "create_dir":
            yield message(
                (
                    "create-skills-root"
                    if dest == plan["skills_root"]
                    else "create-scope-folder"
                ),
                destination=dest,
            )
        elif op == "install_bootstrap":
            yield message(
                "install-replaces" if dest in backups else "install-new",
                destination=dest,
                backup=backups.get(dest),
            )
        elif op == "seed_config":
            yield message("seed-config", destination=dest)


def index_lines(plan):
    index = plan["index"]
    yield message("index-missing-yes" if index["index_missing"] else "index-missing-no")
    yield message("index-path", path=plan["index_path"])
    yield message("model", model=index["model"] or message("model-unknown"))
    if index["rebuild_first"]:
        yield message("index-rebuild-first", encoder=index["reason"])
    elif index["reason"]:
        yield index["reason"]
    for op in ("add", "update", "remove"):
        entries = index[op]
        yield message("index-" + op + "-count", count=len(entries), scopes="")
        for row in sorted(
            entries, key=lambda r: (r["agent"] or "", r["name"], r["file"])
        ):
            agent = row["agent"] or message("scope-global")
            yield "  " + message(
                "index-" + op + "-entry", name=row["name"], agent=f" ({agent})"
            )


def stages(plan):
    rule = plan["selection"]
    selection = (
        tr("python-" + rule["mode"].replace("_", "-"), pattern=rule["wildcard"])
        if "wildcard" in rule
        else message(
            "selection-" + rule["mode"].replace("_", "-"), pattern=rule["regex"]
        )
    )
    yield message("selection-title", selection=selection), source_lines(plan)
    totals = plan["totals"]
    for op, label in [
        ("move_global", "move-global"),
        ("move_scope", "move-scope"),
        ("remove_duplicate", "remove"),
    ]:
        yield message(label + "-title", count=totals[op]), move_lines(plan, op)
    yield message("not-moved-title", count=totals["not_moved"]), skipped_lines(
        plan["skills"]
    )
    yield message("other-title"), other_lines(plan)
    mode = "none" if plan["index"]["action"] == "none" else "incremental"
    yield message("index-title", mode=message("index-mode-" + mode)), index_lines(plan)


def wrap_report(line):
    """Wrap long paths at directory separators and retain every component."""
    while len(line) > 78:
        split = line.rfind(" ", 0, 79)
        if split <= 6:
            split = max(line.rfind("/", 0, 78), line.rfind("\\", 0, 78)) + 1
        if split <= 6:
            split = 78
        yield line[:split]
        line = "    " + line[split:].lstrip()
    yield line


def text_report(plan):
    lines = [
        message("heading-dry-run" if plan["dry_run"] else "heading-plan"),
        message("command", command=plan["command"]),
        message("skills-root", root=plan["skills_root"]),
        message("index", path=plan["index_path"]),
    ]
    if "source_index_name" in plan:
        lines.extend(
            [
                tr(
                    "python-from",
                    name=plan["source_index_name"],
                    path=plan["source_index_path"],
                ),
                tr("python-to", name=plan["index_name"], path=plan["index_path"]),
            ]
        )
        lines.extend(
            "  " + line
            for line in index_lines(
                plan
                | {
                    "index": plan["source_index"],
                    "index_path": plan["source_index_path"],
                }
            )
        )
        for row in plan["skills"]:
            lines.append(
                f"{row['agent'] or 'global'} {row['source']} -> {row['destination'] or row['reason']}"
            )
    for number, (title, body) in enumerate(stages(plan), 1):
        lines.extend(["", message("stage-heading", number=number, title=title)])
        lines.extend("  " + line for line in (list(body) or [message("none")]))
    totals = plan["totals"]
    lines.extend(
        [
            "",
            message(
                "summary",
                **{
                    "global": totals["move_global"],
                    "scope": totals["move_scope"],
                    "removals": message(
                        "removal-count", count=totals["remove_duplicate"]
                    ),
                    "not_moved": totals["not_moved"],
                },
            ),
        ]
    )
    lines.append(
        message(
            "warnings-count" if plan["warnings"] else "warnings-none",
            count=len(plan["warnings"]),
        )
    )
    lines.extend(
        message("warning-item", message=w["message"]) for w in plan["warnings"]
    )
    lines.append(message("exit-code-aim", code=plan["exit_code"]))
    lines.append(message("run-for-real", command=plan["real_command"]))
    return "\n".join(part for line in lines for part in wrap_report(line))


def save(plan, raw):
    output = Path(raw).resolve()
    if output.is_dir() or raw.endswith(("/", "\\")):
        output /= "skill-finder.plan.json"
    elif not output.suffix:
        output = output.with_suffix(".json")
    if not output.parent.is_dir():
        raise ValueError(
            f"Output folder {output.parent} does not exist. Create it or choose another --persist-plan location."
        )
    body = (
        text_report(plan)
        if output.suffix.lower() in (".txt", ".text", ".md")
        else json.dumps(plan, indent=2, ensure_ascii=False)
    )
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        path = Path(tmp) / "plan"
        path.write_text(body + "\n", encoding="utf8")
        path.replace(output)
    print(tr("main-plan-saved", path=output))


def keypress():
    if os.name == "nt":
        import msvcrt

        char = msvcrt.getwch()
        if char in ("\0", "\xe0"):
            return {"H": "up", "P": "down"}.get(msvcrt.getwch(), "")
        return char
    import tty, termios, select

    fd = sys.stdin.fileno()
    original = termios.tcgetattr(fd)
    try:
        tty.setraw(fd)
        char = os.read(fd, 1)
        if char == b"\x1b" and select.select([fd], [], [], 0.1)[0]:
            return {b"[A": "up", b"[B": "down"}.get(os.read(fd, 2), "")
        return char.decode(errors="ignore")
    finally:
        termios.tcsetattr(fd, termios.TCSADRAIN, original)


def checklist(rows):
    groups = defaultdict(list)
    for row in rows:
        if not row["disposition"]:
            groups[row["name"]].append(row)
    boxes = []
    for group in groups.values():
        boxes.extend(
            [group] if len({r["digest"] for r in group}) == 1 else [[r] for r in group]
        )
    if not boxes:
        return True
    marked = [True] * len(boxes)
    pos = 0
    while True:
        for i, box in enumerate(boxes):
            print(
                ">" if i == pos else " ",
                "[x]" if marked[i] else "[ ]",
                box[0]["name"],
                ", ".join(r["agent"] or r["source"] for r in box),
            )
        print(
            "Arrows move, Space toggles, a toggles all, Enter accepts, q cancels.",
            flush=True,
        )
        key = keypress()
        if key in ("\r", "\n"):
            break
        if key in ("q", "\x1b", "\x03"):
            return False
        if key == " ":
            marked[pos] = not marked[pos]
        if key == "a":
            marked = [not all(marked)] * len(boxes)
        pos = (pos + int(key == "down") - int(key == "up")) % len(boxes)
    for enabled, box in zip(marked, boxes):
        if not enabled:
            for row in box:
                row.update(disposition="skip_unselected", reason="Not selected.")
    return True


def confirm(prompt, default):
    try:
        answer = input(prompt + " ").lower().strip()
        return (
            answer in {"yes", "y", *tr("main-answer-yes").lower().split()}
            or default
            and not answer
        )
    except EOFError:
        return False


def execute(c, a, plan):
    if plan["index"]["rebuild_first"]:
        build(c, dict(command="rebuild"), seed=False)
    for item in plan["fs_actions"]:
        if item["op"] == "create_dir":
            Path(item["destination"]).mkdir(parents=True, exist_ok=True)
        if item["op"] == "seed_config":
            c.seed()
    changed = set()
    failed = False
    for row in plan["skills"]:
        if row["disposition"] not in MOVE:
            continue
        src = Path(row["source"])
        dst = Path(row["destination"])
        try:
            transfer(src, dst, row["digest"])
            changed.add(src.parent)
            print(
                src,
                (
                    "removed duplicate"
                    if row["disposition"] == "remove_duplicate"
                    else "moved"
                ),
                dst,
            )
        except (OSError, ValueError) as e:
            failed = True
            print(src, "failed", e)
    for folder in sorted(changed):
        try:
            target, backup = bootstrap(folder)
            if target:
                install(target, backup)
        except (OSError, ValueError) as e:
            print(folder, "failed", e)
            failed = True
    if changed:
        build(c, dict(command="build"), seed=False)
        if not c.established:
            print(
                "To keep these roots set SKILL_ROOT="
                + ";".join(p.as_posix() for p in c.roots)
            )
    return int(failed)


def migrate(c, a):
    if "source" in a:
        from transfers import migrate_index

        return migrate_index(c, a)
    dry = a.get("dry_run") or a.get("dry_run_json_report")
    try:
        sources = select(c, a)
        rows = scan(sources, a)
        if (
            not dry
            and not a.get("words")
            and "pattern" not in a
            and not checklist(rows)
        ):
            print(tr("main-cancelled"))
            return 0
        classify(rows, getattr(c, "destination", c.roots[0]))
        plan = report(c, a, sources, rows)
        if "persist_plan" in a:
            save(plan, a["persist_plan"])
    except ValueError as e:
        print(str(e))
        return 2
    if dry:
        if "persist_plan" not in a:
            print(
                json.dumps(plan, ensure_ascii=False)
                if a.get("dry_run_json_report")
                else text_report(plan)
            )
        return 0
    if "source" not in a and not (PACKAGE / "SKILL.md").is_file():
        print(tr("migrate-plan-build-bootstrap-source-missing", path=PACKAGE))
        return 1
    print(text_report(plan))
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
        n = plan["totals"]
        moves = n["move_global"] + n["move_scope"]
        if not confirm(
            tr(
                "main-move-question-sources",
                moves=moves,
                folders=moves + n["remove_duplicate"],
            ),
            False,
        ):
            return 0
    return execute(c, a, plan)
