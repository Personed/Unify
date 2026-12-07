"""Behavioral checks for project bookkeeping; no network or package operations."""
from __future__ import annotations

import copy
import importlib.util
from pathlib import Path
import sys
import unittest


SCRIPT = Path(__file__).resolve().parents[2] / "scripts" / "project.py"
SPEC = importlib.util.spec_from_file_location("unify_project_under_test", SCRIPT)
if SPEC is None or SPEC.loader is None:
    raise RuntimeError(f"Cannot load {SCRIPT}")
project = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = project
SPEC.loader.exec_module(project)

COMMIT = "a" * 40
ARTIFACT = "b" * 64
DOWNSTREAM_COMMIT = "c" * 40
ISO = "d" * 64
REPOSITORY = "example/Unify"


def task(number, dependencies=(), gates=(), profile="v1", priority="P0"):
    return {
        "id": f"UNI-{number:03}",
        "phase": "M0",
        "priority": priority,
        "title": f"Verificar contrato {number}",
        "description": "Executar uma fatia verificável do contrato.",
        "dependencyIds": list(dependencies),
        "acceptance": ["O comportamento foi observado no ambiente declarado."],
        "evidenceRequired": ["Resultado revisado vinculado ao commit."],
        "initialStatus": "todo",
        "area": "testing",
        "gateIds": list(gates),
        "requiredFor": [profile],
        "requirementIds": ["UR-001"],
        "externalDependencies": [],
    }


def fixture(profile="v1"):
    gate = "UG-08" if profile == "linkos" else "UG-01"
    tasks = [
        task(1, profile=profile),
        task(2, ["UNI-001"], profile=profile),
        task(3, ["UNI-002"], [gate], profile=profile),
    ]
    config = {
        "schemaVersion": 1,
        "repository": REPOSITORY,
        "baselineCommit": COMMIT,
        "requirements": [{"id": "UR-001", "title": "Contrato de teste"}],
        "milestones": [{"id": "M0", "title": "Fundação", "description": "Contrato mínimo."}],
        "gates": [{
            "id": gate,
            "title": "Contrato comprovado",
            "taskIds": ["UNI-003"],
            "requiresArtifact": True,
            "requiresLinkOsArtifact": profile == "linkos",
        }],
        "profiles": [{"id": profile, "title": "Perfil de teste", "gateIds": [gate]}],
    }
    evidence = {
        "schemaVersion": 1,
        "candidates": {profile: None},
        "taskEvidence": {},
        "gateEvidence": {profile: {}},
    }
    bindings = {"schemaVersion": 1, "repository": REPOSITORY, "issues": {}}
    return config, tasks, evidence, bindings


def proof():
    return {
        "status": "passed",
        "summary": "Contrato observado e revisado.",
        "environment": "VM descartável de teste",
        "reviewer": "fixture-reviewer",
        "commands": ["procedimento de teste documentado"],
        "commit": COMMIT,
        "validatedAt": "2026-12-03T12:00:00Z",
        "reviewedAt": "2026-12-03T12:30:00Z",
        "links": ["https://example.test/evidence/result"],
    }


def issue(number, *, state="closed", labels=None, reason="completed"):
    return {
        "number": number,
        "html_url": f"https://github.com/{REPOSITORY}/issues/{number}",
        "title": f"[UNI-{number:03}] Contrato",
        "body": f"<!-- unify-task: UNI-{number:03} -->\n\nRelato preservado.",
        "state": state,
        "state_reason": reason if state == "closed" else None,
        "labels": labels if labels is not None else [],
    }


def qualify(config, tasks, evidence):
    profile = config["profiles"][0]["id"]
    gate = config["gates"][0]["id"]
    candidate = {
        "commit": COMMIT,
        "artifactSha256": ARTIFACT,
        "artifactUrl": "https://example.test/releases/unify.pkg.tar.zst",
    }
    if profile == "linkos":
        candidate.update(linkOsCommit=DOWNSTREAM_COMMIT, isoSha256=ISO)
    evidence["candidates"][profile] = candidate
    evidence["taskEvidence"] = {entry["id"]: proof() for entry in tasks}
    record = proof()
    record["artifactSha256"] = ARTIFACT
    if profile == "linkos":
        record.update(linkOsCommit=DOWNSTREAM_COMMIT, isoSha256=ISO)
    evidence["gateEvidence"][profile][gate] = record


class EvidenceValidationTests(unittest.TestCase):
    def test_reports_invalid_evidence_objects(self):
        config, tasks, evidence, bindings = fixture()
        evidence["candidates"]["v1"] = []
        evidence["taskEvidence"]["UNI-001"] = None
        evidence["gateEvidence"]["v1"] = []

        with self.assertRaises(ValueError) as error:
            project.validate(config, tasks, evidence, bindings)

        for field in ("candidates.v1", "taskEvidence.UNI-001", "gateEvidence.v1"):
            self.assertIn(f"O campo {field} deve ser um objeto JSON.", str(error.exception))

    def test_reports_hash_fields_with_incorrect_json_types(self):
        config, tasks, evidence, bindings = fixture("linkos")
        qualify(config, tasks, evidence)
        evidence["candidates"]["linkos"].update(commit=None, artifactSha256=7)
        evidence["taskEvidence"]["UNI-001"]["commit"] = None
        evidence["gateEvidence"]["linkos"]["UG-08"]["isoSha256"] = []

        with self.assertRaises(ValueError) as error:
            project.validate(config, tasks, evidence, bindings)

        self.assertIn("linkos: commit candidato inválido", str(error.exception))
        self.assertIn("linkos: hash candidato inválido", str(error.exception))
        self.assertIn("UNI-001: commit inválido", str(error.exception))
        self.assertIn("UG-08: falta hash ISO", str(error.exception))

    def test_reports_malformed_evidence_links(self):
        for url in (
            "https://[invalid/evidence",
            "https://example.test:70000/evidence",
            "https://example.test:abc/evidence",
            "https://example.test/evidence link",
            "https://@example.test/evidence",
        ):
            with self.subTest(url=url):
                config, tasks, evidence, bindings = fixture()
                record = proof()
                record["links"] = [url]
                evidence["taskEvidence"]["UNI-001"] = record
                with self.assertRaisesRegex(ValueError, "UNI-001: links de evidência inválidos"):
                    project.validate(config, tasks, evidence, bindings)


class FakeGitHub:
    """Stateful API double that rejects unexpected mutations and never uses HTTP."""

    def __init__(self, issues=()):
        self.issues = copy.deepcopy(list(issues))
        self.labels = []
        self.milestones = []
        self.writes = []

    def pages(self, path):
        collections = {
            "/issues?state=all": self.issues,
            "/labels": self.labels,
            "/milestones?state=all": self.milestones,
        }
        if path not in collections:
            raise AssertionError(f"Unexpected collection: {path}")
        return copy.deepcopy(collections[path])

    def request(self, method, path, payload=None):
        if method != "POST" or path not in {"/labels", "/milestones", "/issues"}:
            raise AssertionError(f"Unexpected mutation: {method} {path}")
        self.writes.append((method, path, copy.deepcopy(payload)))
        created = copy.deepcopy(payload)
        if path == "/labels":
            self.labels.append(created)
        elif path == "/milestones":
            created["number"] = len(self.milestones) + 1
            self.milestones.append(created)
        else:
            created["number"] = max((item["number"] for item in self.issues), default=0) + 1
            created["html_url"] = f"https://github.com/{REPOSITORY}/issues/{created['number']}"
            created["state"] = "open"
            created["state_reason"] = None
            self.issues.append(created)
        return copy.deepcopy(created)


class ValidationTests(unittest.TestCase):
    def setUp(self):
        self.config, self.tasks, self.evidence, self.bindings = fixture()
        project.validate(self.config, self.tasks, self.evidence, self.bindings)

    def test_rejects_unknown_dependency(self):
        self.tasks[1]["dependencyIds"] = ["UNI-999"]
        with self.assertRaises(ValueError):
            project.validate(self.config, self.tasks, self.evidence, self.bindings)

    def test_rejects_incomplete_issue_maps(self):
        for bindings in (None, {}, {"schemaVersion": 1, "repository": REPOSITORY}):
            with self.subTest(bindings=bindings), self.assertRaisesRegex(ValueError, "Mapa de issues"):
                project.validate(self.config, self.tasks, self.evidence, bindings)

    def test_rejects_a_boolean_issue_number(self):
        self.bindings["issues"]["UNI-001"] = {
            "number": True, "url": f"https://github.com/{REPOSITORY}/issues/True",
        }
        with self.assertRaisesRegex(ValueError, "número de issue inválido"):
            project.validate(self.config, self.tasks, self.evidence, self.bindings)

    def test_reports_malformed_issue_bindings_without_crashing(self):
        for entry, message in (
            (None, "vínculo de issue inválido"),
            ({"number": [1]}, "número de issue inválido"),
        ):
            self.bindings["issues"]["UNI-001"] = entry
            with self.subTest(entry=entry), self.assertRaisesRegex(ValueError, message):
                project.validate(self.config, self.tasks, self.evidence, self.bindings)

    def test_rejects_dependency_cycle(self):
        self.tasks[0]["dependencyIds"] = ["UNI-003"]
        with self.assertRaises(ValueError):
            project.validate(self.config, self.tasks, self.evidence, self.bindings)

    def test_rejects_passed_gate_without_candidate(self):
        qualify(self.config, self.tasks, self.evidence)
        self.evidence["candidates"]["v1"] = None
        with self.assertRaises(ValueError):
            project.validate(self.config, self.tasks, self.evidence, self.bindings)

    def test_rejects_mismatched_commit_or_artifact(self):
        qualify(self.config, self.tasks, self.evidence)
        project.validate(self.config, self.tasks, self.evidence, self.bindings)
        for field, different in (("commit", "e" * 40), ("artifactSha256", "f" * 64)):
            with self.subTest(field=field):
                changed = copy.deepcopy(self.evidence)
                changed["gateEvidence"]["v1"]["UG-01"][field] = different
                with self.assertRaises(ValueError):
                    project.validate(self.config, self.tasks, changed, self.bindings)
                result = project.readiness(self.config, self.tasks, changed, [issue(n) for n in (1, 2, 3)])
                self.assertFalse(result["v1"]["ready"])

    def test_linkos_requires_exact_downstream_commit_and_iso(self):
        config, tasks, evidence, bindings = fixture("linkos")
        qualify(config, tasks, evidence)
        project.validate(config, tasks, evidence, bindings)
        issues = [issue(n) for n in (1, 2, 3)]
        self.assertTrue(project.readiness(config, tasks, evidence, issues)["linkos"]["ready"])
        for field, different in (("linkOsCommit", "e" * 40), ("isoSha256", "f" * 64)):
            with self.subTest(field=field):
                changed = copy.deepcopy(evidence)
                changed["gateEvidence"]["linkos"]["UG-08"][field] = different
                with self.assertRaises(ValueError):
                    project.validate(config, tasks, changed, bindings)
                self.assertFalse(project.readiness(config, tasks, changed, issues)["linkos"]["ready"])

    def test_linkos_cannot_disable_required_composition_evidence(self):
        config, tasks, evidence, bindings = fixture("linkos")
        qualify(config, tasks, evidence)
        evidence["gateEvidence"]["linkos"]["UG-08"]["isoSha256"] = "f" * 64
        flag = "requiresLinkOsArtifact"

        del config["gates"][0][flag]
        with self.assertRaisesRegex(ValueError, f"UG-08: {flag}"):
            project.validate(config, tasks, evidence, bindings)

        config["gates"][0][flag] = False
        with self.assertRaisesRegex(ValueError, f"UG-08: {flag}"):
            project.validate(config, tasks, evidence, bindings)

    def test_other_gates_require_a_boolean_composition_flag(self):
        self.config["gates"][0]["requiresLinkOsArtifact"] = "false"
        with self.assertRaisesRegex(ValueError, "UG-01: requiresLinkOsArtifact"):
            project.validate(self.config, self.tasks, self.evidence, self.bindings)

    def test_checks_composition_for_any_gate_that_requires_it(self):
        qualify(self.config, self.tasks, self.evidence)
        self.config["gates"][0]["requiresLinkOsArtifact"] = True
        self.evidence["candidates"]["v1"].update(linkOsCommit=DOWNSTREAM_COMMIT, isoSha256=ISO)
        with self.assertRaisesRegex(ValueError, "UG-01: falta commit Link-OS"):
            project.validate(self.config, self.tasks, self.evidence, self.bindings)
        self.evidence["gateEvidence"]["v1"]["UG-01"].update(linkOsCommit=DOWNSTREAM_COMMIT, isoSha256=ISO)
        project.validate(self.config, self.tasks, self.evidence, self.bindings)


class ReadinessTests(unittest.TestCase):
    def setUp(self):
        self.config, self.tasks, self.evidence, self.bindings = fixture()
        self.issues = [issue(n) for n in (1, 2, 3)]

    def result(self):
        return project.readiness(self.config, self.tasks, self.evidence, self.issues)["v1"]

    def test_closed_issues_alone_do_not_approve_gate(self):
        result = self.result()
        self.assertFalse(result["ready"])
        self.assertEqual(result["passed"], 0)

    def test_task_evidence_does_not_replace_candidate_gate_review(self):
        qualify(self.config, self.tasks, self.evidence)
        self.evidence["gateEvidence"]["v1"] = {}
        self.assertFalse(self.result()["ready"])

    def test_review_requires_every_transitive_dependency_proven(self):
        qualify(self.config, self.tasks, self.evidence)
        for key in ("UNI-001", "UNI-002", "UNI-003"):
            with self.subTest(unproven=key):
                changed = copy.deepcopy(self.evidence)
                del changed["taskEvidence"][key]
                result = project.readiness(self.config, self.tasks, changed, self.issues)
                self.assertFalse(result["v1"]["ready"])

    def test_open_dependency_prevents_approval_despite_passed_evidence(self):
        qualify(self.config, self.tasks, self.evidence)
        self.issues[0] = issue(1, state="open")
        self.assertFalse(self.result()["ready"])

    def test_closed_not_planned_is_not_completed(self):
        qualify(self.config, self.tasks, self.evidence)
        self.issues[0] = issue(1, reason="not_planned")
        self.assertFalse(self.result()["ready"])

    def test_passes_with_complete_dependencies_and_exact_candidate(self):
        qualify(self.config, self.tasks, self.evidence)
        project.validate(self.config, self.tasks, self.evidence, self.bindings)
        result = self.result()
        self.assertTrue(result["ready"])
        self.assertEqual((result["passed"], result["total"]), (1, 1))


class SyncTests(unittest.TestCase):
    def setUp(self):
        self.config, self.tasks, self.evidence, self.bindings = fixture()

    def test_dry_run_proposes_changes_without_writing(self):
        api = FakeGitHub()
        actions, mapping = project.sync(api, self.config, self.tasks)
        self.assertTrue(actions)
        self.assertEqual(api.writes, [])
        self.assertEqual(api.issues, [])
        self.assertEqual(mapping["issues"], {})
        self.assertEqual(sum(action["path"] == "/issues" for action in actions), len(self.tasks))

    def test_rerun_is_idempotent_and_preserves_existing_user_changes(self):
        api = FakeGitHub()
        first_actions, first_mapping = project.sync(api, self.config, self.tasks, apply=True)
        self.assertTrue(first_actions)
        self.assertEqual(len(api.issues), len(self.tasks))
        self.assertEqual(set(first_mapping["issues"]), {item["id"] for item in self.tasks})

        api.issues[0]["body"] += "\n\nDecisão manual e evidências do mantenedor."
        api.issues[0]["title"] = "Título refinado pelo mantenedor"
        api.issues[0]["state"] = "closed"
        api.issues[0]["state_reason"] = "completed"
        api.issues[0]["labels"] = [{"name": "status:done"}, {"name": "custom:retained"}]
        api.issues[1]["labels"] = ["status:blocked", "custom:retained"]
        api.labels[0]["description"] = "Descrição ajustada manualmente"
        api.milestones[0]["description"] = "Notas manuais preservadas"
        before = copy.deepcopy((api.issues, api.labels, api.milestones))
        api.writes.clear()

        second_actions, second_mapping = project.sync(api, self.config, self.tasks, apply=True)
        self.assertEqual(second_actions, [])
        self.assertEqual(api.writes, [])
        self.assertEqual(second_mapping, first_mapping)
        self.assertEqual((api.issues, api.labels, api.milestones), before)

    def test_duplicate_task_markers_abort_before_any_write(self):
        duplicate = issue(9)
        duplicate["body"] = "<!-- unify-task: UNI-001 -->\nDuplicada."
        api = FakeGitHub([issue(1), duplicate])
        with self.assertRaises(ValueError):
            project.sync(api, self.config, self.tasks, apply=True)
        self.assertEqual(api.writes, [])

    def test_pull_requests_do_not_compete_with_issue_markers(self):
        pull = issue(9)
        pull["body"] = "<!-- unify-task: UNI-001 -->\nReferência na PR."
        pull["pull_request"] = {"url": "https://api.github.com/repos/example/Unify/pulls/9"}
        mapped = project.mapped_issues([issue(1), pull])
        self.assertEqual(list(mapped), ["UNI-001"])
        self.assertEqual(mapped["UNI-001"]["number"], 1)


class NextTaskTests(unittest.TestCase):
    def test_skips_blocked_active_review_missing_issues_and_unproven_dependencies(self):
        tasks = [
            task(1),
            task(2, ["UNI-001"], priority="P1"),
            task(3, ["UNI-001"]),
            task(4, ["UNI-001"]),
            task(5, ["UNI-001"]),
            task(6, ["UNI-007"]),
            task(7),
            task(8, priority="P0"),
            task(9),
        ]
        issues = [
            issue(1),
            issue(2, state="open", labels=["status:todo"]),
            issue(3, state="open", labels=[{"name": "status:blocked"}]),
            issue(4, state="open", labels=["status:in-progress"]),
            issue(5, state="open", labels=[{"name": "status:review"}]),
            issue(6, state="open"),
            issue(7),
            issue(8, state="open"),
        ]
        evidence = {"taskEvidence": {"UNI-001": proof()}}
        result = project.next_tasks(tasks, evidence, issues)
        self.assertEqual([item["id"] for item in result], ["UNI-008", "UNI-002"])

    def test_unproven_transitive_dependency_does_not_unlock_followup(self):
        _, tasks, evidence, _ = fixture()
        evidence["taskEvidence"]["UNI-002"] = proof()
        issues = [issue(1), issue(2), issue(3, state="open")]
        self.assertEqual(project.next_tasks(tasks, evidence, issues), [])

    def test_closed_not_planned_dependency_does_not_unlock_followup(self):
        tasks = [task(1), task(2, ["UNI-001"])]
        evidence = {"taskEvidence": {"UNI-001": proof()}}
        issues = [issue(1, reason="not_planned"), issue(2, state="open")]
        self.assertEqual(project.next_tasks(tasks, evidence, issues), [])


if __name__ == "__main__":
    unittest.main()
