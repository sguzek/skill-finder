"""One validated SQLite snapshot per invocation, atomic writer publication."""

from contextlib import closing, contextmanager
from datetime import datetime, timezone
import json, math, os, re, sqlite3, struct, tempfile
from pathlib import Path
import portalocker, sqlite_vec
from encoder import IDENTITY
from messages import tr

REQUIRED = {
    "embedding_parameters",
    "built_at",
    "skill_count",
    "extension_name",
    "extension_version",
    "retrieval_profile",
}
SCHEMA = """
PRAGMA user_version=1;
CREATE TABLE metadata_keys(key TEXT PRIMARY KEY,mandatory INTEGER NOT NULL CHECK(mandatory IN (0,1)),description TEXT NOT NULL);
CREATE TABLE metadata(key TEXT PRIMARY KEY REFERENCES metadata_keys(key),value TEXT NOT NULL);
CREATE TABLE skills(skill_id INTEGER PRIMARY KEY,name TEXT NOT NULL,description TEXT NOT NULL,file TEXT NOT NULL UNIQUE,embedding_text TEXT NOT NULL,nested INTEGER NOT NULL CHECK(nested IN (0,1)),duplicate INTEGER NOT NULL CHECK(duplicate IN (0,1)),agent TEXT);
CREATE VIRTUAL TABLE skill_vectors USING vec0(skill_id INTEGER PRIMARY KEY,embedding float[768] distance_metric=cosine);
"""


def now():
    return (
        datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")
    )


@contextmanager
def locked(folder, kind):
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / ".lock"
    with path.open("a+b") as f:
        try:
            portalocker.lock(f, portalocker.LOCK_EX | portalocker.LOCK_NB)
        except portalocker.exceptions.LockException:
            raise ValueError(tr("errors-" + kind + "-lock-busy", path=path)) from None
        yield


def load(db, path):
    try:
        db.enable_load_extension(True)
        try:
            sqlite_vec.load(db)
        finally:
            db.enable_load_extension(False)
        if db.execute("select vec_version()").fetchone()[0] != "v0.1.9":
            raise RuntimeError()
    except (AttributeError, sqlite3.Error, RuntimeError):
        raise ValueError(
            tr("errors-capability", path=path, capability="sqlite-vec 0.1.9")
        ) from None


def profile(identity):
    return dict(
        version=1,
        representation="dense_f32",
        dimensions=identity["dimensions"],
        metric="cosine",
        aggregation="single_vector",
        preprocessing_version=identity["preprocessing_version"],
    )


def require(valid):
    if not valid:
        raise ValueError()


def metadata(db, path):
    keys = dict(db.execute("select key,mandatory from metadata_keys"))
    values = {k: json.loads(v) for k, v in db.execute("select key,value from metadata")}
    require(REQUIRED <= values.keys() <= keys.keys())
    require({k for k, v in keys.items() if v} == REQUIRED)
    require(values["extension_name"] == "sqlite-vec")
    if values["extension_version"] != "0.1.9":
        raise ValueError(
            tr(
                "errors-vector-version",
                path=path,
                required=values["extension_version"],
                available="0.1.9",
            )
        )
    identity = values["embedding_parameters"]
    require(
        identity.keys() == IDENTITY.keys()
        and isinstance(identity["model"], str)
        and identity["model"].strip()
    )
    require(
        all(
            type(identity[k]) == int and identity[k] > 0
            for k in ["dimensions", "preprocessing_version"]
        )
    )
    require(values["retrieval_profile"] == profile(identity))
    require(isinstance(values.get("description", ""), str))
    require(datetime.fromisoformat(values["built_at"]).utcoffset().total_seconds() == 0)
    sql = db.execute(
        "select sql from sqlite_master where name='skill_vectors'"
    ).fetchone()[0]
    compact = "".join(sql.lower().split())
    require(
        f"float[{identity['dimensions']}]distance_metric=cosine" in compact
        and "usingvec0(" in compact
    )
    return values


def valid_rows(rows, meta):
    dim = meta["embedding_parameters"]["dimensions"]
    ids = {r["skill_id"] for r in rows}
    require(len(ids) == len(rows) == len({r["file"] for r in rows}))
    for row in rows:
        require(row["skill_id"] > 0 and row["file"].endswith("/SKILL.md"))
        require(
            Path(row["file"]).is_absolute()
            and row["name"].strip()
            and row["description"].strip()
        )
        require(
            row["agent"] is None or re.fullmatch("[a-z0-9][a-z0-9-]*", row["agent"])
        )
        require(row["duplicate"] in (0, 1) and row["nested"] in (0, 1))
        require(isinstance(row["embedding_text"], str))
        require(
            len(row["embedding"]) == 4 * dim
            and all(map(math.isfinite, struct.unpack(f"<{dim}f", row["embedding"])))
        )
    if "skill_roots" in meta:
        roots = meta["skill_roots"]
        require(
            isinstance(roots, list)
            and roots
            and len({r["path"] for r in roots}) == len(roots)
        )
        owned = []
        for root in roots:
            require(Path(root["path"]).is_absolute() and "\\" not in root["path"])
            require(
                isinstance(root["skill_ids"], list)
                and all(type(i) == int for i in root["skill_ids"])
            )
            owned.extend(root["skill_ids"])
        require(sorted(ids) == sorted(owned))


def read(path, explicit=False):
    if not path.is_file():
        raise ValueError(
            tr("errors-selected-missing" if explicit else "errors-no-index", path=path)
        )
    if any(
        Path(str(path) + suffix).exists() for suffix in ("-wal", "-shm", "-journal")
    ):
        raise ValueError(tr("errors-recovery", path=path))
    try:
        with closing(
            sqlite3.connect(path.as_uri() + "?mode=ro&immutable=1", uri=True)
        ) as db:
            load(db, path)
            db.row_factory = sqlite3.Row
            db.execute("begin")
            version = db.execute("pragma user_version").fetchone()[0]
            if version != 1:
                raise ValueError(
                    tr(
                        "errors-selected-database-schema",
                        path=path,
                        version=version,
                        expected=1,
                    )
                )
            require(db.execute("pragma integrity_check").fetchone()[0] == "ok")
            meta = metadata(db, path)
            rows = [
                dict(r)
                for r in db.execute(
                    "select s.*,v.embedding from skills s join skill_vectors v using(skill_id) order by s.skill_id"
                )
            ]
            require(
                type(meta["skill_count"]) == int and len(rows) == meta["skill_count"]
            )
            for table in ("skills", "skill_vectors"):
                require(
                    db.execute("select count(*) from " + table).fetchone()[0]
                    == len(rows)
                )
            valid_rows(rows, meta)
            return meta, rows
    except (
        sqlite3.Error,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        IndexError,
        OverflowError,
    ) as e:
        if type(e) == ValueError and str(e).startswith(("The ", "Cannot ")):
            raise
        raise ValueError(tr("errors-index-file", path=path)) from None


def publish(path, rows, roots, description):
    if any(
        Path(str(path) + suffix).exists() for suffix in ("-wal", "-shm", "-journal")
    ):
        raise ValueError(tr("errors-recovery", path=path))
    values = dict(
        embedding_parameters=IDENTITY,
        built_at=now(),
        skill_count=len(rows),
        extension_name="sqlite-vec",
        extension_version="0.1.9",
        retrieval_profile=profile(IDENTITY),
    )
    if roots is not None:
        values["skill_roots"] = roots
    if description is not None:
        values["description"] = description
    with tempfile.TemporaryDirectory(
        dir=str(path) + ".state" if Path(str(path) + ".state").is_dir() else path.parent
    ) as tmp:
        work = Path(tmp) / "work.sqlite"
        with closing(sqlite3.connect(work)) as db:
            load(db, path)
            db.executescript(SCHEMA)
            with db:
                for k, v in values.items():
                    db.execute(
                        "insert into metadata_keys values(?,?,?)",
                        (k, int(k in REQUIRED), k.replace("_", " ")),
                    )
                    db.execute(
                        "insert into metadata values(?,?)",
                        (k, json.dumps(v, ensure_ascii=False)),
                    )
                for r in rows:
                    db.execute(
                        "insert into skills values(:skill_id,:name,:description,:file,:embedding_text,:nested,:duplicate,:agent)",
                        r,
                    )
                    db.execute(
                        "insert into skill_vectors values(?,?)",
                        (r["skill_id"], r["embedding"]),
                    )
        read(work)
        with work.open("r+b") as f:
            os.fsync(f.fileno())
        work.replace(path)
