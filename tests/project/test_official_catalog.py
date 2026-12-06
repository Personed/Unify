import json
import subprocess
import tempfile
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

    def test_report_that_disagrees_with_registry_is_rejected(self):
        for problem in ("digest", "duplicado"):
            with self.subTest(problem=problem), tempfile.TemporaryDirectory() as directory:
                report = json.loads((ROOT / "registry/official-apps-report.json").read_text())
                apps = report["applications"]
                if problem == "digest":
                    apps[0]["verification_available"]["artifact_sha256"] = "0" * 64
                else:
                    apps.append(apps[0])
                report_path = Path(directory) / "report.json"
                report_path.write_text(json.dumps(report))
                result = subprocess.run(
                    ["python3", "scripts/validate_official_apps.py", "registry/official-apps.json", str(report_path)],
                    cwd=ROOT,
                    text=True,
                    capture_output=True,
                )
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(problem, result.stderr)

if __name__ == "__main__":
    unittest.main()
