import json
import runpy
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

class PreflightDefinitionTests(unittest.TestCase):
    def test_unsuccessful_version_query_reports_the_exit_status(self):
        command_version = runpy.run_path(str(ROOT / "ci/preflight.py"))["command_version"]
        with tempfile.TemporaryDirectory() as directory:
            executable = Path(directory) / "fixture-command"
            executable.write_text("#!/bin/sh\nprintf 'not a version\\n'\nexit 23\n")
            executable.chmod(0o700)
            self.assertEqual(
                command_version(str(executable)),
                {"present": True, "path": str(executable), "version": "version query failed (exit 23)"},
            )

    def test_user_namespace_limit_must_allow_creation(self):
        capabilities = runpy.run_path(str(ROOT / "ci/preflight.py"))["capabilities"]
        with tempfile.TemporaryDirectory() as directory:
            proc_root = Path(directory)
            limit = proc_root / "sys/user/max_user_namespaces"
            limit.parent.mkdir(parents=True)
            self.assertFalse(capabilities(proc_root)["user_namespaces"])
            for value, expected in [("0\n", False), ("100\n", True), ("invalid\n", False)]:
                with self.subTest(value=value):
                    limit.write_text(value)
                    self.assertEqual(capabilities(proc_root)["user_namespaces"], expected)

    def test_environment_matrix_is_development_only_and_complete(self):
        data = json.loads((ROOT / "ci/environments.json").read_text())
        self.assertTrue(data["policy"]["developmentOnly"])
        self.assertFalse(data["policy"]["productionPublishing"])
        self.assertFalse(data["policy"]["privilegedUntrustedPrs"])
        self.assertFalse(data["policy"]["userPcAllowed"])
        self.assertEqual(
            {item["distro"] for item in data["inventoryContainers"]},
            {"ubuntu", "debian", "fedora", "arch", "opensuse"},
        )
        for item in data["inventoryContainers"]:
            self.assertIn(":", item["image"])
            self.assertIn(item["mode"], {"native", "flatpak"})

    def test_ci_matrix_uses_registered_images(self):
        workflow = (ROOT / ".github/workflows/ci.yml").read_text()
        data = json.loads((ROOT / "ci/environments.json").read_text())
        for item in data["inventoryContainers"]:
            self.assertIn(f"image: {item['image']}", workflow)

    def test_support_matrix_is_versioned_and_traceable(self):
        data = json.loads((ROOT / "project/support_matrix.json").read_text())
        self.assertEqual(data["schemaVersion"], 1)
        self.assertEqual(data["profiles"]["v1"]["catalogMinimumOfficialApplications"], 50)
        self.assertIn("x86_64", data["profiles"]["linkos"]["architecture"])
        self.assertIn("managed_appimage", data["profiles"]["linkos"]["requiredCapabilities"])
        systems = {}
        for cell in data["cells"]:
            systems.setdefault(cell["system"], cell)
        for name in ["ubuntu", "debian", "fedora", "archlinux", "opensuse-leap"]:
            self.assertEqual(systems[name]["evidenceClass"], "ci_container")
        for cell in data["cells"]:
            if cell["inventory"] == "inventory_verified":
                self.assertEqual(cell["operation"], "inventory_scan")
                self.assertRegex(cell["evidenceCommit"], r"^[0-9a-f]{40}$")
        snap_rows = [cell for cell in data["cells"] if cell["provider"] == "snap"]
        self.assertEqual(len(snap_rows), 2)
        self.assertEqual({cell["system"] for cell in snap_rows}, {"ubuntu"})
        self.assertEqual({cell["version"] for cell in snap_rows}, {"22.04.5", "24.04"})
        lifecycle = [cell for cell in snap_rows if cell["lifecycle"] == "lifecycle_validated"]
        self.assertEqual(len(lifecycle), 1)
        self.assertEqual(lifecycle[0]["operation"], "snap_system_install_update_remove")
        self.assertRegex(lifecycle[0]["evidenceCommit"], r"^[0-9a-f]{40}$")
        for name in ["linux-mint", "zorin-os", "cachyos", "manjaro"]:
            self.assertEqual(systems[name]["inventory"], "fixture_only")
        link = data["requirementTaskGateLinks"][0]
        self.assertEqual(link["requirement"], "UR-005")
        self.assertIn("UG-10", link["gates"])

if __name__ == "__main__":
    unittest.main()
