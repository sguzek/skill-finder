import sys, unittest, tempfile, os
from pathlib import Path
from unittest.mock import patch

sys.path.insert(
    0, str(Path(__file__).resolve().parents[2] / "skills/skill-finder/scripts")
)


class Encoder(unittest.TestCase):
    def test_normalization(self):
        """Only normalized prose affects the document vector."""
        from encoder import normalize, key

        self.assertEqual(
            normalize(
                "---\nk: v\n---\n# **Read** [this](url)\n|table|\nhttps://example\n```\nC++\n```"
            ),
            "read this c++",
        )
        self.assertEqual(key("C++"), key("C#"))

    @unittest.skipUnless(os.getenv("TEST_MODELS"), "provide TEST_MODELS cache")
    def test_model(self):
        """Use the pinned retrieval graph, with distinct prefixes."""
        from encoder import Encoder

        model = Encoder(Path(os.environ["TEST_MODELS"]))
        a = model.embed(["hello"])[0]
        self.assertEqual(len(a), 768 * 4)
        self.assertEqual(a, model.embed(["hello"])[0])
        self.assertNotEqual(a, model.embed(["hello"], query=True)[0])
        self.assertEqual(
            len(model.tokenizer.encode("Query: " + "hello " * 9000).ids), 8192
        )


class Settings(unittest.TestCase):
    """Test the installed layout independently of cwd."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.pkg = Path(tmp.name)
        self.bin = self.pkg / "bin"
        self.bin.mkdir()
        self.main = self.pkg / "skill-finder.toml"
        self.native = self.bin / self.main.name
        self.overlay = self.bin / "skill-finder.local.toml"
        self.native.write_text(
            '[index]\npath="db"\n[model]\nlocation="models" # comment\n'
        )
        self.overlay.write_text('[log]\npath="logs"\n')
        env = patch.dict(os.environ, {}, clear=False)
        env.start()
        self.addCleanup(env.stop)
        os.environ.pop("SKILL_ROOT", None)
        from settings import resolve

        self.config = lambda **kw: resolve(dict(command="build", **kw), self.pkg)

    def test_decline(self):
        """Refusal or a missing terminal suppresses seeding and reads no native text."""
        self.native.write_text("[")
        for answer in ["n", "", EOFError()]:
            with (
                patch("sys.stdin.isatty", return_value=True),
                patch("sys.stderr.isatty", return_value=True),
                patch("builtins.input", side_effect=[answer]),
            ):
                cfg = self.config()
                cfg.seed()
                self.assertFalse(self.main.exists())
                self.assertEqual(cfg.index.parent, self.pkg)
        with self.assertRaises(ValueError):
            self.config(config=str(self.native))

    def test_approval(self):
        """Both files move, preserving comments and relative targets."""
        with (
            patch("sys.stdin.isatty", return_value=True),
            patch("sys.stderr.isatty", return_value=True),
            patch("builtins.input", return_value="YES"),
        ):
            cfg = self.config()
        self.assertEqual(cfg.models, self.bin / "models")
        self.assertIn("# comment", self.main.read_text())
        self.assertFalse(self.native.exists())
        self.assertFalse(self.overlay.exists())
        self.assertEqual(self.config().log.parent, self.bin / "logs")
        self.assertEqual(cfg.index, self.bin / "db")

    def test_failure(self):
        """A failed main commit rolls back the overlay and retains originals."""
        with (
            patch("sys.stdin.isatty", return_value=True),
            patch("sys.stderr.isatty", return_value=True),
            patch("builtins.input", return_value="yes"),
            patch("os.link", side_effect=OSError("full")),
        ):
            with self.assertRaises(OSError):
                self.config()
        self.assertTrue(self.native.exists() and self.overlay.exists())
        self.assertFalse(self.main.exists() or (self.pkg / self.overlay.name).exists())

    def test_conflict(self):
        """Read-only installs, overlay collisions and noninteractive runs cannot prompt."""
        with (
            patch("builtins.input", side_effect=AssertionError),
            patch("sys.stdin.isatty", return_value=False),
        ):
            self.config()
        with (
            patch("sys.stdin.isatty", return_value=True),
            patch("sys.stderr.isatty", return_value=True),
            patch("builtins.input", side_effect=AssertionError),
        ):
            with patch("os.access", return_value=False):
                self.config()
            (self.pkg / self.overlay.name).touch()
            self.config()
        self.assertTrue(self.native.exists())

    def test_sources(self):
        """Environment roots outrank shared files while blank overrides reset individual keys."""
        self.main.write_text('[index]\npath="db"\n[model]\nlocation="custom"\n')
        self.assertEqual(self.config().index, self.pkg / "db")
        os.environ["SKILL_ROOT"] = "alpha;beta"
        explicit = self.pkg / "other.toml"
        explicit.write_text(
            '[model]\nlocation= # reset\n[log]\nname=""\npath="%NO_SUCH_VARIABLE%"\n'
        )
        cfg = self.config(config=str(explicit))
        self.assertEqual(cfg.index, Path.cwd() / "alpha/skill-finder.index.sqlite")
        self.assertIsNone(cfg.log)
        self.assertEqual(cfg.models, self.pkg / "models")
        explicit.write_text("[skills]\nroot=[]")
        with self.assertRaises(ValueError):
            self.config(config=str(explicit))


class Commands(unittest.TestCase):
    def test_options(self):
        """The grammar accepts unique prefixes and rejects incompatible options."""
        from commands import parse

        self.assertEqual(
            parse(["b", "--skills-root=x", "--skills-root", "y"])["skills_root"],
            ["x", "y"],
        )
        for args in [
            "s",
            "list --all --root-only",
            "build --summary --sum",
            "stats --verbose",
            "m --dry",
            "--index-path x",
        ]:
            with self.assertRaises(ValueError):
                parse(args.split())


class Publication(unittest.TestCase):
    def test_atomic(self):
        """A malformed ownership map or invalid vector cannot replace a good snapshot."""
        from storage import publish, read

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            index = root / "index.sqlite"
            rows = [
                dict(
                    skill_id=1,
                    name="a",
                    description="Hello",
                    file=(root / "a/SKILL.md").as_posix(),
                    embedding_text="hello",
                    nested=0,
                    duplicate=0,
                    agent=None,
                    embedding=bytes(768 * 4),
                )
            ]
            roots = [dict(path=root.as_posix(), skill_ids=[1])]
            publish(index, rows, roots, "demo")
            self.assertEqual(read(index)[1], rows)
            before = index.read_bytes()
            with self.assertRaises(ValueError):
                publish(index, rows, [dict(path=root.as_posix(), skill_ids=[])], "bad")
            self.assertEqual(before, index.read_bytes())
            rows[0]["embedding"] = bytes.fromhex("0000c07f") * 768
            with self.assertRaises(ValueError):
                publish(index, rows, roots, "bad")
            self.assertEqual(before, index.read_bytes())

    def test_model_lock(self):
        """An interrupted acquisition can be retried after its writer lock is released."""
        from storage import locked
        from encoder import acquire, CACHE

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            partial = root / (CACHE + ".partial")
            partial.mkdir()
            (root / CACHE).mkdir()
            with locked(root, "model"):
                with self.assertRaises(ValueError):
                    acquire(root)
                self.assertTrue(partial.exists())
            acquire(root)
            self.assertFalse(partial.exists())


class Search(unittest.TestCase):
    def test_literal(self):
        """Unicode boundaries block longer names and allow punctuation."""
        from finder import literal

        self.assertTrue(literal("Review", "@review!"))
        self.assertFalse(literal("Review", "review-all"))

    def test_help(self):
        """Explain multiple roots, destinations, timings and Python-only configuration."""
        from commands import help_text
        from contextlib import redirect_stdout
        from io import StringIO

        for command, terms in [
            ("", ["--skills-root", "--skill-root", "SKILL.md"]),
            ("migrate", ["first", "warning"]),
            ("build", ['"A;B"', "embedding", "seconds"]),
            ("rebuild", ["embedding", "seconds"]),
        ]:
            output = StringIO()
            with redirect_stdout(output):
                help_text(command, {})
            for term in terms:
                self.assertIn(term, output.getvalue())


class Migration(unittest.TestCase):
    """Use disposable source and destination folders for every destructive operation."""

    def test_recovery(self):
        """Interrupted copies retain the original, and a completed copy can be retried."""
        from migration import transfer, digest

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            src = root / "source"
            src.mkdir()
            dst = root / "target"
            (src / "keep").write_text("original")
            expected = digest(src)
            with patch("shutil.copytree", side_effect=OSError("full")):
                with self.assertRaises(OSError):
                    transfer(src, dst, expected)
            self.assertTrue(src.is_dir())
            self.assertFalse(dst.exists())
            dst.mkdir()
            (dst / "keep").write_text("different")
            with self.assertRaises(ValueError):
                transfer(src, dst, expected)
            self.assertTrue(src.is_dir())
            (dst / "keep").write_text("original")
            transfer(src, dst, expected)
            self.assertFalse(src.exists())
            self.assertEqual(expected, digest(dst))

    def test_scoping(self):
        """Different named copies move to scopes, explicit differences remain conflicts."""
        from migration import classify

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            rows = [
                dict(name="same", digest=n, agent=a, disposition="")
                for n, a in enumerate(("agent1", "agent2"))
            ]
            classify(rows, root)
            self.assertEqual([r["disposition"] for r in rows], ["move_scope"] * 2)
            for row in rows:
                row.update(agent=None, disposition="")
            classify(rows, root)
            self.assertEqual([r["disposition"] for r in rows], ["skip_conflict"] * 2)

    def test_destination(self):
        """An invocation-only destination selects the default index without a configured root."""
        from settings import resolve

        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, clear=True):
            root = Path(tmp)
            cfg = resolve(dict(command="migrate", skills_root=["a;b", "c"]), root)
            self.assertEqual(cfg.index, Path.cwd() / "a/skill-finder.index.sqlite")


class Interfaces(unittest.TestCase):
    def test_wrapping(self):
        """Provide compact help that remains readable in narrow host consoles."""
        import commands, io, contextlib

        for command in ["", *commands.OPTIONS]:
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                commands.help_text(command, {})
            self.assertLessEqual(max(map(len, output.getvalue().splitlines())), 70)
            self.assertNotIn("beside the executable", output.getvalue())

    def test_overrides(self):
        """Values remain literal even if they resemble help flags."""
        from commands import parse

        self.assertEqual(
            parse(["build", "--description", "--help"])["description"], "--help"
        )
        with self.assertRaises(ValueError):
            parse(["list", "[abc"])

    def test_safety(self):
        """Preserve the current index on a log collision or interrupted sidecar recovery."""
        from indexing import build
        from settings import resolve

        with tempfile.TemporaryDirectory() as tmp:
            pkg = Path(tmp)
            cfg = resolve(dict(command="build"), pkg)
            cfg.index.write_text("prior")
            cfg.log = cfg.index
            with self.assertRaises(ValueError):
                build(cfg, dict(command="build"))
            self.assertEqual(cfg.index.read_text(), "prior")

    def test_blank(self):
        """Blank defaults never alter multiline quoted text."""
        from config_move import parse

        data = parse('a="""\nkey = # literal\n"""\nb = # hi\nc=')
        self.assertEqual(data, dict(a="key = # literal\n", b=None, c=None))

    def test_invalid_settings(self):
        """A malformed registry reports an actionable error without a traceback."""
        from settings import resolve

        with tempfile.TemporaryDirectory() as tmp:
            pkg = Path(tmp)
            for raw in [
                '[agents]\nredirect="string"',
                '[agents]\nhome="string"',
                '[agents.home]\nbad=""',
            ]:
                (pkg / "skill-finder.toml").write_text(raw)
                with self.assertRaises(ValueError):
                    resolve(dict(command="build"), pkg)


class Recovery(unittest.TestCase):
    def test_incomplete_destination(self):
        """Refuse to replace a database with recovery state still present."""
        from storage import publish

        with tempfile.TemporaryDirectory() as tmp:
            index = Path(tmp) / "team"
            index.write_bytes(b"prior")
            Path(str(index) + "-wal").touch()
            with self.assertRaises(ValueError):
                publish(index, [], None, None)
            self.assertEqual(index.read_bytes(), b"prior")

    def test_readonly_model(self):
        """A completed cache must be reusable on a host denying writes to the model folder."""
        from encoder import acquire, CACHE

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / CACHE).mkdir()
            with patch("storage.locked", side_effect=PermissionError()):
                acquire(root)

    def test_redirect(self):
        """Ignore relative redirect environment values."""
        from migration import agents
        from settings import resolve

        with (
            tempfile.TemporaryDirectory() as tmp,
            patch.dict(os.environ, {"CODEX_HOME": "relative"}),
        ):
            c = resolve(dict(command="migrate"), Path(tmp))
            self.assertEqual(
                next(agents(c, dict(agent="codex")))[1],
                (Path.home() / ".codex/skills").resolve(),
            )

    def test_failed_summary(self):
        """A failed build still gives the requested summary."""
        import io, contextlib
        from indexing import build
        from settings import resolve

        with (
            tempfile.TemporaryDirectory() as tmp,
            contextlib.redirect_stdout(io.StringIO()) as stream,
        ):
            c = resolve(dict(command="build"), Path(tmp))
            with self.assertRaises(ValueError):
                build(c, dict(command="build", summary=True))
            self.assertIn("Summary:", stream.getvalue())

    def test_unknown_metadata(self):
        """Legacy schema 1 without root ownership retains unknown statistics."""
        import io, contextlib
        from storage import publish
        from settings import resolve
        from finder import inspect

        with (
            tempfile.TemporaryDirectory() as tmp,
            contextlib.redirect_stdout(io.StringIO()) as stream,
        ):
            c = resolve(dict(command="stats"), Path(tmp))
            publish(c.index, [], None, None)
            inspect(c, dict(command="stats"))
            self.assertIn("roots: unavailable", stream.getvalue())


class InterruptedMove(unittest.TestCase):
    def test_crash_before_main(self):
        """Even a process kill during pair publication cannot activate a lone overlay."""
        import config_move, subprocess
        from settings import resolve

        with tempfile.TemporaryDirectory() as tmp:
            pkg = Path(tmp)
            native = pkg / "bin"
            native.mkdir()
            (native / config_move.MAIN).write_text('[index]\npath="team.sqlite"')
            (native / config_move.LOCAL).write_text('[model]\nlocation="cache"')
            code = """
import os,config_move,sys
from pathlib import Path
original=os.link
def publish(src,dst):
    if Path(dst).name==config_move.MAIN:
        os._exit(42)
    original(src,dst)
os.link=publish
config_move.move(Path(sys.argv[1]))
"""
            result = subprocess.run(
                [sys.executable, "-B", "-c", code, tmp],
                cwd=Path(config_move.__file__).parent,
            )
            self.assertEqual(result.returncode, 42)
            cfg = resolve(dict(command="stats"), pkg)
            self.assertEqual(cfg.models, pkg / "models")
            self.assertTrue((native / config_move.LOCAL).is_file())
            config_move.move(pkg)
            self.assertEqual(
                resolve(dict(command="stats"), pkg).models, native / "cache"
            )

    def test_existing_overlay(self):
        """An unrelated overlay is never replaced or hidden, even with equal contents."""
        import config_move
        from settings import resolve

        with tempfile.TemporaryDirectory() as tmp:
            pkg = Path(tmp)
            native = pkg / "bin"
            native.mkdir()
            (native / config_move.MAIN).write_text('[index]\npath="team.sqlite"')
            overlay = pkg / config_move.LOCAL
            overlay.write_text('[model]\nlocation="custom"')
            (native / config_move.LOCAL).write_text(overlay.read_text())
            with self.assertRaises(FileExistsError):
                config_move.move(pkg)
            self.assertEqual(resolve(dict(command="stats"), pkg).models, pkg / "custom")

    def test_changed_source(self):
        """A concurrently updated source never gets recursively deleted after verification."""
        import migration

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "src"
            target = root / "dst"
            source.mkdir()
            (source / "file").write_text("old")
            expected = migration.digest(source)
            original = migration.digest

            def racing_digest(path):
                result = original(path)
                if path == source:
                    (source / "file").write_text("edited")
                return result

            with patch("migration.digest", side_effect=racing_digest):
                with self.assertRaises(ValueError):
                    migration.transfer(source, target, expected)
            self.assertEqual((source / "file").read_text(), "edited")

    def test_backup_restore(self):
        """A failed bootstrap swap restores the old package, then retry preserves a backup."""
        import migration

        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            target = folder / "skill-finder"
            target.mkdir()
            (target / "private").write_text("old")
            _, backup = migration.bootstrap(folder)
            rename = Path.rename

            def fail_swap(source, dest):
                if dest == target and source != backup:
                    raise OSError("swap failed")
                return rename(source, dest)

            with patch.object(Path, "rename", new=fail_swap):
                with self.assertRaises(OSError):
                    migration.install(target, backup)
            self.assertEqual((target / "private").read_text(), "old")
            migration.install(target, backup)
            self.assertEqual((backup / "private").read_text(), "old")
            self.assertEqual(migration.bootstrap(folder), (None, None))

    def test_closing_build(self):
        """When indexing fails the verified destination and previous database survive."""
        from migration import migrate
        from settings import resolve

        with (
            tempfile.TemporaryDirectory() as tmp,
            patch.dict(os.environ, {"SKILL_ROOT": tmp + "/library"}),
        ):
            pkg = Path(tmp)
            folder = pkg / "sources" / "notes"
            folder.mkdir(parents=True)
            (folder / "SKILL.md").write_text(
                "---\nname: notes\ndescription: Save notes\n---"
            )
            args = dict(
                command="migrate",
                skill_source=[str(folder.parent)],
                no_confirm=True,
                pattern=__import__("regex").compile(".*"),
                regex=".*",
            )
            cfg = resolve(args, pkg)
            cfg.index.parent.mkdir()
            cfg.index.write_bytes(b"prior")
            with patch("indexing.encode", side_effect=ValueError("offline")):
                with self.assertRaises(ValueError):
                    migrate(cfg, args)
            self.assertTrue((cfg.index.parent / "notes/SKILL.md").is_file())
            self.assertEqual(cfg.index.read_bytes(), b"prior")

    def test_retry_after_link_failure(self):
        """Failed publication of the overlay can be retried without manual cleanup."""
        import config_move

        with tempfile.TemporaryDirectory() as tmp:
            pkg = Path(tmp)
            native = pkg / "bin"
            native.mkdir()
            (native / config_move.MAIN).write_text('[index]\npath="team.sqlite"')
            (native / config_move.LOCAL).write_text('[model]\nlocation="cache"')
            with (
                patch("os.link", side_effect=OSError("full")),
                self.assertRaises(OSError),
            ):
                config_move.move(pkg)
            config_move.move(pkg)
            self.assertTrue((pkg / config_move.MAIN).exists())
            self.assertTrue((pkg / config_move.LOCAL).exists())


class Translation(unittest.TestCase):
    def setUp(self):
        import messages

        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        package = Path(tmp.name)
        self.locales = package / "locales"
        self.locales.mkdir()
        self.pl = self.locales / "skill-finder.pl.ftl"
        self.pl.write_text(
            "maintenance-skills-total = Umiejętności: { $total }\nmain-answer-yes = t tak\n",
            encoding="utf8",
        )
        self.addCleanup(messages.language, "en")
        self.enterContext(patch.object(messages, "PACKAGE", package))

    def test_local_language(self):
        """Read partial translations and use translated answers without replacing English."""
        import messages, migration

        messages.language("pl_PL.UTF-8", "stats")
        self.assertEqual(
            messages.tr("maintenance-skills-total", total=2), "Umiejętności: 2"
        )
        self.assertEqual(messages.tr("maintenance-log", path="abc"), "log: abc")
        for word in ["yes", "TAK"]:
            with patch("builtins.input", return_value=word):
                self.assertTrue(migration.confirm("?", False))

    def test_precedence(self):
        """Use system language only when configuration supplies no preference."""
        import messages

        with patch("messages.system_language", return_value="pl-PL"):
            messages.language("auto", "stats")
            self.assertIn(
                "Umiejętności", messages.tr("maintenance-skills-total", total=2)
            )
            messages.language("en", "stats")
            self.assertEqual(
                messages.tr("maintenance-skills-total", total=2), "skills: 2"
            )

    def test_invalid_selection(self):
        """Invalid translations warn once except in JSON search and operating system fallback."""
        import messages, contextlib, io

        self.pl.write_text("invalid {")
        for cmd, expected in [("stats", 1), ("search", 0)]:
            with contextlib.redirect_stderr(io.StringIO()) as stream:
                messages.language("pl", cmd)
                self.assertEqual(
                    messages.tr("maintenance-skills-total", total=2), "skills: 2"
                )
            self.assertEqual(len(stream.getvalue().splitlines()), expected)


class PlanReports(unittest.TestCase):
    """Compare human and machine plans for the same reversible fixtures."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.pkg = Path(temp.name)
        self.root = self.pkg / "library"
        self.root.mkdir()
        self.source = self.pkg / "source one"
        self.second = self.pkg / "source two"
        self.enterContext(
            patch.dict(
                os.environ,
                {
                    "SKILL_ROOT": str(self.root),
                    "CODEX_HOME": str(self.source),
                    "CLAUDE_CONFIG_DIR": str(self.second),
                },
            )
        )

    def write(self, path, text="review code"):
        folder = path.parent
        folder.mkdir(parents=True, exist_ok=True)
        path.write_text(
            f"---\nname: {folder.name}\ndescription: {text}\n---\n", encoding="utf8"
        )

    def plan(self, *args):
        from migration import select, scan, classify, report
        from commands import parse
        from settings import resolve

        a = parse(["migrate", *args])
        c = resolve(a, self.pkg)
        sources = select(c, a)
        rows = scan(sources, a)
        classify(rows, c.roots[0])
        return report(c, a, sources, rows)

    def test_index_change_key(self):
        """A punctuation-only edit needs no embedding, even when description bytes differ."""
        from storage import publish

        index = self.root / "skill-finder.index.sqlite"
        file = self.root / "old" / "SKILL.md"
        self.write(file, "Review code!!")
        self.write(self.source / "new" / "SKILL.md")
        publish(
            index,
            [
                dict(
                    skill_id=1,
                    name="old",
                    description="review code",
                    file=file.as_posix(),
                    embedding_text="review code",
                    nested=0,
                    duplicate=0,
                    agent=None,
                    embedding=bytes(768 * 4),
                )
            ],
            None,
            None,
        )
        args = ["--skill-source", str(self.source), "--dry-run"]
        plan = self.plan(*args)
        self.assertEqual(plan["index"]["update"], [])
        self.assertEqual(plan["index"]["add"][0]["name"], "new")
        self.write(file, "Review project")
        self.assertEqual(self.plan(*args)["index"]["update"][0]["name"], "old")

    def test_explicit(self):
        """Explicit replay records effective selectors once without dry-run switches."""
        from migration import text_report

        for src in [self.source, self.second]:
            self.write(src / "review" / "SKILL.md", src.name)
        self.write(self.source / "notes" / "SKILL.md")
        plan = self.plan(
            "--skill-source",
            str(self.source),
            "--skill-source",
            str(self.second),
            "--dry-run-json-report",
            "--force-rebuild",
            "--no-confirm",
            "--skill-root",
            str(self.root) + ";ignored",
        )
        self.assertEqual(plan["report_version"], 2)
        self.assertEqual(plan["agents"], [])
        self.assertEqual([s["selected"] for s in plan["sources"]], [1, 0])
        self.assertTrue(all(s["agent"] is None for s in plan["skills"]))
        self.assertCountEqual(
            [w["code"] for w in plan["warnings"]],
            ["conflict", "conflict", "extra_skill_roots"],
        )
        for flag in ["--force-rebuild", "--no-confirm"]:
            for field in ["command", "real_command"]:
                self.assertEqual(plan[field].count(flag), 1)
        self.assertIn("--dry-run-json-report", plan["command"])
        self.assertNotIn("--dry-run", plan["real_command"])
        self.assertNotIn("ignored", plan["real_command"])
        self.assertEqual(plan["real_command"].count("--skill-source"), 2)
        self.assertIn('--regex ".*"', plan["real_command"])
        text = text_report(plan)
        self.assertEqual(text.splitlines()[0], "DRY RUN - nothing will be changed.")
        self.assertEqual(text.count("Stage "), 7)
        self.assertIn("Exit code a real run aims for: 0", text)
        self.assertIn("Run for real:", text)
        self.assertLessEqual(max(map(len, text.splitlines())), 78)

    def test_agents(self):
        """Named reports describe redirect variables and the files that differ by agent."""
        from migration import text_report

        for src in [self.source, self.second]:
            self.write(src / "skills/review/SKILL.md")
            (src / "skills/review/tool.py").write_text(src.name)
        plan = self.plan("--agent", "codex,claude", "--dry-run")
        self.assertEqual(plan["report_version"], 1)
        self.assertNotIn("sources", plan)
        self.assertEqual(plan["agents"][0]["redirect_variable"], "CODEX_HOME")
        self.assertEqual(plan["agents"][0]["home"], self.source.as_posix())
        self.assertEqual(plan["totals"]["move_scope"], 2)
        text = text_report(plan)
        for phrase in [
            "Stage 1 of 7",
            "Stage 7 of 7",
            "CODEX_HOME",
            "tool.py",
            "Create scope folder",
            "Install bootstrap",
            "Index missing: yes",
            "Model:",
            "none",
        ]:
            self.assertIn(phrase, text)

    def test_disposition_details(self):
        """Conflicts have no destination. Duplicate removals name the verified keeper."""
        for src in [self.source, self.second]:
            self.write(src / "review" / "SKILL.md")
        args = [
            "--skill-source",
            str(self.source),
            "--skill-source",
            str(self.second),
            "--dry-run",
        ]
        plan = self.plan(*args)
        self.assertIn(self.source.as_posix(), plan["skills"][1]["reason"] or "")
        self.write(self.root / "review" / "SKILL.md", "existing")
        plan = self.plan(*args)
        self.assertTrue(all(r["destination"] is None for r in plan["skills"]))
        self.assertEqual(plan["index"]["action"], "none")
        self.assertFalse(plan["index"]["index_missing"])
        self.assertIsNone(plan["index"]["model"])

    def test_regex_replay(self):
        """PowerShell replay retains regex escapes and literal environment-like fragments."""
        self.write(self.source / "review" / "SKILL.md")
        pattern = r"^(review|case\d+)$"
        plan = self.plan(
            "--skill-source", str(self.source), "--regex", pattern, "--dry-run"
        )
        self.assertIn(pattern, plan["real_command"])
        self.assertIn("--regex", plan["command"])

    def test_fluent_numbers(self):
        """Plural selection receives numbers while script-readable counts stay ungrouped."""
        from messages import tr
        from migration import text_report

        self.write(self.source / "review" / "SKILL.md")
        plan = self.plan("--skill-source", str(self.source), "--dry-run")
        self.assertIn("Move to the global root (1 skill)", text_report(plan))
        self.assertEqual(tr("migrate-report-text-removal-count", count=1), "1 removal")
        self.assertEqual(tr("migrate-report-text-removal-count", count=2), "2 removals")
        self.assertEqual(tr("maintenance-skills-total", total=1234), "skills: 1234")
