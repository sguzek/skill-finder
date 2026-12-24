"""Exercise installed commands in disposable packages, including mixed-runtime refreshes."""
import argparse
from contextlib import closing
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import sqlite3
import struct
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[1]
COMMANDS = dict(zip("build rebuild search list stats migrate".split(), "b r se l st m".split()))
OPTIONS = {
    "index-name": "111111", "source": "000001", "config": "111111", "index-path": "111111", "skills-root": "100001",
    "skill-root": "000001", "help": "111111", "summary": "110000",
    "description": "110000", "discovery-depth": "100000", "exclude-path": "100000",
    "top-n": "001000", "debug": "001000", "root-only": "001100", "all": "001100",
    "verbose": "110100", "regex": "000101", "exclude": "000001", "agent": "001111",
    "skill-source": "000001", "dry-run": "000001", "dry-run-json-report": "000001",
    "persist-plan": "000001", "no-confirm": "000001", "force-rebuild": "000001",
}
VALUES = set("source index-name config index-path skills-root skill-root description discovery-depth exclude-path top-n regex agent skill-source".split())
MODEL = "jinaai_jina-embeddings-v5-text-nano-retrieval"


def skill(root, name, description="Review Rust code."):
    folder = root / name
    folder.mkdir(parents=True, exist_ok=True)
    file = folder / "SKILL.md"
    file.write_text(f"---\nname: {folder.name}\ndescription: {description}\n---\n", encoding="utf8")
    return file


def fingerprint(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def stage(argv, target):
    entry = Path(argv[-1]).resolve()
    package = entry.parents[1]
    target.mkdir()
    for name in ("SKILL.md", "README.md", "LICENSE", "locales"):
        source = package / name
        if source.is_dir():
            shutil.copytree(source, target / name)
        elif source.exists():
            shutil.copy(source, target)
    if entry.suffix == ".py":
        shutil.copytree(entry.parent, target / "scripts", ignore=shutil.ignore_patterns("__pycache__"))
    else:
        (target / "bin").mkdir()
        shutil.copy(entry, target / "bin")
    prefix = argv[:-1]
    if prefix and Path(prefix[0]).is_file():
        prefix[0] = str(Path(prefix[0]).absolute())
    return [*prefix, str(target / entry.parent.name / entry.name)]


class Installed(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=REPO / "temp")
        self.addCleanup(tmp.cleanup)
        self.cwd = base = Path(tmp.name)
        self.pkg = base / "package"
        self.cli = stage(options.launch, self.pkg)
        self.config = self.pkg / "skill-finder.toml"
        self.index = base / "team.sqlite"
        self.one, self.two = base / "one", base / "one/second"
        self.two.mkdir(parents=True)
        self.env = {k: v for k, v in os.environ.items() if k not in
                    ("SKILL_ROOT", "CODEX_HOME", "CLAUDE_CONFIG_DIR", "XDG_CONFIG_HOME")}
        self.env.update(HOME=str(base), USERPROFILE=str(base), LIBRARY=str(self.one),
                        LANG="en_US.UTF-8", HF_HUB_OFFLINE="1", PYTHONUTF8="1")
        self.settings = ('[skills]\nroot=["%LIBRARY%", "%LIBRARY%/second"]\n'
                         'discovery_depth=0\nexclude_paths=[]\ninclude_dirs= # default\n'
                         '[index]\npath="../team.sqlite"\n'
                         f'[model]\nlocation="{options.models.as_posix()}"\n'
                         '[output]\nlanguage="en"\nmax_results_default= # reset\n')
        self.write()

    def write(self, extra=""):
        self.config.write_text(self.settings + extra, encoding="utf8")

    def invoke(self, *args, code=0, stdin="", cli=None):
        result = subprocess.run([*(cli or self.cli), *map(str, args)], input=stdin, cwd=self.cwd,
                                env=self.env, capture_output=True, encoding="utf8", timeout=90)
        self.assertEqual(result.returncode, code, (args, result.stdout[:900], result.stderr[:900]))
        native = Path((cli or self.cli)[-1]).parents[1] / "bin"
        if native.exists():
            allowed = {"skill-finder", "skill-finder.exe", "skill-finder.toml", "skill-finder.local.toml"}
            self.assertFalse({file.name for file in native.iterdir()} - allowed)
        return result

    def request(self, payload, *args, cli=None):
        result = self.invoke(*args, stdin=json.dumps(payload), cli=cli)
        self.assertEqual(result.stderr, "")
        self.assertEqual(len(result.stdout.splitlines()), 1)
        response = json.loads(result.stdout)
        for record in response.get("results", []):
            self.assertEqual(next(iter(record)), "skill_name")
        return response

    def peer(self):
        """Read the same databases from a second independent installation."""
        if not options.peer:
            return self.cli
        destination = self.cwd / "peer"
        launcher = stage(options.peer, destination)
        for config in self.pkg.glob("skill-finder*.toml"):
            shutil.copy(config, destination)
        return launcher

    def test_matrix(self):
        """Reject every unsupported option before configuration or filesystem changes."""
        self.config.write_text("[invalid")
        global_help = self.invoke("--help").stdout
        for syntax in ("--index-name NAME[,NAME...]", "--source NAME", "--config PATH",
                       "--persist-plan [PATH]", "--regex PATTERN", "--top-n N"):
            self.assertIn(syntax, global_help)
        for usage in (global_help, self.invoke("migrate", "--help").stdout):
            self.assertEqual(usage.count("skill-finder migrate --source "), 1)
            self.assertIn("wildcard", usage.lower())
        for i, (cmd, prefix) in enumerate(COMMANDS.items()):
            help_text = self.invoke(cmd, "--help").stdout
            self.assertEqual(help_text, self.invoke(prefix, "-h").stdout)
            for line in help_text.splitlines():
                self.assertLessEqual(len(line), 70, line)
            for name, mask in OPTIONS.items():
                with self.subTest(command=cmd, option=name):
                    flag = "--" + name
                    if mask[i] == "1":
                        self.assertIn(flag, help_text)
                        self.assertIn(flag, global_help)
                        if name in VALUES:
                            self.invoke(cmd, flag, code=2)
                        continue
                    bad = flag + ("=1" if name in VALUES else "")
                    error = self.invoke(cmd, bad, code=2)
                    self.assertTrue((error.stdout + error.stderr).strip())
        for line in ("s", "--verbose", "list --all --root-only", "search --top-n=2 --top-n 4",
                     "migrate --dry", "migrate --exclude", "migrate --agent codex",
                     "list --regex [", "list * --regex foo", "stats extra"):
            self.invoke(*line.split(), code=2)
        self.assertFalse(self.index.exists())
        self.assertFalse((self.pkg / "models").exists())

    def test_selection(self):
        """A selected main shadows the entire native pair, including a bad overlay."""
        native = self.pkg / "bin"
        native.mkdir(exist_ok=True)
        private = native / self.config.name
        private.write_text('[index]\npath="private.sqlite"\n')
        sibling = native / "skill-finder.local.toml"
        sibling.write_text("[broken")
        self.assertIn("team.sqlite", self.request({"query": "hello"})["error"])
        self.config.unlink()
        if self.cli[-1].endswith(".py"):
            self.assertIn("skill-finder.index.sqlite", self.request({"query": "hello"})["error"])
            self.invoke("stats", "--config", private, code=1)
        else:
            self.invoke("stats", code=1)
            sibling.write_text('[index]\npath="overlay.sqlite"\n')
            error = self.request({"query": "hello"})["error"].replace("\\", "/")
            self.assertIn("bin/overlay.sqlite", error)
        self.assertFalse(self.config.exists())
        self.config.write_text("[invalid")
        self.invoke("stats", code=1)
        self.write()
        self.invoke("stats", "--config=missing", code=1)
        for value in ("[]", '""', '[""]', '"%MISSING_TEST_SKILL_VAR%"'):
            self.config.write_text("[skills]\nroot=" + value)
            self.invoke("build", code=1)
        self.assertFalse(self.index.exists())

    def test_generation(self):
        """A first build seeds the shared file without depending on a bin directory."""
        self.config.unlink()
        self.env["SKILL_ROOT"] = "one;one/second;one"
        skill(self.one, "outer")
        skill(self.two, "alpha")
        explicit = self.pkg / "skill-finder.local.toml"
        explicit.write_text(f'[model]\nlocation="{options.models.as_posix()}"\n')
        self.invoke("build")
        text = self.config.read_text(encoding="utf8")
        for section in ("skills", "model", "index", "log", "output", "agents.home", "agents.redirect"):
            self.assertIn(f"[{section}]", text)
        for root in (self.one, self.two):
            self.assertTrue((root / "skill-finder.index.sqlite").exists())
        if self.cli[-1].endswith(".py"):
            self.assertFalse((self.pkg / "bin").exists())

    def check_list(self, result, expected):
        """A single group still identifies its database before its exact rows."""
        header, rows = result.stdout.splitlines()[:3], result.stdout.splitlines()[3:]
        self.assertEqual(header[0], "index: one")
        self.assertTrue(header[1].startswith("description: "))
        self.assertEqual(header[2], "path: " + self.index.as_posix())
        self.assertEqual(rows, expected)

    def named(self):
        """Use disjoint roots and replace one definition without inheriting its path."""
        self.other = self.cwd / "archive"
        self.other.mkdir()
        self.settings = (f'[model]\nlocation="{options.models.as_posix()}"\n'
                         f'[[index]]\nroots=["{self.one.as_posix()}"]\npath="../team.sqlite"\n'
                         'description="Active skills"\n[[index]]\nname="saved"\n'
                         f'roots=["{self.two.as_posix()}"]\npath="../unused.sqlite"\n')
        self.write()
        (self.pkg / "skill-finder.local.toml").write_text(
            f'[[index]]\nname="saved"\nroots=["{self.other.as_posix()}"]\n')
        skill(self.one, "notes", "Write meeting minutes.")
        skill(self.other, "alpha")
        return self.other / "skill-finder.index.sqlite"

    def test_named(self):
        """Validate all selectors first, then rank globally in configuration order."""
        other = self.named()
        for bad in ("one,missing", "one,one", "", "One", "one,", ",one"):
            self.invoke("build", "--index-name=" + bad, code=2)
        self.invoke("build", "--index-name=one", "--index-path=team.sqlite", code=2)
        self.invoke("build", "--index=one", code=2)
        self.invoke("build", "--index-path=unregistered.sqlite", code=2)
        self.invoke("build", "--skills-root=one", code=2)
        self.assertFalse(self.index.exists() or other.exists())
        self.invoke("build", "--index-n", "one")
        self.assertFalse(other.exists())
        self.assertIn("error", self.request({"query": "notes"}))
        self.invoke("build")
        self.assertFalse((self.cwd / "unused.sqlite").exists())
        before = fingerprint(other)
        self.invoke("rebuild", "--index-name=one")
        self.assertEqual(before, fingerprint(other))
        for command in ("list", "stats"):
            text = self.invoke(command, "--index-name=saved,one").stdout
            self.assertLess(text.index(self.index.as_posix()), text.index(other.as_posix()))
            self.assertIn("Active skills", text)
            self.assertIn("(not set)", text)
            self.assertNotIn(other.as_posix(), self.invoke(command, "--index-name=one").stdout)
        query = {"query": "Review Rust code.", "top_n": 1}
        for payload in (query, [query]):
            hits = self.request(payload, "search", "--index-name=saved,one")["results"]
            self.assertEqual([(r["skill_name"], r["index_name"]) for r in hits], [("alpha", "saved")])
        only = self.request(query, "search", "--index-name=one")["results"]
        self.assertEqual(only[0]["skill_name"], "notes")
        self.assertNotIn("index_name", only[0])

    def test_overlapping_snapshots(self):
        """Duplicate files rank once, with the strongest snapshot independent of query order."""
        other = self.named()
        self.write(f'[[index]]\nname="mirror"\nroots=["{self.one.as_posix()}"]\n'
                   'path="../mirror.sqlite"\n')
        self.invoke("build")
        args = ("search", "--index-name=mirror,one")
        task = "Write meeting minutes."
        hit, = self.request({"query": task}, *args)["results"]
        self.assertEqual(hit["index_name"], "one")
        skill(self.one, "notes", "Review Rust code.")
        self.invoke("build", "--index-name=mirror")
        queries = [task, "Review Rust code."]
        hits = [self.request({"query": q}, *args)["results"][0] for q in queries]
        self.assertEqual([h["index_name"] for h in hits], ["one", "mirror"])
        expected = max(hits, key=lambda h: h["skill_relevance_score"])
        for batch in (queries, queries[::-1]):
            self.assertEqual(self.request(batch, *args)["results"], [expected])
        before = fingerprint(other)
        offline = self.other.rename(self.cwd / "unavailable")
        skill(self.one, "added")
        self.invoke("build", code=1)
        self.assertEqual(before, fingerprint(offline / other.name))
        self.assertIn("added", self.invoke("list", "--index-name=one").stdout)


    def test_transfer_consent(self):
        """A different destination encoder requires its own pre-move approval."""
        other = self.named()
        self.invoke("build")
        with closing(sqlite3.connect(other)) as db, db:
            db.execute("update metadata set value=json_set(value,'$.model','previous') "
                       "where key='embedding_parameters'")
        before = (fingerprint(self.index), fingerprint(other))
        args = ["migrate", "--source=one", "--index-name=saved", "n*", "--no-confirm"]
        plan = json.loads(self.invoke(*args, "--dry-run-json-report").stdout)
        self.assertTrue(plan["index"]["rebuild_first"])
        self.assertIn("--force-rebuild", plan["real_command"])
        self.invoke(*args, code=2)
        self.assertTrue((self.one / "notes/SKILL.md").exists())
        self.assertEqual(before, (fingerprint(self.index), fingerprint(other)))
        self.invoke(*args, "--force-rebuild")
        self.assertTrue((self.other / "notes/SKILL.md").exists())

    def test_transfer(self):
        """Preview, move a scoped version, retry safely and empty the source."""
        other = self.named()
        record = skill(self.one, ".codex/notes", "Private minutes.")
        self.invoke("build")
        before = fingerprint(self.index), fingerprint(other)
        peer = self.peer()
        args = ["migrate", "--source=one", "--index-name", "saved", "--agent=codex", "no*"]
        for wrong in ("one", "missing", "saved,one"):
            self.invoke("migrate", "--source=one", "--index-name", wrong, "*", "--no-confirm", code=2)
        self.invoke(*args, "--skill-source=one", "--no-confirm", code=2)
        self.invoke(*args, "--dry-run")
        report = self.invoke(*args, "--dry-run-json-report")
        self.assertEqual(report.stderr, "")
        self.assertEqual(len(report.stdout.splitlines()), 1)
        plan = json.loads(report.stdout)
        self.assertEqual(plan["report_version"], 3)
        self.assertEqual(plan["source_agents"], ["codex"])
        self.assertEqual(plan["agents"], [])
        self.assertEqual((plan["source_index_name"], plan["index_name"]), ("one", "saved"))
        self.assertEqual([r["agent"] for r in plan["source_index"]["remove"]], ["codex"])
        self.assertEqual(before, (fingerprint(self.index), fingerprint(other)))
        self.assertTrue(record.exists())
        with Path(str(other) + ".state/.lock").open("r+b") as lock:
            lock_writer(lock)
            self.invoke(*args, "--no-confirm", code=1, cli=peer)
        self.assertTrue(record.exists())
        self.assertEqual(before, (fingerprint(self.index), fingerprint(other)))
        self.invoke(*args, "--no-confirm", cli=peer)
        self.assertTrue((self.other / ".codex/notes/SKILL.md").exists())
        self.assertFalse(record.exists())
        after = fingerprint(self.index), fingerprint(other)
        self.invoke(*args, "--no-confirm")
        self.assertEqual(after, (fingerprint(self.index), fingerprint(other)))
        prior = self.cwd / "prior.sqlite"
        shutil.copyfile(self.index, prior)
        self.invoke("migrate", "--source", "one", "--index-name=saved", "--regex=^other$",
                    "--exclude", "--no-confirm")
        self.assertFalse((self.one / "skill-finder").exists())
        self.assertTrue((self.other / "notes/SKILL.md").exists())
        self.assertEqual(self.request({"query": "notes"}, "search", "--index-name=one")["results"], [])

        # Recreate interruption after the last move but before empty publication.
        pending = Path(str(self.index) + ".state") / f"pending-empty-{fingerprint(prior)}.sqlite"
        self.index.rename(pending)
        prior.rename(self.index)
        published = fingerprint(other)
        old = fingerprint(self.index)
        folder = self.one / "notes"
        folder.mkdir()
        retry = ["migrate", "--source=one", "--index-name=saved", "notes", "--no-confirm"]
        self.invoke(*retry, code=1, cli=peer)
        self.assertEqual(old, fingerprint(self.index))
        self.assertTrue(pending.exists())
        folder.rmdir()
        self.invoke(*retry, cli=peer)
        self.assertFalse(pending.exists())
        self.assertEqual(published, fingerprint(other))
        self.assertEqual(self.request({"query": "notes"}, "search", "--index-name=one")["results"], [])

    def populate(self):
        skill(self.one, "alpha", '"Review   Rust code."')
        skill(self.two, "beta")
        skill(self.one, "tools/notes", "Write meeting minutes.")
        skill(self.one, ".codex/private", "Maintain private notes.")
        skill(self.one, "Skill-Finder")

    def snapshot(self):
        with closing(sqlite3.connect(self.index.as_uri()+"?mode=ro", uri=True)) as db:
            self.assertEqual(db.execute("pragma user_version").fetchone(), (1,))
            meta = dict(db.execute("select key,value from metadata"))
            self.assertEqual(meta["extension_version"].strip('"'), "0.1.9")
            roots = json.loads(meta["skill_roots"])
            self.assertEqual([r["path"] for r in roots], [self.one.as_posix(), self.two.as_posix()])
            rows = db.execute("select name,skill_id,embedding_text from skills order by name").fetchall()
            self.assertEqual([n for n, _, _ in rows], ["alpha", "beta", "notes", "private"])
            self.assertEqual(rows[0][2], "review rust code.")
            self.assertEqual(roots[1]["skill_ids"], [rows[1][1]])
            self.assertCountEqual([v for r in roots for v in r["skill_ids"]], [r[1] for r in rows])
            return rows

    def test_interchange(self):
        """Read and refresh an existing snapshot without losing IDs, vectors or scopes."""
        self.populate()
        out = self.invoke("b", "--sum", "--verbose", "--description=Shared",
                          "--skills-root=one;one/second", "--skills-root", "one",
                          "--discovery-depth=0", "--exclude=archive", "--exclude-path", "tmp")
        self.assertEqual((out.stdout+out.stderr).count("was skipped during build:"), 1)
        self.assertIn("Summary:", out.stdout)
        for root in (self.one, self.two):
            self.assertIn("Processing skills repository: " + root.as_posix(), out.stdout)
        self.assertRegex(out.stdout, r"tools/notes\t\d+\.\d{6} s")
        rows = self.snapshot()
        peer = self.peer()
        before = fingerprint(self.index)
        listing = self.invoke("l", "--ver", "--all", "--agent=codex", cli=peer).stdout
        self.assertIn("skill\tdescription\ttype\tfile\tagent\n", listing)
        self.assertIn("alpha\tReview Rust code.\troot\t", listing)
        self.assertIn("private\t", listing)
        self.check_list(self.invoke("list", "--root-only", "[AB]*", cli=peer), ["alpha", "beta"])
        self.check_list(self.invoke("list", "--regex=^no", cli=peer), ["notes"])
        query = {"query": "Review Rust code.", "debug": True, "top_n": 2}
        first = self.request(query, "search")
        second = self.request(query, "se", "--top-n=1", "ignored", cli=peer)
        for response in (first, second):
            self.assertEqual([v["skill_name"] for v in response["results"]], ["alpha", "beta"])
            self.assertEqual(response["index-description"], "Shared")
            for vector in [response["query_embedding_vector"], response["results"][0]["skill_embedding_vector"]]:
                self.assertEqual(len(vector), 768)
                self.assertTrue(all(map(math.isfinite, vector)))
        # The protocol stores f32. Rust prints the shortest round-trip decimal,
        # Python prints the widened double. Compare the original bits exactly.
        stored = [struct.pack("<768f", *r["results"][0]["skill_embedding_vector"])
                  for r in (first, second)]
        self.assertEqual(*stored)
        # On the fixed CPU fixture, native and Python inference differed by
        # at most 1.87e-7 per coordinate and 3.61e-8 per cosine score.
        # Round up to two and one f32 epsilons at unit magnitude respectively.
        for x, y in zip(first["query_embedding_vector"], second["query_embedding_vector"]):
            self.assertAlmostEqual(x, y, delta=2**-22)
        for x, y in zip(first["results"], second["results"]):
            self.assertAlmostEqual(x["skill_relevance_score"], y["skill_relevance_score"], delta=2**-23)
        self.assertIn("error", self.request({"query": "!!!"}, cli=peer))
        batch = self.request([query, "take minutes"], "search", "--all", cli=peer)
        self.assertEqual(batch["queries"][0]["request_index"], 1)
        self.assertIn("notes", [v["skill_name"] for v in batch["results"]])
        stats = self.invoke("st", "--agent", "codex", "--index-path=team.sqlite", cli=peer).stdout
        self.assertEqual(stats.count("root: "), 2)
        self.assertIn("Shared", stats)
        self.assertEqual(before, fingerprint(self.index))
        for command in ("build", "rebuild"):
            refresh = self.invoke(command, "--verbose", "--summary", cli=peer)
            self.assertIn("tools/notes\t0.000000 s", refresh.stdout)
            self.assertEqual(rows, self.snapshot())
        self.one.rename(self.cwd / "offline")
        self.assertIn("root: "+self.two.as_posix(), self.invoke("stats").stdout)
        self.assertIn("alpha", self.invoke("list").stdout)
        before = fingerprint(self.index)
        self.invoke("rebuild", code=1, cli=peer)
        self.assertEqual(before, fingerprint(self.index))

    def test_logs_and_locks(self):
        """Rotate a custom log, then disable it and refuse an occupied writer lock."""
        self.populate()
        overlay = self.pkg / "skill-finder.local.toml"
        overlay.write_text('[log]\npath="logs"\n')
        explicit = self.cwd / "settings.toml"
        explicit.write_text('[log]\nname="team.txt"\n')
        log = self.pkg / "logs/team.txt"
        log.parent.mkdir()
        log.write_bytes(b"x" * (10485760 + 1))
        self.invoke("build", "--config=settings.toml")
        self.assertTrue(log.with_name("team-1.txt").exists())
        self.assertRegex(self.invoke("stats", "--config", explicit).stdout, r"warnings: [1-9]")
        before = fingerprint(log)
        overlay.write_text('[log]\nname=""\npath="%MISSING_TEST_SKILL_VAR%"\n')
        self.invoke("build")
        self.assertEqual(before, fingerprint(log))
        stats = self.invoke("stats").stdout
        self.assertIn("log: disabled", stats)
        self.assertIn("warnings: unavailable", stats)
        before = fingerprint(self.index)
        with Path(str(self.index)+".state/.lock").open("r+b") as lock:
            lock_writer(lock)
            failure = self.invoke("build", code=1)
            self.assertIn("already running", failure.stderr + failure.stdout)
        self.assertEqual(before, fingerprint(self.index))

    def test_precedence_and_language(self):
        """Resolve each selector independently and load the package translation."""
        self.populate()
        self.env["SKILL_ROOT"] = "one/second"
        self.invoke("build", "--index-path=chosen.sqlite", "--des=Team")
        chosen = self.cwd / "chosen.sqlite"
        self.assertTrue(chosen.exists())
        before = fingerprint(chosen)
        self.assertFalse(self.index.exists())
        custom = self.cwd / "explicit.toml"
        custom.write_text('[index]\npath="chosen.sqlite"\n[output]\nlanguage="zz"\n')
        result = self.invoke("stats", "--con=explicit.toml")
        self.assertIn("Team", result.stdout)
        self.assertEqual((result.stdout + result.stderr).count("is not available"), 1)
        self.assertIn("results", self.request({"query": "alpha"}, "search", "--config", custom))
        lang = self.pkg / "locales"
        lang.mkdir(exist_ok=True)
        (lang / "skill-finder.zz.ftl").write_text("settings-root = Library { $path }\n")
        report = self.invoke("stats", "--config", custom).stdout
        self.assertIn("Library " + self.two.as_posix(), report)
        self.assertEqual(before, fingerprint(chosen))

    def test_agent_plan(self):
        """Scoped duplicates stay separate. Invalid overlapping sources cannot be moved."""
        self.env["CODEX_HOME"] = str(self.cwd / "redirect")
        left = self.cwd / "redirect/skills"
        right = self.cwd / ".claude/skills"
        a = skill(left, "copy", "Review code.")
        b = skill(right, "copy", "Write code.")
        skill(left, "Skill-Finder")
        args = ["migrate", "--agent=codex,claude", "--regex=^copy$"]
        raw = self.invoke(*args, "--dry-run-json-report").stdout
        plan = json.loads(raw)
        actions = [row["disposition"] for row in plan["skills"]]
        self.assertEqual(actions.count("move_scope"), 2)
        self.assertIn("skip_bootstrap", actions)
        self.assertTrue(a.exists() and b.exists())
        for paths in ((left, left), (left, left / "copy"), (left, self.one),
                      (left, left / "Skill-Finder")):
            self.invoke("migrate", "--skill-source", paths[0], "--skill-source", paths[1],
                        "--regex=.*", "--no-confirm", code=2)
        self.assertTrue(a.exists() and b.exists())
        self.invoke(*args, "--no-confirm")
        for agent in ("codex", "claude"):
            self.assertTrue((self.one / ("." + agent) / "copy/SKILL.md").is_file())
            self.assertIn("copy", self.invoke("list", "--agent", agent).stdout)
        self.assertFalse(a.exists() or b.exists())

    def test_migration(self):
        """Preview and move duplicates, leave bootstraps and build all selected roots."""
        src = self.cwd / "source"
        a = skill(src, "alpha")
        b = skill(self.cwd / "other", "alpha")
        skill(src, "skill-finder")
        skill(self.two, "beta")
        args = ["migrate", "--skill-source", "source", "--skill-source=other", "--regex=^alpha$"]
        preview = self.invoke(*args, "--dry-run")
        self.assertIn("was skipped during migration:", preview.stdout)
        plan = json.loads(self.invoke(*args, "--dry-run-json-report", "--skill-root=one;extra",
                                     "--skills-root", "ignored").stdout)
        self.assertEqual([w["code"] for w in plan["warnings"]].count("extra_skill_roots"), 1)
        self.assertIn("skip_bootstrap", [s["disposition"] for s in plan["skills"]])
        self.assertTrue(a.exists() and b.exists())
        self.assertFalse(self.index.exists())
        self.invoke(*args, "--dry-run", "--exclude", "--per=plan.txt")
        self.assertTrue((self.cwd / "plan.txt").is_file())
        self.invoke(*args, "--no-confirm", "--force-rebuild")
        self.assertFalse(a.exists() or b.exists())
        self.assertTrue((self.one / "alpha/SKILL.md").exists())
        self.assertTrue((src / "skill-finder" / Path(self.cli[-1]).parent.name / Path(self.cli[-1]).name).exists())
        self.check_list(self.invoke("list"), ["alpha", "beta"])


def lock_writer(lock):
    """Hold a real writer lock until the owning file closes."""
    if os.name == "nt":
        import msvcrt
        msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
    else:
        import fcntl
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--models", type=Path, default=REPO / "temp/jina-smoke/models")
    parser.add_argument("--peer", nargs="+")
    parser.add_argument("--test", default="Installed")
    parser.add_argument("launch", nargs="+")
    options = parser.parse_args()
    options.models = options.models.resolve()
    if not (options.models / MODEL).is_dir():
        parser.error("Supply --models with a completed pinned cache.")
    (REPO / "temp").mkdir(exist_ok=True)
    unittest.main(argv=["acceptance", "-v", options.test])
