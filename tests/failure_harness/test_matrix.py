import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class FailureMatrixTests(unittest.TestCase):
    def test_matrix_scenarios_match_harness_and_provider_tasks_exist(self):
        matrix = json.loads((ROOT / "project/failure_matrix.json").read_text(encoding="utf-8"))
        tasks = json.loads((ROOT / "project/tasks.json").read_text(encoding="utf-8"))["tasks"]
        task_ids = {task["id"] for task in tasks}
        expected = {
            "external_lock",
            "network_interruption",
            "disk_full",
            "stale_plan",
            "authorization_denied",
            "restart",
            "cancellation_phase",
        }
        self.assertEqual(set(matrix["scenarios"]), expected)
        self.assertIn("não aprova provider", matrix["purpose"])
        for task_id, entry in matrix["providerExecutionMatrix"].items():
            self.assertIn(task_id, task_ids)
            self.assertTrue(entry["requiredScenarios"])
            unknown = set(entry["requiredScenarios"]) - expected
            self.assertFalse(unknown, f"{task_id}: cenários desconhecidos {unknown}")
            self.assertRegex(entry["environment"].lower(), r"real|reais")

    def test_fixture_runner_reports_passed_artifact_without_provider_approval(self):
        import subprocess
        import sys

        output = subprocess.check_output(
            [sys.executable, str(ROOT / "tests/failure_harness/run_fixture.py"), "uni018-fixture"],
            text=True,
        )
        report = json.loads(output)
        self.assertEqual(report["result"], "passed")
        self.assertEqual(len(report["artifact"]["sha256"]), 64)
        self.assertTrue(report["userDataPreserved"])
        self.assertIn("não aprova provider", report["note"])
        self.assertEqual(report["scenarios"]["cancellation_phase"]["transaction_before_provider_start"], "rejected")

    def test_harness_completion_is_not_provider_approval(self):
        matrix = json.loads((ROOT / "project/failure_matrix.json").read_text(encoding="utf-8"))
        self.assertIn("artefato/candidato", matrix["completionRule"])
        self.assertIn("execução real", matrix["completionRule"])


if __name__ == "__main__":
    unittest.main()
