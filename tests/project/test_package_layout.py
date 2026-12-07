import shutil
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
BINARIES = ("unify", "unify-gui", "unifyd", "unify-appimage-helper")


class PackageLayoutTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.build = Path(temp.name) / "build output"
        self.stage = Path(temp.name) / "package root"
        self.build.mkdir()
        self.stage.mkdir()
        for name in (*BINARIES, "polkit_test_agent"):
            binary = self.build / name
            binary.write_text(f"binary fixture: {name}\n")
            binary.chmod(0o700)

    def run_staging(self, script=ROOT / "packaging/stage.sh"):
        return subprocess.run(
            ["bash", str(script), str(self.build), str(self.stage)],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_stages_only_production_binaries_and_service_integration(self):
        result = self.run_staging()
        self.assertEqual(result.returncode, 0, result.stderr)
        config_files = {
            "usr/lib/systemd/system/unifyd.service": "systemd/unifyd.service",
            "usr/share/dbus-1/system.d/dev.unify.Manager1.conf": "dbus/dev.unify.Manager1.conf",
            "usr/share/polkit-1/actions/dev.unify.policy": "polkit/dev.unify.policy",
            "usr/share/applications/dev.unify.Unify.desktop": "packaging/dev.unify.Unify.desktop",
        }
        expected = set(config_files) | {f"usr/bin/{name}" for name in BINARIES}
        self.assertEqual(
            {str(path.relative_to(self.stage)) for path in self.stage.rglob("*") if path.is_file()},
            expected,
        )
        for name in BINARIES:
            staged = self.stage / "usr/bin" / name
            self.assertEqual(staged.read_bytes(), (self.build / name).read_bytes())
            self.assertEqual(stat.S_IMODE(staged.stat().st_mode), 0o755)
        for name, source in config_files.items():
            staged = self.stage / name
            self.assertEqual(staged.read_bytes(), (ROOT / source).read_bytes())
            self.assertEqual(stat.S_IMODE(staged.stat().st_mode), 0o644)

    def test_missing_binary_leaves_staging_directory_empty(self):
        (self.build / "unify-appimage-helper").unlink()
        result = self.run_staging()
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("unify-appimage-helper", result.stderr)
        self.assertEqual(list(self.stage.iterdir()), [])

    def test_failed_install_removes_incomplete_layout(self):
        script = self.stage.parent / "incomplete checkout/packaging/stage.sh"
        script.parent.mkdir(parents=True)
        shutil.copyfile(ROOT / "packaging/stage.sh", script)
        result = self.run_staging(script)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unifyd.service", result.stderr)
        self.assertEqual(list(self.stage.iterdir()), [])

    def test_existing_destination_files_are_preserved(self):
        sentinel = self.stage / ".keep"
        sentinel.write_bytes(b"existing data")
        result = self.run_staging()
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertEqual(list(self.stage.iterdir()), [sentinel])
        self.assertEqual(sentinel.read_bytes(), b"existing data")
