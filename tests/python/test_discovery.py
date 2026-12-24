"""Paths must obey the same discovery boundary on both platforms."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "skills/skill-finder/scripts"))
from settings import resolve
from indexing import walk


class Discovery(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        env = patch.dict("os.environ", {"SKILL_ROOT": str(self.root)})
        env.start()
        self.addCleanup(env.stop)

    def test_unsafe_and_malformed_cli_globs(self):
        """Reject dangerous or malformed patterns before discovery starts."""
        for pattern in ["../hidden", r"..\hidden", "/absolute", "C:/private", "[abc"]:
            with self.subTest(pattern=pattern), self.assertRaises(ValueError):
                resolve(dict(command="build", exclude_path=[pattern]), self.root)

    def test_recursive_pattern_at_root(self):
        """A recursive exclusion spans zero levels as well as nested folders."""
        for name in ("drafts", "notes/drafts", "published"):
            folder = self.root / name
            folder.mkdir(parents=True)
            (folder / "SKILL.md").touch()
        cfg = resolve(dict(command="build", discovery_depth=0,
                           exclude_path=["**/drafts/**"]), self.root)
        names = [file.parent.name for _, file, _, _ in walk(cfg, self.root, set(), self.root)]
        self.assertEqual(names, ["published"])

    def test_blank_array_preserves_visibility(self):
        """Clearing the default exclusions exposes direct skills in .archive."""
        (self.root / "skill-finder.toml").write_text("[skills]\nexclude_paths=[]\n")
        (self.root / ".archive").mkdir()
        (self.root / ".archive/SKILL.md").touch()
        cfg = resolve(dict(command="build"), self.root)
        self.assertEqual(len(list(walk(cfg, self.root, set(), self.root))), 1)
