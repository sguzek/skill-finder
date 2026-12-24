import sys, unittest, tempfile, os, io, json
from pathlib import Path
from unittest.mock import patch
from contextlib import redirect_stdout

sys.path.insert(
    0, str(Path(__file__).resolve().parents[2] / "skills/skill-finder/scripts")
)
from commands import parse, help_text
from settings import resolve, HOMES
from config_move import rebase, parse as toml


class Named(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.dict(os.environ))
        os.environ.pop("SKILL_ROOT", None)
        self.main = self.home / "skill-finder.toml"
        self.main.write_text(
            f"[[index]]\nroots=['{self.home/'one'}']\npath='old.db'\n[[index]]\nroots=['{self.home/'two'}']\npath='two.db'\n"
        )

    def test_batch_winning_snapshot(self):
        """Overlapping indexes must return the description and vector that won."""
        import struct
        import finder

        config = resolve(parse(["search"]), self.home)
        meta = {"embedding_parameters": finder.IDENTITY}

        def snapshot(label, x, y):
            blob = struct.pack("<768f", x, y, *([0.0] * 766))
            row = dict(
                file="shared/SKILL.md",
                name="shared",
                agent=None,
                nested=False,
                description=label,
                embedding=blob,
            )
            return meta, [row]

        first = snapshot("original", 1, 0)
        second = snapshot("edited", 0, 1)
        query = [{"query": "alpha", "debug": True}, "beta"]
        for y in (1, 2):
            with patch.object(finder, "request", return_value=query), patch.object(
                finder, "read", side_effect=[first, second]
            ), patch.object(finder, "Encoder") as encoder:
                encoder.return_value.embed.side_effect = [
                    [first[1][0]["embedding"]],
                    [snapshot("", y - 1, y)[1][0]["embedding"]],
                ]
                (hit,) = finder.search(config, {})["results"]
                self.assertEqual(hit["index_name"], "one")
                self.assertEqual(hit["skill_description_and_activation"], "original")
                self.assertEqual(hit["skill_embedding_vector"][:2], (1.0, 0.0))

    def test_help(self):
        """Every command documents selection and respects line width."""
        for cmd in ("", "build", "rebuild", "search", "list", "stats", "migrate"):
            with redirect_stdout(io.StringIO()) as out:
                help_text(cmd, HOMES)
            self.assertIn("--index-name", out.getvalue())
            self.assertLessEqual(max(map(len, out.getvalue().splitlines())), 70)

    def test_transfer_args(self):
        """Wildcard transfers accept an agent scope but require a named destination."""
        parse(
            "migrate --source one --index-name two --agent codex re* --exclude".split()
        )
        for args in [
            "migrate --source one",
            "list --index-name one --index-path x",
            "migrate --source one --index-name two --skill-source x",
        ]:
            with self.assertRaises(ValueError):
                parse(args.split())

    def test_rebase(self):
        """Each relative database remains inside bin after consent."""
        self.assertEqual(
            [v["path"] for v in toml(rebase(self.main.read_text()))["index"]],
            ["bin/old.db", "bin/two.db"],
        )

    def test_selection(self):
        """Local replacements drop omitted properties without disturbing order."""
        (self.home / "skill-finder.local.toml").write_text(
            f"[[index]]\nname='one'\nroots=['{self.home/'other'}']"
        )
        c = resolve(parse("list --index-name two,one".split()), self.home)
        self.assertEqual(
            [v.index for v in c.targets],
            [self.home / "other/skill-finder.index.sqlite", self.home / "two.db"],
        )
        os.environ["SKILL_ROOT"] = f"{self.home/'a'};{self.home/'b'};{self.home/'a'}"
        self.assertEqual(
            [v.name for v in resolve(parse(["list"]), self.home).targets], ["a", "b"]
        )
        with self.assertRaises(ValueError):
            resolve(parse(["list", "--index-name", "x"]), self.home)
        self.assertEqual(
            resolve(parse(["list", "--config", str(self.main)]), self.home).name, "one"
        )

    def test_duplicate(self):
        """Duplicate derived names and aliased files cannot be published."""
        original = self.main.read_text()
        for table in (
            original,
            f"[[index]]\nroots=['{self.home/'three'}']\npath='old.db'",
        ):
            self.main.write_text(self.main.read_text() + table)
            with self.assertRaises(ValueError):
                resolve(parse(["build"]), self.home)
            self.main.write_text(original)

    def skill(self, relative):
        path = self.home / relative
        path.mkdir(parents=True)
        (path / "SKILL.md").write_text(
            f"---\nname: {path.name}\ndescription: test {path.name}\n---\n"
        )

    def cli(self, *argv, code=0):
        import subprocess

        result = subprocess.run(
            [
                sys.executable,
                Path(sys.path[0]) / "skill-finder.py",
                *argv,
                "--config",
                self.main,
            ],
            input="",
            text=True,
            capture_output=True,
            cwd=self.home,
        )
        self.assertEqual(result.returncode, code, result.stdout + result.stderr)
        return result.stdout

    def prepare(self):
        self.skill("one/review")
        self.skill("two/testing")
        with self.main.open("a") as f:
            f.write(f"[model]\nlocation='{os.environ['TEST_MODELS']}'\n")
        self.cli("build")

    @unittest.skipUnless(os.getenv("TEST_MODELS"), "requires pinned model")
    def test_multi(self):
        """Rank globally, expose ownership and preserve configured order."""
        self.prepare()
        out = self.cli("list")
        self.assertIn("description: (not set)", out)
        self.assertLess(out.index("index: one"), out.index("index: two"))
        self.assertNotIn("index: one", self.cli("stats", "--index-name", "two"))
        self.assertEqual(
            json.loads(self.cli("search", "testing", "--top-n", "1"))["results"][0][
                "index_name"
            ],
            "two",
        )
        self.cli("build", "--index-name", "one,bad", code=2)

    @unittest.skipUnless(os.getenv("TEST_MODELS"), "requires pinned model")
    def test_transfer(self):
        """Transfer one scope, then the last record. Both indexes remain readable."""
        self.skill("one/.codex/review")
        self.prepare()
        cmd = [
            "migrate",
            "--source",
            "one",
            "--index-name",
            "two",
            "re*",
            "--no-confirm",
        ]
        scope = cmd + ["--agent", "codex"]
        plan = json.loads(self.cli(*scope, "--dry-run-json-report"))
        self.assertEqual(plan["report_version"], 3)
        self.assertEqual(len(plan["source_index"]["remove"]), 1)
        self.assertEqual(plan["agents"], [])
        self.cli(*scope)
        self.assertTrue((self.home / "two/.codex/review/SKILL.md").exists())
        self.assertTrue((self.home / "one/review/SKILL.md").exists())
        self.cli(*cmd)
        self.cli(*cmd)
        self.assertNotIn("review", self.cli("list", "--index-name", "one"))
        self.assertIn("review", self.cli("list", "--index-name", "two"))
        self.assertFalse((self.home / "one/skill-finder").exists())

    @unittest.skipUnless(os.getenv("TEST_MODELS"), "requires pinned model")
    def test_pending(self):
        """Failed final publication must retry without repeating the move."""
        from transfers import prune
        from storage import locked, read

        self.prepare()
        src = resolve(parse(["list", "--index-name", "one"]), self.home)
        original = Path.replace

        def fail(path, target):
            if target == src.index:
                raise PermissionError("busy")
            return original(path, target)

        folder = self.home / "one/review"
        folder.rename(self.home / "two/review")
        with locked(src.state, "index"), patch.object(
            Path, "replace", fail
        ), self.assertRaises(PermissionError):
            prune(src, {folder})
        cmd = ["migrate", "--source", "one", "--index-name", "two", "*", "--no-confirm"]
        self.skill("one/review")
        self.cli(*cmd, code=1)
        self.assertEqual(len(read(src.index)[1]), 1)
        folder.rename(self.home / "recreated")
        self.cli(*cmd)
        self.assertEqual(read(src.index)[1], [])

    def test_safe_scope(self):
        """A replaced scoped parent cannot redirect a recorded skill to another tree."""
        from transfers import recorded
        from storage import publish
        from encoder import IDENTITY
        from indexing import frontmatter

        src = resolve(parse(["list", "--index-name", "one"]), self.home)
        self.skill("one/.codex/review")
        file = self.home / "one/.codex/review/SKILL.md"
        row = frontmatter(file) | dict(
            skill_id=1,
            agent=None,
            file=file.as_posix(),
            duplicate=0,
            nested=0,
            embedding=bytes(4 * IDENTITY["dimensions"]),
        )
        publish(
            src.index, [row], [dict(path=src.roots[0].as_posix(), skill_ids=[1])], None
        )
        with self.assertRaises(ValueError):
            list(recorded(src, [], {}))

    def test_safe_parent(self):
        """Never follow a scoped parent link inside a configured root."""
        from transfers import recorded
        from storage import publish
        from encoder import IDENTITY
        from indexing import frontmatter

        src = resolve(parse(["list", "--index-name", "one"]), self.home)
        self.skill("one/.codex/review")
        file = self.home / "one/.codex/review/SKILL.md"
        row = frontmatter(file) | dict(
            skill_id=1,
            agent="codex",
            file=file.as_posix(),
            duplicate=0,
            nested=0,
            embedding=bytes(4 * IDENTITY["dimensions"]),
        )
        publish(
            src.index, [row], [dict(path=src.roots[0].as_posix(), skill_ids=[1])], None
        )
        with patch("transfers.link", side_effect=lambda p: p.name == ".codex"):
            with self.assertRaises(ValueError):
                list(recorded(src, [], {}))

    def test_reuse(self):
        """The same text in an unindexed file still requires a new vector."""
        from indexing import prepare

        old = [dict(file="old", skill_id=1, embedding_text="same", embedding=b"known")]
        new = [dict(file="new", embedding_text="same")]
        self.assertEqual(prepare(new, old, True), new)

    @unittest.skipUnless(os.getenv("TEST_MODELS"), "requires pinned model")
    def test_saved(self):
        """Saved text must identify both databases and replay the filter."""
        self.prepare()
        self.cli(
            "migrate",
            "--source",
            "one",
            "--index-name",
            "two",
            "re*",
            "--dry-run",
            "--persist-plan",
            "plan.txt",
        )
        plan = (self.home / "plan.txt").read_text()
        for name in ("old.db", "two.db", "--source", "--index-name", "re*"):
            self.assertIn(name, plan)

    @unittest.skipUnless(os.getenv("TEST_MODELS"), "requires pinned model")
    def test_collision(self):
        """A blocked writer and a matching destination both preserve the source."""
        from storage import locked

        self.prepare()
        cmd = ["migrate", "--source", "one", "--index-name", "two", "*", "--no-confirm"]
        dst = resolve(parse(["list", "--index-name", "two"]), self.home)
        with locked(dst.state, "index"):
            self.cli(*cmd, code=1)
        self.skill("two/review")
        before = (self.home / "old.db").read_bytes()
        self.cli(*cmd)
        self.assertTrue((self.home / "one/review/SKILL.md").exists())
        self.assertEqual((self.home / "old.db").read_bytes(), before)
        self.cli(
            "migrate",
            "--source",
            "one",
            "--index-name",
            "one",
            "*",
            "--dry-run",
            code=2,
        )
        self.cli(
            "migrate",
            "--source",
            "one",
            "--index-name",
            "two",
            "--regex",
            "^no$",
            "--exclude",
            "--dry-run",
        )

    def test_collision_files(self):
        """Aliased default databases must fail before either path can be replaced."""
        self.main.write_text(
            f"[[index]]\nroots=['{self.home/'one'}']\n[[index]]\nroots=['{self.home/'two'}']\n"
        )
        for root in ["one", "two"]:
            (self.home / root).mkdir()
        path = self.home / "one/skill-finder.index.sqlite"
        path.write_bytes(b"")
        os.link(path, self.home / "two/skill-finder.index.sqlite")
        with self.assertRaises(ValueError):
            resolve(parse(["build"]), self.home)

    @unittest.skipUnless(os.getenv("TEST_MODELS"), "requires pinned model")
    def test_stale(self):
        """Changed names must fail with a source build remedy before files move."""
        self.prepare()
        file = self.home / "one/review/SKILL.md"
        file.write_text("---\nname: different\ndescription: changed\n---\n")
        out = self.cli(
            "migrate",
            "--source",
            "one",
            "--index-name",
            "two",
            "*",
            "--no-confirm",
            code=1,
        )
        self.assertIn("build --index-name one", out)
        self.assertTrue(file.exists())

    @unittest.skipUnless(os.getenv("TEST_MODELS"), "requires pinned model")
    def test_incompatible(self):
        """Require explicit rebuild approval, including with --no-confirm."""
        import sqlite3
        from contextlib import closing

        self.prepare()
        with closing(sqlite3.connect(self.home / "two.db")) as db, db:
            db.execute(
                "update metadata set value=json_set(value,'$.model','previous') where key='embedding_parameters'"
            )
        cmd = [
            "migrate",
            "--source",
            "one",
            "--index-name",
            "two",
            "re*",
            "--no-confirm",
        ]
        plan = json.loads(self.cli(*cmd, "--dry-run-json-report"))
        self.assertTrue(plan["index"]["rebuild_first"])
        self.assertIn("'re*'", plan["real_command"])
        self.assertFalse(
            any(
                row["op"] in ("install_bootstrap", "seed_config", "backup")
                for row in plan["fs_actions"]
            )
        )
        self.cli(*cmd, code=2)
        self.assertTrue((self.home / "one/review").exists())
        (self.home / "two/testing").rename(self.home / "unindexed")
        self.cli(*cmd, "--force-rebuild", code=1)
        self.assertTrue((self.home / "one/review").exists())
        (self.home / "unindexed").rename(self.home / "two/testing")
        self.cli(*cmd, "--force-rebuild")
        self.assertTrue((self.home / "two/review").exists())
