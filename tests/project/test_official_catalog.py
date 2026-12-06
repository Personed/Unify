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

    def test_malformed_documents_report_where_the_shape_is_invalid(self):
        registry = ROOT / "registry/official-apps.json"
        report = ROOT / "registry/official-apps-report.json"
        for is_registry, original, label in ((True, registry, "registro"), (False, report, "relatório")):
            for root_is_object in (True, False):
                with self.subTest(label=label, root_is_object=root_is_object), tempfile.TemporaryDirectory() as directory:
                    data = json.loads(original.read_text(encoding="utf-8"))
                    if root_is_object:
                        data["applications"][0] = None
                        diagnostic = f"{label}.applications[0] deve ser um objeto"
                    else:
                        data = []
                        diagnostic = f"{label}: a raiz deve ser um objeto JSON"
                    path = Path(directory) / "malformed.json"
                    path.write_text(json.dumps(data), encoding="utf-8")
                    inputs = [path, report] if is_registry else [registry, path]
                    result = subprocess.run(
                        ["python3", "scripts/validate_official_apps.py", *inputs],
                        cwd=ROOT,
                        text=True,
                        capture_output=True,
                    )
                    self.assertEqual(result.returncode, 1, result.stderr)
                    self.assertIn(diagnostic, result.stderr)
                    self.assertNotIn("Traceback", result.stderr)

if __name__ == "__main__":
    unittest.main()
