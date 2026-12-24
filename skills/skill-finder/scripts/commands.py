"""Command-specific long options and unique prefixes."""

import regex, textwrap
from messages import tr

OPTIONS = {
    "build": "skills-root summary description discovery-depth exclude-path verbose",
    "rebuild": "summary description verbose",
    "search": "top-n debug root-only all agent",
    "list": "verbose regex root-only all agent",
    "stats": "agent",
    "migrate": "source skills-root skill-root regex exclude agent skill-source dry-run dry-run-json-report persist-plan no-confirm force-rebuild",
}
FLAGS = "help summary verbose debug root-only all exclude dry-run dry-run-json-report no-confirm force-rebuild".split()
REPEATED = "skills-root skill-root exclude-path skill-source".split()


def vocabulary(command):
    return ("help config index-path index-name " + OPTIONS[command]).split()


def option(command, raw):
    names = vocabulary(command)
    if raw in names:
        return raw
    found = [n for n in names if n.startswith(raw)]
    if len(found) != 1:
        raise ValueError(
            tr(
                "cli-option-ambiguous" if found else "cli-option-unsupported-anywhere",
                option="--" + raw,
                command=command,
                names=", ".join("--" + n for n in found),
            )
        )
    return found[0]


def parse(args):
    args = list(args)
    first = args[0] if args else ""
    if first in ("-h", "--help"):
        return dict(help=True, command="")
    found = [c for c in OPTIONS if first and c.startswith(first)]
    if len(found) > 1:
        raise ValueError(
            tr("help-ambiguous-shortcut", word=first, matches=", ".join(found))
        )
    if found:
        args.pop(0)
    elif any(a.startswith("-") for a in args):
        raise ValueError(tr("cli-implicit-search-options"))
    cmd = found[0] if found else "search"
    out = dict(command=cmd, words=[])
    while args:
        raw = args.pop(0)
        if raw == "--":
            out["words"].extend(args)
            break
        if raw == "-h":
            raw = "--help"
        if not raw.startswith("--"):
            out["words"].append(raw)
            continue
        raw, assign, val = raw[2:].partition("=")
        name = option(cmd, raw)
        key = name.replace("-", "_")
        if name == "skill-root":
            key = "skills_root"
        if name in FLAGS:
            if assign:
                raise ValueError(tr("cli-option-no-value", option="--" + name))
            val = True
        elif not assign:
            if args and (name != "persist-plan" or not args[0].startswith("-")):
                val = args.pop(0)
            elif name == "persist-plan":
                val = "skill-finder.plan.json"
            else:
                raise ValueError(tr("cli-value-missing", option="--" + name))
        if val == "" and name != "description":
            raise ValueError(tr("cli-value-missing", option="--" + name))
        if name in REPEATED:
            out.setdefault(key, []).append(val)
        elif key in out:
            raise ValueError(tr("cli-option-repeated", option="--" + name))
        else:
            out[key] = val
    if cmd == "migrate" and not out.get("help"):
        if "source" in out:
            if "index_name" not in out or "skill_source" in out or "," in out["source"]:
                raise ValueError(tr("python-transfer-options"))
        elif ("agent" in out) == ("skill_source" in out):
            raise ValueError("Select either --agent or --skill-source for migration.")
        if "skills_root" in out and not out["skills_root"][0].split(";")[0].strip():
            raise ValueError(tr("cli-value-missing", option="--skill-root"))
    if "index_name" in out and "index_path" in out:
        raise ValueError(tr("python-selection", value=out["index_name"]))
    validate(out)
    return out


def validate(a):
    cmd = a["command"]
    if a.get("all") and a.get("root_only"):
        raise ValueError(tr("cli-scope-conflict"))
    if a.get("exclude") and not a.get("regex") and not a["words"]:
        raise ValueError(tr("cli-exclude-needs-regex"))
    if "discovery_depth" in a:
        if not a["discovery_depth"].isdecimal():
            raise ValueError(tr("cli-depth-invalid", raw=a["discovery_depth"]))
        a["discovery_depth"] = int(a["discovery_depth"])
    if "regex" in a:
        try:
            a["pattern"] = regex.compile(a["regex"], regex.I)
        except regex.error:
            raise ValueError(tr("listing-regex-invalid")) from None
    if (
        cmd in ("list", "migrate")
        and a["words"]
        and a["words"][0].count("[") != a["words"][0].count("]")
    ):
        raise ValueError(tr("listing-wildcard-invalid"))
    if cmd in ("list", "migrate") and (len(a["words"]) + int("regex" in a) > 1):
        raise ValueError(tr("cli-list-one-pattern"))
    if cmd not in ("search", "list", "migrate") and a["words"]:
        raise ValueError(tr("cli-positional-not-accepted", command=cmd))
    if "agent" in a:
        names = a["agent"].split(",")
        if cmd != "migrate" and len(names) > 1:
            raise ValueError(tr("cli-agent-one-name", raw=a["agent"]))
        for name in names:
            if not regex.fullmatch("[a-z0-9][a-z0-9-]*", name):
                raise ValueError(tr("cli-agent-names-invalid"))
            if names.count(name) > 1:
                raise ValueError(tr("cli-agent-repeated", name=name))


def paragraph(text, indent=0):
    for line in text.splitlines():
        pad = " " * indent
        continued = pad
        if line.startswith("  ") and ":  " in line:
            continued = " " * len(line[: line.index(":") + 1].ljust(18))
        print(
            textwrap.fill(
                line,
                70,
                initial_indent=pad,
                subsequent_indent=continued,
                break_long_words=False,
                break_on_hyphens=False,
                replace_whitespace=False,
            )
        )


USAGE = {
    "help": ", -h",
    "index-name": " NAME[,NAME...]",
    "agent": " NAME",
    "source": " NAME",
    "description": " TEXT",
    "discovery-depth": " N",
    "top-n": " N",
    "exclude-path": " GLOB",
    "regex": " PATTERN",
    "persist-plan": " [PATH]",
}


def help_text(command, homes):
    paragraph(tr("help-" + (command or "header")))
    if not command:
        paragraph(tr("help-commands"))
    paragraph(tr("help-options-heading"))
    for name in sorted(
        set(n for c in ([command] if command else OPTIONS) for n in vocabulary(c))
    ):
        print("  --" + name + USAGE.get(name, "" if name in FLAGS else " PATH"))
        identifier = {
            "index-name": "python-index-name",
            "source": "python-source",
            "skill-root": "python-skill-root",
            "config": "python-config",
        }.get(name, "help-opt-" + name)
        paragraph(tr(identifier), 4)
    paragraph(tr("help-common"))
    paragraph(tr("python-help"))
    if command in ("", "migrate"):
        paragraph(tr("help-agent-paths-heading"))
        for name, home in homes.items():
            print(f"  {name}  ~/{home}/skills")
        paragraph(tr("help-agent-paths-note"))
    examples = tr("help-examples-migrate" if command == "migrate" else "help-examples")
    if command and command != "migrate":
        examples = "\n".join(
            [examples.splitlines()[0]]
            + [
                line
                for line in examples.splitlines()
                if line.startswith("  skill-finder " + command + " ")
                and not line.endswith(chr(96))
            ]
        )
    paragraph(examples)
    if command != "migrate":
        paragraph(
            "  skill-finder "
            + (command or "list")
            + " --index-name team"
            + (" review" if command == "search" else "")
        )
