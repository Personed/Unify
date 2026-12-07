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
        for problem in ("digest", "duplicado", "arquiteturas", "revisão"):
            with self.subTest(problem=problem), tempfile.TemporaryDirectory() as directory:
                report = json.loads((ROOT / "registry/official-apps-report.json").read_text())
                apps = report["applications"]
                if problem == "digest":
                    apps[0]["verification_available"]["artifact_sha256"] = "0" * 64
                elif problem == "arquiteturas":
                    original_arches = apps[0]["architectures"]
                    apps[0]["architectures"] = ["aarch64"] if original_arches == ["x86_64"] else ["x86_64"]
                elif problem == "revisão":
                    report["catalog"]["revision"] += 1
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

    def test_malformed_nested_fields_produce_diagnostics(self):
        originals = [ROOT / "registry/official-apps.json", ROOT / "registry/official-apps-report.json"]
        cases = [
            (0, ("schema_version",), True, "registry.schema_version != 1"),
            (0, ("schema_version",), 1.0, "registry.schema_version != 1"),
            (0, ("registry",), [], "registro.registry deve ser um objeto"),
            (0, ("registry", "revision"), True, "revisão do registro inválida"),
            (0, ("registry", "revision"), 0, "revisão do registro inválida"),
            (0, ("registry", "revision"), 2**64, "revisão do registro inválida"),
            (0, ("applications", 0, "id"), [], "registro.applications[0].id inválido"),
            (0, ("applications", 0, "sources", 0), [], "sources[0] deve ser um objeto"),
            (
                0, ("applications", 0, "sources", 0, "artifact", "architectures"),
                [[]], "arquiteturas inválidas",
            ),
            (
                0, ("applications", 0, "sources", 0, "artifact", "digest", "value"),
                123, "digest sha256 inválido",
            ),
            (1, ("schema_version",), True, "report.schema_version != 1"),
            (1, ("schema_version",), 1.0, "report.schema_version != 1"),
            (1, ("catalog",), True, "relatório.catalog deve ser um objeto"),
            (1, ("catalog", "revision"), -1, "revisão do relatório inválida"),
            (1, ("catalog", "revision"), "1", "revisão do relatório inválida"),
            (1, ("applications", 0, "id"), {}, "relatório.applications[0].id inválido"),
            (1, ("applications", 0, "architectures"), "x86_64", "arquiteturas inválidas no relatório"),
            (
                1, ("applications", 0, "verification_available"),
                [], "verification_available deve ser um objeto",
            ),
            (1, ("pending",), [[]], "relatório.pending[0] deve ser um objeto"),
        ]
        for index, field, invalid, diagnostic in cases:
            with self.subTest(field=field, index=index), tempfile.TemporaryDirectory() as directory:
                inputs = list(originals)
                data = json.loads(inputs[index].read_text())
                parent = data
                for segment in field[:-1]:
                    parent = parent[segment]
                parent[field[-1]] = invalid
                path = Path(directory) / "malformed.json"
                path.write_text(json.dumps(data), encoding="utf-8")
                inputs[index] = path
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
