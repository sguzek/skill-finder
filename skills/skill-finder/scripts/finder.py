"""Read-only index interrogation, search validation and deterministic ranking."""

from collections import Counter
from datetime import datetime, timezone
from fnmatch import fnmatchcase
import json, math, regex, struct, sys, unicodedata
from encoder import IDENTITY, MODEL, Encoder, normalize, key
from storage import read
from indexing import warning_count
from messages import tr


def check_agent(c, rows, name):
    known = sorted({r["agent"] for r in rows if r["agent"]})
    if name is not None and name not in known and name not in c.homes:
        raise ValueError(
            tr(
                "errors-unknown-agent",
                value=name,
                list=", ".join(known) or tr("errors-none-indexed"),
            )
        )


def visible(rows, agent, all_rows):
    scope = [
        r for r in rows if (all_rows or not r["nested"]) and r["agent"] in (None, agent)
    ]
    hidden = {r["name"] for r in scope if r["agent"]}
    return [r for r in scope if r["agent"] or r["name"] not in hidden]


def escape(text):
    return (
        text.replace("\\", "\\\\")
        .replace("\r", "\\r")
        .replace("\n", "\\n")
        .replace("\t", "\\t")
    )


def listing(rows, a):
    pattern = a["words"][0].lower() if a["words"] else "*"
    if a.get("verbose"):
        print("skill\tdescription\ttype\tfile\tagent")
    for r in sorted(rows, key=lambda r: (r["name"], r["file"])):
        if "pattern" in a:
            if not a["pattern"].search(r["name"], timeout=0.1):
                continue
        elif not fnmatchcase(r["name"].lower(), pattern):
            continue
        fields = [r["name"]]
        if a.get("verbose"):
            fields.extend(
                [
                    " ".join(r["description"].split()),
                    "nested" if r["nested"] else "root",
                    r["file"],
                    r["agent"] or "global",
                ]
            )
        print("\t".join(map(escape, fields)))


def counts(rows, indent=""):
    print(indent + tr("maintenance-skills-total", total=len(rows)))
    scopes = Counter(r["agent"] or "global" for r in rows)
    for name in sorted(scopes, key=lambda n: (n != "global", n)):
        print(indent + tr("maintenance-scope-count", scope=name, count=scopes[name]))


def inspect(c, a):
    meta, rows = read(c.index, "index_path" in a)
    print("index:", c.name)
    print(
        "description:",
        escape(c.description if c.description is not None else "(not set)"),
    )
    print("path:", c.index.as_posix())
    agent = a.get("agent")
    check_agent(c, rows, agent)
    if a["command"] == "list":
        listing(visible(rows, agent, not a.get("root_only")), a)
        return
    if agent:
        rows = [r for r in rows if r["agent"] in (None, agent)]
    print(tr("maintenance-index-file", name=c.index.name))
    print(tr("maintenance-index-location", path=c.index.parent.as_posix()))
    counts(rows)
    if "skill_roots" not in meta:
        print(tr("settings-unavailable"))
    for root in meta.get("skill_roots", []):
        print(tr("settings-root", path=root["path"]))
        owned = set(root["skill_ids"])
        counts([r for r in rows if r["skill_id"] in owned], "  ")
    desc = meta.get("description", tr("maintenance-description-unset"))
    print(
        tr(
            "maintenance-description",
            text=desc.replace("\n", "\\n").replace("\r", "\\r"),
        )
    )
    print(tr("maintenance-built", built=meta["built_at"]))
    age = datetime.now(timezone.utc) - datetime.fromisoformat(meta["built_at"])
    print(tr("maintenance-age", age=str(int(age.total_seconds())) + " s"))
    print(tr("maintenance-model", model=meta["embedding_parameters"]["model"]))
    print(tr("maintenance-warnings", count=warning_count(c.log)))
    print(tr("maintenance-log", path=c.log or "disabled"))
    if meta["embedding_parameters"] != IDENTITY:
        print(tr("errors-stats-identity-warning", path=c.index))


def literal(name, query):
    boundary = r"[\p{L}\p{N}\p{M}_:-]"
    name = unicodedata.normalize("NFC", name).lower()
    query = unicodedata.normalize("NFC", query).lower()
    return bool(
        regex.search(
            "(?<!" + boundary + ")" + regex.escape(name) + "(?!" + boundary + ")", query
        )
    )


def vector(blob):
    return struct.unpack("<768f", blob)


def score(q, s):
    dot = left = right = 0.0
    for a, b in zip(q, s):
        dot += a * b
        left += a * a
        right += b * b
    return (
        max(0.0, min(1.0, dot / (math.sqrt(left) * math.sqrt(right))))
        if left and right
        else 0.0
    )


def request(c, a):
    if not sys.stdin.isatty():
        raw = sys.stdin.read()
        if raw.strip():
            try:
                return json.loads(raw)
            except json.JSONDecodeError as e:
                raise ValueError(tr("errors-invalid-json", detail=e)) from None
    if not a["words"]:
        raise ValueError(tr("errors-no-command-query"))
    limit = a.get("top_n", c.maximum)
    if isinstance(limit, str) and limit.isdecimal():
        limit = int(limit)
    entries = [
        dict(query=w, top_n=limit, debug=a.get("debug", False)) for w in a["words"]
    ]
    return entries[0] if len(entries) == 1 else entries


def validate(raw, c, a):
    if raw.get("tool", "skill_search") != "skill_search":
        raise ValueError(tr("errors-unknown-tool", value=raw["tool"]))
    if not isinstance(raw.get("query"), str):
        raise ValueError(tr("errors-missing-query"))
    text = normalize(raw["query"])
    if not key(text):
        raise ValueError(tr("errors-empty-query"))
    limit = raw.get("top_n", c.maximum)
    if type(limit) != int or not 1 <= limit <= 100:
        raise ValueError(tr("errors-top-n", value=limit, default=c.maximum))
    if not isinstance(raw.get("debug", False), bool) or not isinstance(
        raw.get("agent", ""), str
    ):
        raise ValueError(
            tr("errors-invalid-json", detail="Use a boolean debug and a string agent.")
        )
    return dict(
        query=raw["query"],
        text=text,
        limit=limit,
        debug=raw.get("debug"),
        agent=raw.get("agent", a.get("agent")),
    )


def search(c, a):
    raw = request(c, a)
    batch = isinstance(raw, list)
    if not batch and not isinstance(raw, dict):
        raise ValueError(tr("errors-invalid-top-level"))
    if batch and not raw:
        raise ValueError(tr("errors-empty-batch"))
    entries = []
    for pos, item in enumerate(raw if batch else [raw], 1):
        if isinstance(item, str):
            item = dict(query=item)
        if not isinstance(item, dict):
            raise ValueError(tr("errors-invalid-batch-entry", position=pos))
        try:
            entries.append(validate(item, c, a))
        except ValueError as e:
            raise ValueError(
                (f"Batch entry {pos}: " if batch else "") + str(e)
            ) from None
    snapshots = []
    for target in c.targets:
        try:
            meta, group = read(target.index, "index_path" in a)
            if meta["embedding_parameters"] != IDENTITY:
                raise ValueError(tr("errors-identity-mismatch", path=target.index))
        except ValueError as e:
            raise ValueError(f"{target.name} ({target.index}): {e}") from None
        snapshots.append([r | {"index_name": target.name} for r in group])
    rows = [r for group in snapshots for r in group]
    for pos, entry in enumerate(entries, 1):
        try:
            check_agent(c, rows, entry["agent"])
        except ValueError as e:
            raise ValueError(
                (f"Batch entry {pos}: " if batch else "") + str(e)
            ) from None
    debug = any(e["debug"] for e in entries)
    if not rows and not debug:
        return dict(results=[])
    try:
        model = Encoder(c.models)
    except ImportError:
        raise
    except Exception:
        raise ValueError(
            tr("errors-missing-model", model=MODEL, path=c.models)
        ) from None
    order = {target.name: i for i, target in enumerate(c.targets)}
    merged = {}
    diagnostics = []
    for pos, entry in enumerate(entries, 1):
        try:
            q = vector(model.embed([entry["text"]], query=True)[0])
        except Exception:
            raise ValueError(
                (f"Batch entry {pos}: " if batch else "")
                + tr("search-query-embedding-nonfinite")
            ) from None
        if entry["debug"]:
            info = dict(query=entry["query"], query_embedding_vector=q)
            if batch:
                info["request_index"] = pos
            diagnostics.append(info)
        candidates = [
            r
            for group in snapshots
            for r in visible(group, entry["agent"], a.get("all"))
        ]
        ranked = [
            (
                not literal(r["name"], entry["query"]),
                -score(q, vector(r["embedding"])),
                r["name"],
                r["file"],
                r,
            )
            for r in candidates
        ]
        winners = {}
        for item in ranked:
            if item[3] not in winners or item[1] < winners[item[3]][1]:
                winners[item[3]] = item
        for semantic, negative, name, path, row in sorted(winners.values())[
            : entry["limit"]
        ]:
            # Keep the score, description and debug vector from the same snapshot.
            old = merged.get(path)
            if old:
                semantic = old[0] and semantic
                if (old[1], order[old[4]["index_name"]]) <= (
                    negative,
                    order[row["index_name"]],
                ):
                    negative, name, _, row = old[1:]
            merged[path] = (semantic, negative, name, path, row)
    results = []
    for _, negative, name, path, row in sorted(merged.values()):
        result = dict(
            skill_name=name,
            skill_description_and_activation=row["description"],
            skill_file_location=path,
            skill_relevance_score=-negative,
        )
        if len(snapshots) > 1:
            result["index_name"] = row["index_name"]
        if row["agent"]:
            result["agent"] = row["agent"]
        if debug:
            result["skill_embedding_vector"] = vector(row["embedding"])
        results.append(result)
    output = dict(results=results)
    if debug:
        output["index-description"] = (
            meta.get("description") if len(snapshots) == 1 else None
        )
        output.update(dict(queries=diagnostics) if batch else diagnostics[0])
    return output
