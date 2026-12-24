"""Run with python scripts/skill-finder.py after python -m pip install -r scripts/requirements.txt."""

import sys, json, sqlite3

sys.dont_write_bytecode = True


def process(targets, args, operation):
    failed = False
    for target in targets:
        try:
            operation(target, args)
        except (ValueError, OSError, sqlite3.Error) as e:
            from messages import tr

            print(target.name, target.index, tr("maintenance-failed", error=e))
            failed = True
    return int(failed)


def main():
    from commands import parse, help_text
    from messages import tr, language
    from settings import resolve, HOMES, SelectionError

    try:
        a = parse(sys.argv[1:])
        if a.get("help"):
            help_text(a["command"], HOMES)
            return 0
        cmd = a["command"]
        if (
            cmd == "migrate"
            and not a["words"]
            and not any(a.get(k) for k in ("regex", "dry_run", "dry_run_json_report"))
            and not sys.stdin.isatty()
        ):
            raise ValueError(tr("main-terminal-needed"))
    except ValueError as e:
        print(json.dumps(dict(error=str(e))) if sys.argv[1:2] == ["search"] else str(e))
        return 2
    try:
        from indexing import build
        from finder import search, inspect

        try:
            c = resolve(a)
        except SelectionError as e:
            print(json.dumps(dict(error=str(e))) if cmd == "search" else str(e))
            return 2
        language(c.language, cmd)
        if cmd == "search":
            try:
                response = search(c, a)
            except (ValueError, OSError) as e:
                response = dict(error=str(e))
            print(
                json.dumps(
                    response,
                    ensure_ascii=False,
                    indent=2 if a.get("debug") and sys.stdin.isatty() else None,
                )
            )
        elif cmd in ("stats", "list"):
            return process(c.targets, a, inspect)
        elif cmd == "migrate":
            from migration import migrate

            return migrate(c, a)
        else:
            return process(c.targets, a, build)
        return 0
    except (OSError, ValueError, sqlite3.Error) as e:
        print(
            json.dumps(dict(error=str(e)))
            if cmd == "search"
            else tr("maintenance-failed", error=e)
        )
        return 1


if __name__ == "__main__":
    for stream in (sys.stdout, sys.stderr, sys.stdin):
        if stream is not None:
            stream.reconfigure(encoding="utf-8")
    try:
        sys.exit(main())
    except ImportError as e:
        print(
            f"Python dependency unavailable ({e.name}). From the skill-finder package run python -m pip install -r scripts/requirements.txt"
        )
        sys.exit(1)
