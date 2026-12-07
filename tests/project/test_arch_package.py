import hashlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]


class ArchPackageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.repo = Path(temp.name) / "checkout"
        self.output = Path(temp.name) / "package bundle"
        self.recipe_dir = self.repo / "packaging/arch"
        self.recipe_dir.mkdir(parents=True)
        for name in ("prepare.py", "PKGBUILD.in"):
            shutil.copyfile(ROOT / "packaging/arch" / name, self.recipe_dir / name)
        self.manifest = self.repo / "Cargo.toml"
        self.manifest.write_text('[workspace.package]\nversion = "0.1.0"\n')
        self.git("init", "-q")
        self.git("add", ".")
        self.git(
            "-c", "user.name=Unify Test", "-c", "user.email=test@example.invalid",
            "commit", "-qm", "Fixture for the Arch package",
        )
        self.commit = self.git("rev-parse", "HEAD").strip()

    def git(self, *args):
        return subprocess.check_output(["git", "-C", str(self.repo), *args], text=True)

    def run_prepare(self):
        return subprocess.run(
            [sys.executable, str(self.recipe_dir / "prepare.py"), self.commit, str(self.output)],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_pins_recipe_version_and_archive_to_the_commit(self):
        self.manifest.write_text('[workspace.package]\nversion = "9.9.9"\n')
        (self.recipe_dir / "PKGBUILD.in").write_text("dirty template\n")
        result = self.run_prepare()
        self.assertEqual(result.returncode, 0, result.stderr)
        subprocess.run(["bash", "-n", str(self.output / "PKGBUILD")], check=True)
        recipe = (self.output / "PKGBUILD").read_text()
        archive = self.output / f"unify-{self.commit}.tar.gz"
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        self.assertIn("pkgver=0.1.0", recipe)
        self.assertIn(f"_commit={self.commit}", recipe)
        self.assertIn(f"sha256sums=('{digest}')", recipe)
        self.assertNotIn("dirty template", recipe)
        with tarfile.open(archive) as source:
            manifest = source.extractfile(f"unify-{self.commit}/Cargo.toml")
            self.assertEqual(manifest.read(), b'[workspace.package]\nversion = "0.1.0"\n')

    def test_leaves_existing_output_untouched(self):
        self.output.mkdir()
        original = self.output / "PKGBUILD"
        original.write_text("existing recipe\n")
        result = self.run_prepare()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(list(self.output.iterdir()), [original])
        self.assertEqual(original.read_text(), "existing recipe\n")
