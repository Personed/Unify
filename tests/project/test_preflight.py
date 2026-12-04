import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

class PreflightDefinitionTests(unittest.TestCase):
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

if __name__ == "__main__":
    unittest.main()
