"""Resolve effective settings once per invocation, retaining each path's origin."""

import os, re, sys, tempfile, tomllib
from pathlib import Path
from types import SimpleNamespace
from messages import tr, PACKAGE
from config_move import MAIN, LOCAL, parse, expand, move, pending_overlay

DEFAULTS = [".archive", ".system", ".git", ".obsidian", ".index"]
HOMES = {
    n: "." + n
    for n in "claude codex gemini cursor copilot kiro cline roo kilo junie factory qwen augment vibe trae trae-cn openhands aider-desk agents".split()
}
HOMES.update(
    windsurf=".codeium/windsurf",
    **{n: ".config/" + n for n in "opencode crush devin amp goose".split()},
)
REDIRECT = dict(
    claude="CLAUDE_CONFIG_DIR",
    codex="CODEX_HOME",
    gemini="GEMINI_CLI_HOME/.gemini",
    copilot="COPILOT_HOME",
    vibe="VIBE_HOME",
    **{n: "XDG_CONFIG_HOME/" + n for n in "opencode crush devin".split()},
)
TEMPLATE = """[skills]
# Ordered absolute roots, default package. Example: ["D:/Team", "D:/Personal"]
root =
# Array of ignored folders. Defaults to .archive, .system, .git, .obsidian and .index.
exclude_paths =
# Additional folder globs as an array, default none.
include_dirs =
# Integer scan depth, default 1. Use 0 for unlimited.
discovery_depth =

[index]
# Database path string, default skill-finder.index.sqlite under the first root.
path =

[model]
# Cache directory string, default package models folder.
location =

[log]
# Directory string, default index state directory. Empty string disables logging.
path =
# Filename string, default index.log. Empty string disables logging.
name =

[output]
# Search result limit, integer 1 to 100, default 5.
max_results_default =
# Interface language string, default auto.
language =
"""


def read(path, required=False):
    try:
        if not required and not path.exists():
            return {}
        data = parse(path.read_text(encoding="utf8"))
    except tomllib.TOMLDecodeError as e:
        position = re.search(r"line (\d+), column (\d+)", str(e))
        raise ValueError(
            tr(
                "settings-file-invalid",
                path=path,
                detail=str(e).split(" (at")[0],
                line=position[1] if position else 1,
                column=position[2] if position else 1,
            )
        ) from None
    except (OSError, UnicodeError):
        raise ValueError(tr("settings-file-unreadable", path=path)) from None
    result = {}
    for section, values in data.items():
        if section == "index" and isinstance(values, list):
            result["named"] = definitions(values, path.parent)
            continue
        if not isinstance(values, dict):
            raise ValueError(tr("config-section-not-table", name=section))
        for k, v in values.items():
            result[section + "." + k] = (v, path.parent)
    return result


class Settings(SimpleNamespace):
    def seed(self):
        path = self.path
        if self.pending or path.name == LOCAL:
            return
        try:
            previous = path.read_bytes() if path.exists() else None
            parsed = read(path)
            if "agents.home" in parsed:
                return
            content = previous if previous is not None else TEMPLATE.encode()
            for name, defaults in [("home", HOMES), ("redirect", REDIRECT)]:
                if "agents." + name not in parsed:
                    content += (
                        "\n[agents."
                        + name
                        + "]\n"
                        + "".join(f'{k} = "{v}"\n' for k, v in defaults.items())
                    ).encode()
            with tempfile.TemporaryDirectory(dir=path.parent) as tmp:
                source = Path(tmp) / MAIN
                source.write_bytes(content)
                if previous is None:
                    os.link(source, path)
                elif previous == path.read_bytes():
                    source.replace(path)
        except (OSError, ValueError) as e:
            print(f"Warning: {path}: {e}")


def offer(package, args):
    native = package / "bin" / MAIN
    if not (
        args["command"] in ("build", "rebuild")
        and sys.stdin.isatty()
        and sys.stderr.isatty()
    ):
        return
    if ((package / LOCAL).exists() and not pending_overlay(package)) or not all(
        os.access(p, os.W_OK) for p in (package, native.parent, native)
    ):
        return
    for file in (native, native.with_name(LOCAL)):
        if file.exists():
            print(f"{file} -> {package/file.name}", file=sys.stderr)
    print(
        tr("python-move") + "\n" + tr("python-move-prompt") + " ",
        end="",
        file=sys.stderr,
        flush=True,
    )
    try:
        approved = input().strip().lower() in ("y", "yes")
    except EOFError:
        return
    if approved:
        try:
            move(package, lambda: resolve(args, package))
        except (ValueError, OSError) as e:
            error = OSError if isinstance(e, OSError) else ValueError
            raise error(f"{native} -> {package/MAIN}: {e}") from None


def paths(values, source):
    result = []
    for i, value in enumerate(values, 1):
        if not isinstance(value, str) or not value.strip():
            raise ValueError(f"{source} entry {i}: supply a nonempty path.")
        path = Path(
            expand(value, source) if source == "skills.root" else value.strip(" \t")
        )
        if source == "skills.root" and not path.is_absolute():
            raise ValueError(tr("settings-root-relative", root=path))
        path = path.resolve()
        if path not in result:
            result.append(path)
    if not result:
        raise ValueError(source + ": supply a nonempty path array.")
    return result


class SelectionError(ValueError):
    """An invalid command selection must fail before opening any database."""


def reject(value):
    raise SelectionError(tr("python-selection", value=value))


def definitions(tables, base):
    result = {}
    if not tables:
        reject("[[index]]")
    for table in tables:
        if not isinstance(table, dict) or not isinstance(table.get("roots"), list):
            reject("index.roots")
        roots = paths(table["roots"], "skills.root")
        name = roots[0].name if table.get("name") is None else table["name"]
        if (
            not isinstance(name, str)
            or not name
            or name.strip() != name
            or "," in name
            or name in result
        ):
            reject(name)
        desc = table.get("description")
        if desc is not None and not isinstance(desc, str):
            reject("index.description")
        raw = table.get("path")
        if raw is not None and (not isinstance(raw, str) or not raw.strip()):
            reject("index.path")
        index = (
            (base / expand(raw, "index.path")).resolve()
            if raw
            else roots[0] / "skill-finder.index.sqlite"
        )
        result[name] = (roots, index, desc)
    return result


def same(x, y):
    return x == y or (x.exists() and y.exists() and x.samefile(y))


def locations(data):
    legacy = any(
        data.get(k, (None,))[0] is not None for k in ("skills.root", "index.path")
    )
    if legacy and "named" in data:
        reject("[[index]]")
    return legacy or "named" in data


def resolve(a, package=PACKAGE):
    main = package / MAIN
    explicit = Path(a["config"]).resolve() if "config" in a else None
    if explicit and explicit.is_relative_to((package / "bin").resolve()):
        raise ValueError(tr("settings-selected-unreadable", path=explicit))
    if not explicit and not main.exists() and (package / "bin" / MAIN).exists():
        offer(package, a)
    base = read(main)
    local = {} if pending_overlay(package) else read(package / LOCAL)
    auto = base | local
    if "named" in base:
        auto["named"] = base["named"] | local.get("named", {})
    locations(auto)
    custom = read(explicit, True) if explicit else {}
    data = auto | custom
    if locations(custom):
        named = custom.get("named")
    elif "SKILL_ROOT" in os.environ:
        roots = paths(os.environ["SKILL_ROOT"].split(";"), "SKILL_ROOT")
        named = definitions([{"roots": [str(r)]} for r in roots], package)
    else:
        named = auto.get("named")
    if named:
        return select_targets(a, main, explicit, data, named)
    cfg = configure(a, main, explicit, data, custom)
    cfg.name = cfg.roots[0].name
    cfg.description = None
    if a.get("index_name", cfg.name) != cfg.name or "source" in a:
        reject(a.get("index_name"))
    cfg.targets = [cfg]
    return cfg


def select_targets(a, main, explicit, data, named):
    selected = a.get("index_name", "").split(",") if "index_name" in a else list(named)
    if len(set(selected)) != len(selected) or set(selected) - named.keys():
        reject(a.get("index_name"))
    files = []
    for roots, index, desc in named.values():
        if any(same(index, p) for p in files):
            reject(index)
        files.append(index)
    if "index_path" in a:
        direct = Path(a["index_path"]).resolve()
        selected = [n for n, v in named.items() if same(v[1], direct)]
        if not selected:
            if (
                len(named) > 1
                and a["command"] in ("build", "migrate")
                and not a.get("skills_root")
            ):
                reject(direct)
            selected = [next(iter(named))]
    if len(selected) > 1 and (a.get("skills_root") or a["command"] == "migrate"):
        reject(selected)
    configs = {}
    for name, (roots, index, desc) in named.items():
        if name not in selected and name != a.get("source"):
            continue
        values = {
            "skills.root": ([str(r) for r in roots], main.parent),
            "index.path": (str(index), main.parent),
        }
        args = a if name in selected else {"command": "list"}
        cfg = configure(args, main, explicit, data | values, values)
        if getattr(cfg, "destination", roots[0]) not in roots:
            reject(cfg.destination)
        if args["command"] == "migrate":
            cfg.roots = roots
        cfg.name = name
        cfg.description = desc
        configs[name] = cfg
    targets = [v for n, v in configs.items() if n in selected]
    cfg = targets[0]
    cfg.targets = targets
    if "source" in a:
        src = configs.get(a["source"])
        if (
            not src
            or src is cfg
            or any(
                x.is_relative_to(y) or y.is_relative_to(x)
                for x in src.roots
                for y in cfg.roots
            )
        ):
            reject(a["source"])
        cfg.source = src
    return cfg


def configure(a, main, explicit, data, custom):
    package = main.parent

    def get(key, default=None):
        v = data.get(key, (None, None))[0]
        return default if v is None else v

    def path(key, default):
        val = get(key)
        if val is None:
            return default
        if not isinstance(val, str) or not val.strip():
            raise ValueError(tr("settings-string-required", setting=key))
        return (data[key][1] / expand(val, key)).resolve()

    def tier(key):
        if custom.get(key, (None,))[0] is not None:
            return 3
        return int(get(key) is not None)

    for section in ["agents.home", "agents.redirect"]:
        if section in data and not isinstance(data[section][0], dict):
            raise ValueError(tr("config-section-not-table", name=section))
    root = get("skills.root")
    level = tier("skills.root")
    if level < 3 and "SKILL_ROOT" in os.environ:
        roots = paths(os.environ["SKILL_ROOT"].split(";"), "SKILL_ROOT")
        level = 2
    elif level:
        roots = paths(root if isinstance(root, list) else [root], "skills.root")
    else:
        roots = [package]
    index = roots[0] / "skill-finder.index.sqlite"
    if "index_path" in a:
        index = Path(a["index_path"]).resolve()
    elif tier("index.path") >= level:
        index = path("index.path", index)
    if a["command"] == "migrate" and a.get("skills_root"):
        first = a["skills_root"][0].split(";")[0].strip()
        if not level and not tier("index.path") and "index_path" not in a:
            index = Path(first).resolve() / "skill-finder.index.sqlite"
    state = Path(str(index) + ".state")
    name = get("log.name", "index.log")
    log = None
    if name != "" and get("log.path") != "":
        if (
            not isinstance(name, str)
            or name in (".", "..")
            or re.search(r"[/\\]|^[a-zA-Z]:", name)
        ):
            raise ValueError(tr("settings-log-name"))
        log = path("log.path", state) / name
    cfg = Settings(
        path=explicit or main,
        pending=not main.exists() and (package / "bin" / MAIN).exists(),
        index=index,
        state=state,
        log=log,
        models=path("model.location", package / "models"),
        roots=roots,
        established=bool(level),
        maximum=get("output.max_results_default", 5),
        language=get("output.language", "auto"),
        depth=a.get("discovery_depth", get("skills.discovery_depth", 1)),
        exclude=get("skills.exclude_paths", DEFAULTS),
        include=get("skills.include_dirs", []),
        homes=(
            get("agents.home", HOMES).copy()
            if isinstance(get("agents.home", HOMES), dict)
            else {}
        ),
        redirects=get(
            "agents.redirect", {} if "agents.home" in data else REDIRECT
        ).copy(),
    )
    if a.get("skills_root"):
        edited = paths(
            (
                [v for raw in a["skills_root"] for v in raw.split(";")]
                if a["command"] == "build"
                else [first]
            ),
            "--skills-root",
        )
        if a["command"] == "build":
            cfg.roots = edited
        else:
            cfg.destination = edited[0]
            cfg.roots = list(dict.fromkeys(edited + (roots if level else [])))
    validate(cfg, a)
    return cfg


def validate(c, a):
    if type(c.maximum) != int or not 1 <= c.maximum <= 100:
        raise ValueError(tr("config-max-results-invalid"))
    if type(c.depth) != int or c.depth < 0:
        raise ValueError(tr("indexing-config-depth-invalid"))
    if not isinstance(c.language, str):
        raise ValueError(tr("config-language-invalid"))
    if c.models.is_file():
        raise ValueError(
            tr(
                "settings-model-location-is-file",
                setting="model.location",
                path=c.models,
            )
        )
    for key, values in [
        ("skills.exclude_paths", c.exclude),
        ("skills.include_dirs", c.include),
        ("--exclude-path", a.get("exclude_path", [])),
    ]:
        if not isinstance(values, list):
            raise ValueError(tr("indexing-config-invalid-glob", setting=key))
        for v in values:
            if (
                not isinstance(v, str)
                or not v
                or ".." in re.split(r"[/\\]", v)
                or (key == "skills.include_dirs" and ".." in v)
                or re.match(r"[/\\]|^.:", v)
            ):
                raise ValueError(
                    tr("indexing-config-unsafe-glob", setting=key, pattern=v)
                )
            if v.count("[") != v.count("]") or v.count("{") != v.count("}"):
                raise ValueError(tr("indexing-config-invalid-glob", setting=key))
    c.exclude = c.exclude + a.get("exclude_path", [])
    for name, value in c.homes.items():
        if value is None:
            value = c.homes[name] = HOMES.get(name)
        if (
            not re.fullmatch("[a-z0-9][a-z0-9-]*", name)
            or not isinstance(value, str)
            or not value
            or Path(value).is_absolute()
            or ".." in Path(value).parts
        ):
            raise ValueError(
                "agents.home." + name + ": use a valid profile-relative folder."
            )
    for name, value in list(c.redirects.items()):
        if value is None:
            value = c.redirects[name] = REDIRECT.get(name, "")
        if (
            name not in c.homes
            or not isinstance(value, str)
            or ".." in Path(value).parts
        ):
            raise ValueError(
                "agents.redirect." + name + ": use a known agent and variable."
            )
