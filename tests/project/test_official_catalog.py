import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

class OfficialCatalogTests(unittest.TestCase):
    def test_curated_catalog_validator_offline(self):
        result = subprocess.run(
            ["python3", "scripts/validate_official_apps.py"],
            cwd=ROOT,
            text=True,
            capture_output=True,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("50 aplicações únicas", result.stdout)

if __name__ == "__main__":
    unittest.main()
