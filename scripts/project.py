#!/usr/bin/env python3
"""Unify project bookkeeping. Standard library; never manages installed applications."""
from __future__ import annotations

import argparse
import datetime as dt
import json
import os
from pathlib import Path
import re
import sys
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode, urlparse
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1]
TASK_ID = re.compile(r"UNI-\d{3}")
MARKER = re.compile(r"<!--\s*unify-task:\s*(UNI-\d{3})\s*-->")
SHA = re.compile(r"[0-9a-f]{40}")
DIGEST = re.compile(r"[0-9a-f]{64}")


def load(root=ROOT):
    def read(name):
        return json.loads((root / "project" / name).read_text(encoding="utf-8"))
    return read("config.json"), read("tasks.json")["tasks"], read("evidence.json"), read("issues.json")


def https(value):
    if not isinstance(value, str) or any(char.isspace() for char in value):
        return False
    try:
        url = urlparse(value)
        port = url.port
    except ValueError:
        return False
    if port == 0:
        return False
    return url.scheme == "https" and bool(url.hostname) and url.username is None and url.password is None


def iso_date(value):
    try:
        return bool(dt.datetime.fromisoformat(value.replace("Z", "+00:00")).tzinfo)
    except (AttributeError, TypeError, ValueError):
        return False


def valid_hash(pattern, value):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def validate(config, tasks, evidence, bindings):
    if not isinstance(evidence, dict):
        raise ValueError("O arquivo de evidências deve conter um objeto JSON.")
    errors = []
    def require(condition, message):
        if not condition:
            errors.append(message)

    def evidence_object(value, field):
        if isinstance(value, dict):
            return value
        errors.append(f"O campo {field} deve ser um objeto JSON.")
        return None
    require(config.get("schemaVersion") == 1, "config: schemaVersion deve ser 1.")
    require(evidence.get("schemaVersion") == 1, "evidence: schemaVersion deve ser 1.")
    require(bool(re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", config.get("repository", ""))), "Repositório inválido.")
    ids = [task["id"] for task in tasks]
    by_id = {task["id"]: task for task in tasks}
    require(len(ids) == len(set(ids)), "IDs de tarefas duplicados.")
    phases = {item["id"] for item in config["milestones"]}
    gates_by_id = {item["id"]: item for item in config["gates"]}
    gate_ids = set(gates_by_id)
    profile_ids = {item["id"] for item in config["profiles"]}
    requirements = {item["id"] for item in config.get("requirements", [])}
    require(bool(requirements) and len(requirements) == len(config.get("requirements", [])), "Requisitos ausentes ou duplicados.")
    require(len(phases) == len(config["milestones"]), "Marcos duplicados.")
    require(len(gate_ids) == len(config["gates"]), "Gates duplicados.")
    require(len(profile_ids) == len(config["profiles"]), "Perfis duplicados.")
    for task in tasks:
        key = task["id"]
        require(bool(TASK_ID.fullmatch(key)), f"{key}: ID inválido.")
        require(task["phase"] in phases, f"{key}: marco desconhecido.")
        require(task["priority"] in {"P0", "P1", "P2"}, f"{key}: prioridade inválida.")
        require(task.get("initialStatus") in {"todo", "blocked"}, f"{key}: estado inicial inválido.")
        require(bool(task.get("acceptance")) and bool(task.get("evidenceRequired")), f"{key}: faltam aceite/evidências.")
        require(bool(task.get("requirementIds")), f"{key}: faltam requisitos.")
        require(all(re.fullmatch(r"UR-\d{3}", value) for value in task.get("requirementIds", [])), f"{key}: requisito inválido.")
        require(set(task.get("requirementIds", [])).issubset(requirements), f"{key}: requisito desconhecido.")
        for dep in task.get("dependencyIds", []):
            require(dep in by_id and dep != key, f"{key}: dependência inválida {dep}.")
        require(set(task.get("gateIds", [])).issubset(gate_ids), f"{key}: gate desconhecido.")
        require(set(task.get("requiredFor", [])).issubset(profile_ids), f"{key}: perfil desconhecido.")
        for dep in task.get("externalDependencies", []):
            require(https(dep.get("url")) and bool(dep.get("reason")), f"{key}: dependência externa inválida.")
        if task.get("initialStatus") == "blocked":
            require(bool(task.get("blockedReason")), f"{key}: bloqueio sem motivo.")
    visited, active = set(), set()
    def visit(key):
        if key in active:
            errors.append(f"Ciclo de dependências em {key}.")
            return
        if key in visited or key not in by_id:
            return
        active.add(key)
        for dep in by_id[key].get("dependencyIds", []):
            visit(dep)
        active.remove(key)
        visited.add(key)
    for key in ids:
        visit(key)
    for gate in config["gates"]:
        requires_linkos_artifact = gate.get("requiresLinkOsArtifact")
        if gate["id"] == "UG-08":
            require(requires_linkos_artifact is True, "UG-08: requiresLinkOsArtifact deve ser true.")
        else:
            require(isinstance(requires_linkos_artifact, bool), f"{gate['id']}: requiresLinkOsArtifact deve ser booleano.")
        require(bool(gate.get("taskIds")), f"{gate['id']}: gate sem tarefas.")
        for key in gate.get("taskIds", []):
            require(key in by_id, f"{gate['id']}: tarefa desconhecida {key}.")
            if key in by_id:
                require(gate["id"] in by_id[key].get("gateIds", []), f"{gate['id']}/{key}: vínculo não recíproco.")
    for task in tasks:
        for key in task.get("gateIds", []):
            gate = next((g for g in config["gates"] if g["id"] == key), {})
            require(task["id"] in gate.get("taskIds", []), f"{task['id']}/{key}: vínculo não recíproco.")
    for profile in config["profiles"]:
        require(bool(profile.get("gateIds")), f"{profile['id']}: perfil sem gates.")
        require(set(profile["gateIds"]).issubset(gate_ids), f"{profile['id']}: gate desconhecido.")
    require(requirements.issubset({req for task in tasks for req in task.get("requirementIds", [])}), "Requisito sem tarefa correspondente.")
    def record_check(key, record):
        require(record.get("status") in {"pending", "passed", "failed"}, f"{key}: estado de evidência inválido.")
        if record.get("status") != "passed":
            return
        for field in ("summary", "environment", "reviewer", "commands"):
            require(bool(record.get(field)), f"{key}: aprovação sem {field}.")
        require(valid_hash(SHA, record.get("commit")), f"{key}: commit inválido.")
        require(iso_date(record.get("validatedAt")), f"{key}: data inválida/sem fuso.")
        require(iso_date(record.get("reviewedAt")), f"{key}: revisão sem data/fuso.")
        require(isinstance(record.get("links"), list) and bool(record["links"]) and all(https(url) for url in record["links"]), f"{key}: links de evidência inválidos.")
    task_evidence = evidence_object(evidence.get("taskEvidence", {}), "taskEvidence") or {}
    candidates = evidence_object(evidence.get("candidates", {}), "candidates") or {}
    gate_evidence = evidence_object(evidence.get("gateEvidence", {}), "gateEvidence") or {}
    for key, value in task_evidence.items():
        require(key in by_id, f"Evidência de tarefa desconhecida: {key}.")
        record = evidence_object(value, f"taskEvidence.{key}")
        if record is not None:
            record_check(key, record)
    require(set(candidates).issubset(profile_ids), "Candidata de perfil desconhecido.")
    require(set(gate_evidence).issubset(profile_ids), "Evidências de perfil desconhecido.")
    for profile in config["profiles"]:
        pid = profile["id"]
        candidate = candidates.get(pid)
        if candidate is not None:
            candidate = evidence_object(candidate, f"candidates.{pid}")
        requires_composition = pid == "linkos" or any(
            gates_by_id.get(key, {}).get("requiresLinkOsArtifact") for key in profile["gateIds"]
        )
        if candidate:
            require(valid_hash(SHA, candidate.get("commit")), f"{pid}: commit candidato inválido.")
            require(valid_hash(DIGEST, candidate.get("artifactSha256")), f"{pid}: hash candidato inválido.")
            require(https(candidate.get("artifactUrl")), f"{pid}: URL do artefato inválida.")
            if requires_composition:
                require(valid_hash(SHA, candidate.get("linkOsCommit")), f"{pid}: commit downstream inválido.")
                require(valid_hash(DIGEST, candidate.get("isoSha256")), f"{pid}: hash ISO inválido.")
        records = evidence_object(gate_evidence.get(pid, {}), f"gateEvidence.{pid}") or {}
        for key, value in records.items():
            require(key in profile["gateIds"], f"{pid}: evidência de gate fora do perfil: {key}.")
            record = evidence_object(value, f"gateEvidence.{pid}.{key}")
            if record is None:
                continue
            record_check(f"{pid}/{key}", record)
            if record.get("status") == "passed":
                require(bool(candidate), f"{pid}/{key}: aprovação sem candidata.")
                require(valid_hash(DIGEST, record.get("artifactSha256")), f"{pid}/{key}: hash de artefato inválido.")
                if candidate:
                    require(record.get("commit") == candidate.get("commit"), f"{pid}/{key}: commit diverge da candidata.")
                    require(record.get("artifactSha256") == candidate.get("artifactSha256"), f"{pid}/{key}: artefato diverge da candidata.")
                if gates_by_id.get(key, {}).get("requiresLinkOsArtifact"):
                    require(valid_hash(SHA, record.get("linkOsCommit")), f"{key}: falta commit Link-OS.")
                    require(valid_hash(DIGEST, record.get("isoSha256")), f"{key}: falta hash ISO.")
                    if candidate:
                        require(record.get("linkOsCommit") == candidate.get("linkOsCommit") and record.get("isoSha256") == candidate.get("isoSha256"), f"{key}: composição diverge da candidata.")
    if not isinstance(bindings, dict):
        raise ValueError("Mapa de issues incompatível.")
    require(bindings.get("schemaVersion") == 1 and bindings.get("repository") == config["repository"], "Mapa de issues incompatível.")
    issue_bindings = bindings.get("issues")
    if not isinstance(issue_bindings, dict):
        errors.append("Mapa de issues sem a seção de vínculos.")
        issue_bindings = {}
    numbers = []
    for key, entry in issue_bindings.items():
        require(key in by_id, f"Mapa de issue desconhecida: {key}.")
        if not isinstance(entry, dict):
            errors.append(f"{key}: vínculo de issue inválido.")
            continue
        number = entry.get("number")
        if type(number) is not int or number <= 0:
            errors.append(f"{key}: número de issue inválido.")
            continue
        require(entry.get("url") == f"https://github.com/{config['repository']}/issues/{number}", f"{key}: URL de issue inconsistente.")
        numbers.append(number)
    require(len(numbers) == len(set(numbers)), "Uma issue foi atribuída a múltiplas tarefas.")
    if errors:
        raise ValueError("\n".join(errors))


class GitHub:
    def __init__(self, repository, token=None):
        self.repository, self.token = repository, token
    def request(self, method, path, payload=None):
        headers = {"Accept": "application/vnd.github+json", "User-Agent": "unify-development-flow", "X-GitHub-Api-Version": "2022-11-28"}
        if self.token:
            headers["Authorization"] = f"Bearer {self.token}"
        data = None if payload is None else json.dumps(payload).encode()
        if data is not None:
            headers["Content-Type"] = "application/json"
        req = Request("https://api.github.com/repos/" + self.repository + path, data=data, headers=headers, method=method)
        try:
            with urlopen(req, timeout=30) as response:
                return json.loads(response.read())
        except HTTPError as error:
            raise RuntimeError(f"GitHub {method} {path}: HTTP {error.code}; verificar acesso/política e permissões.") from None
        except URLError as error:
            raise RuntimeError(f"GitHub indisponível: {error.reason}") from None
    def pages(self, path):
        items = []
        separator = "&" if "?" in path else "?"
        for page in range(1, 101):
            data = self.request("GET", f"{path}{separator}per_page=100&page={page}")
            if not isinstance(data, list):
                raise RuntimeError("Resposta de coleção GitHub inválida.")
            items.extend(data)
            if len(data) < 100:
                return items
        raise RuntimeError("Paginação incompleta; interrompido sem usar dados parciais.")


def mapped_issues(issues):
    mapped = {}
    for issue in issues:
        if "pull_request" in issue:
            continue
        match = MARKER.search(issue.get("body") or "")
        if not match:
            continue
        key = match.group(1)
        if key in mapped:
            raise ValueError(f"Issues duplicadas para {key}; resolver antes de sincronizar.")
        mapped[key] = issue
    return mapped


def names(issue):
    return {label if isinstance(label, str) else label["name"] for label in issue.get("labels", [])}


def task_url(task, config, bindings):
    entry = bindings.get("issues", {}).get(task["id"])
    return entry["url"] if entry else f"https://github.com/{config['repository']}/issues?{urlencode({'q': task['id']})}"


def issue_body(task, config):
    base = f"https://github.com/{config['repository']}"
    criteria = "\n".join("- [ ] " + item for item in task["acceptance"])
    proof = "\n".join("- " + item for item in task["evidenceRequired"])
    deps = "\n".join(f"- [{key}]({base}/issues?{urlencode({'q': key})})" for key in task["dependencyIds"]) or "Sem dependências internas."
    external = "\n".join(f"- [{entry['reason']}]({entry['url']})" for entry in task.get("externalDependencies", []))
    refs = "\n".join(f"- {url}" for url in task.get("relatedIssues", []))
    blocked = "\n\n## Bloqueio inicial\n\n" + task["blockedReason"] if task.get("blockedReason") else ""
    return (
        f"<!-- unify-task: {task['id']} -->\n\n## Objetivo\n\n{task['description']}\n\n"
        f"## Critérios de aceite\n\n{criteria}\n\n## Evidências necessárias\n\n{proof}\n\n"
        f"## Dependências\n\n{deps}\n" + (f"\nDependências externas:\n\n{external}\n" if external else "") +
        (f"\nReferências de integração:\n\n{refs}\n" if refs else "") +
        f"\n## Acompanhamento\n\n"
        f"- Marco: **{task['phase']}** · Prioridade: **{task['priority']}** · Área: **{task['area']}**\n"
        f"- Requisitos: {', '.join(task['requirementIds'])}\n"
        f"- Gates: {', '.join(task['gateIds']) or 'Fundação do fluxo; não aprova runtime.'}\n"
        f"- Perfis: {', '.join(task['requiredFor']) or 'Fundação de desenvolvimento.'}\n"
        f"- [Catálogo]({base}/blob/main/project/tasks.json) · [Fluxo]({base}/blob/main/docs/DEVELOPMENT_FLOW.md)\n"
        f"- [Evidências]({base}/blob/main/project/evidence.json) · [Prompt Codex]({base}/blob/main/docs/CODEX_PROMPT.md)\n\n"
        "Antes de implementar, inspecione a revisão atual e o que já está pronto. Não refaça código existente. "
        "Fechar a issue registra a entrega; a aprovação de um gate exige evidência revisada da candidata exata. "
        "Use status:in-progress, status:review ou status:blocked, preservando o histórico. "
        "Testes que alteram instalações devem ocorrer somente em ambientes descartáveis. "
        "Não publique segredos nem dados pessoais nos logs." + blocked + "\n"
    )


def desired_labels(config, tasks):
    labels = {
        "status:todo": ("d9e2ec", "Ainda não iniciada."),
        "status:in-progress": ("0969da", "Implementação em andamento."),
        "status:review": ("8250df", "Entrega aguardando revisão de evidências."),
        "status:blocked": ("b60205", "Impedimento documentado."),
        "status:done": ("1a7f37", "Entrega concluída; gates têm avaliação separada."),
        "priority:P0": ("b60205", "Caminho crítico ou requisito essencial."),
        "priority:P1": ("d93f0b", "Entrega importante do escopo."),
        "priority:P2": ("fbca04", "Qualificação ou evolução posterior na ordem."),
    }
    for area in {task["area"] for task in tasks}:
        labels["area:" + area] = ("0e8a16", "Área " + area + ".")
    for profile in config["profiles"]:
        labels["profile:" + profile["id"]] = ("5319e7", profile["title"])
    return labels


def sync(api, config, tasks, apply=False):
    existing = mapped_issues(api.pages("/issues?state=all"))
    labels = {entry["name"]: entry for entry in api.pages("/labels")}
    milestones = {entry["title"]: entry for entry in api.pages("/milestones?state=all")}
    actions, bindings = [], {}
    def mutate(method, path, payload):
        actions.append({"method": method, "path": path, "payload": payload})
        return api.request(method, path, payload) if apply else None
    for name, (color, description) in sorted(desired_labels(config, tasks).items()):
        if name not in labels:
            mutate("POST", "/labels", {"name": name, "color": color, "description": description})
    phase_numbers = {}
    for phase in config["milestones"]:
        title = f"{phase['id']} — {phase['title']}"
        if title not in milestones:
            new = mutate("POST", "/milestones", {"title": title, "description": phase["description"]})
            phase_numbers[phase["id"]] = new["number"] if new else None
        else:
            phase_numbers[phase["id"]] = milestones[title]["number"]
    for task in tasks:
        key = task["id"]
        if key in existing:
            issue = existing[key]
        else:
            payload = {"title": f"[{key}] {task['title']}", "body": issue_body(task, config),
                       "labels": ["priority:" + task["priority"], "area:" + task["area"], "status:" + task["initialStatus"]] +
                                 ["profile:" + profile for profile in task["requiredFor"]]}
            if phase_numbers[task["phase"]] is not None:
                payload["milestone"] = phase_numbers[task["phase"]]
            issue = mutate("POST", "/issues", payload)
        if issue:
            bindings[key] = {"number": issue["number"], "url": issue["html_url"]}
    return actions, {"schemaVersion": 1, "repository": config["repository"], "issues": bindings}


def completed(issue):
    return bool(issue and issue.get("state") == "closed" and issue.get("state_reason", "completed") in {None, "completed"})


def readiness(config, tasks, evidence, issues):
    mapped = mapped_issues(issues)
    task_passed = {task["id"]: completed(mapped.get(task["id"])) and
                   evidence.get("taskEvidence", {}).get(task["id"], {}).get("status") == "passed" for task in tasks}
    # A review must cover its prerequisites as well; do not let an isolated issue bypass them.
    by_id = {task["id"]: task for task in tasks}
    def deps_passed(key, seen=None):
        seen = set() if seen is None else seen
        if key in seen:
            return False
        return task_passed.get(key, False) and all(deps_passed(dep, seen | {key}) for dep in by_id[key]["dependencyIds"])
    gates = {gate["id"]: gate for gate in config["gates"]}
    result = {}
    for profile in config["profiles"]:
        candidate = evidence.get("candidates", {}).get(profile["id"])
        rows = []
        for key in profile["gateIds"]:
            record = evidence.get("gateEvidence", {}).get(profile["id"], {}).get(key, {})
            exact = bool(candidate and record.get("commit") == candidate.get("commit") and
                         record.get("artifactSha256") == candidate.get("artifactSha256"))
            if gates[key].get("requiresLinkOsArtifact"):
                exact = bool(exact and record.get("linkOsCommit") == candidate.get("linkOsCommit") and
                             record.get("isoSha256") == candidate.get("isoSha256"))
            passed = bool(record.get("status") == "passed" and exact and all(deps_passed(task) for task in gates[key]["taskIds"]))
            rows.append({"id": key, "title": gates[key]["title"], "passed": passed})
        result[profile["id"]] = {"title": profile["title"], "passed": sum(row["passed"] for row in rows),
                                 "total": len(rows), "ready": bool(rows) and all(row["passed"] for row in rows), "gates": rows}
    return result


def next_tasks(tasks, evidence, issues):
    mapped = mapped_issues(issues)
    done = {key for key, issue in mapped.items() if completed(issue) and
            evidence.get("taskEvidence", {}).get(key, {}).get("status") == "passed"}
    by_id = {task["id"]: task for task in tasks}
    def dependency_proven(key, seen=None):
        seen = set() if seen is None else seen
        if key in seen or key not in done or key not in by_id:
            return False
        return all(dependency_proven(dep, seen | {key}) for dep in by_id[key]["dependencyIds"])
    ready = []
    for task in tasks:
        issue = mapped.get(task["id"])
        if not issue or issue.get("state") != "open" or names(issue) & {"status:blocked", "status:in-progress", "status:review"}:
            continue
        if all(dependency_proven(dep) for dep in task["dependencyIds"]):
            ready.append(task)
    return sorted(ready, key=lambda task: (task["priority"], task["id"]))


def render_backlog(config, tasks, bindings):
    lines = ["# Backlog operacional do Unify", "",
             "Gerado por `python3 scripts/project.py render`. As issues mantêm o estado atual; esta tabela não duplica status.",
             "", "Fonte: [catálogo](../project/tasks.json) · [roadmap](../ROADMAP.md) · [fluxo](DEVELOPMENT_FLOW.md).", ""]
    for phase in config["milestones"]:
        lines += [f"## {phase['id']} — {phase['title']}", "", phase["description"], "",
                  "| Tarefa | Prioridade | Dependências | Perfis |", "| --- | --- | --- | --- |"]
        for task in tasks:
            if task["phase"] != phase["id"]:
                continue
            url = task_url(task, config, bindings)
            deps = ", ".join(task["dependencyIds"]) or "—"
            lines.append(f"| [{task['id']}]({url}) {task['title']} | {task['priority']} | {deps} | {', '.join(task['requiredFor']) or 'Fundação'} |")
        lines.append("")
    return "\n".join(lines)


def status_markdown(config, tasks, evidence, issues, source):
    mapped = mapped_issues(issues)
    closed = sum(completed(mapped.get(task["id"])) for task in tasks)
    lines = ["# Evolução do Unify", "", f"Fonte das issues: {source}.",
             f"Tarefas encerradas como concluídas: **{closed}/{len(tasks)}**. Isso não é percentual de prontidão do produto.", ""]
    for profile in readiness(config, tasks, evidence, issues).values():
        lines += [f"## {profile['title']}", "", f"Gates aprovados: **{profile['passed']}/{profile['total']}**. Pronto: **{'sim' if profile['ready'] else 'não'}**.", ""]
        lines += [f"- {'[x]' if gate['passed'] else '[ ]'} {gate['id']} — {gate['title']}" for gate in profile["gates"]]
        lines.append("")
    lines += ["## Próximas tarefas sem dependência interna pendente", "",
              "Dependências externas e permissões precisam ser conferidas na issue antes de executar.", ""]
    for task in next_tasks(tasks, evidence, issues)[:8]:
        lines.append(f"- {task['id']} · {task['priority']} · {task['title']}")
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("check")
    sub.add_parser("render")
    sync_parser = sub.add_parser("sync")
    sync_mode = sync_parser.add_mutually_exclusive_group()
    sync_mode.add_argument("--dry-run", action="store_true")
    sync_mode.add_argument("--apply", action="store_true")
    sync_parser.add_argument("--output", default="out/project/issues.json")
    for command in ("status", "next"):
        cmd = sub.add_parser(command)
        sources = cmd.add_mutually_exclusive_group()
        sources.add_argument("--github", action="store_true")
        sources.add_argument("--issues-file", type=Path)
    args = parser.parse_args()
    config, tasks, evidence, bindings = load()
    validate(config, tasks, evidence, bindings)
    if args.command == "check":
        print(f"Catálogo válido: {len(tasks)} tarefas, {len(config['milestones'])} marcos e {len(config['gates'])} gates.")
        return
    if args.command == "render":
        path = ROOT / "docs/BACKLOG.md"
        path.write_text(render_backlog(config, tasks, bindings), encoding="utf-8")
        print(path.relative_to(ROOT))
        return
    api = GitHub(config["repository"], os.getenv("GH_TOKEN") or os.getenv("GITHUB_TOKEN"))
    if args.command == "sync":
        if args.apply and not api.token:
            raise ValueError("sync --apply exige GH_TOKEN/GITHUB_TOKEN com issues:write.")
        actions, mapping = sync(api, config, tasks, apply=args.apply)
        for action in actions:
            print(f"{'APLICADO' if args.apply else 'PLANEJADO'} {action['method']} {action['path']}: {action['payload'].get('title', action['payload'].get('name', ''))}")
        if args.apply:
            output = Path(args.output)
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_text(json.dumps(mapping, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(f"{len(actions)} mutações {'executadas' if args.apply else 'planejadas; nenhuma escrita realizada'}. Issues existentes preservadas.")
        return
    if args.github:
        issues, source = api.pages("/issues?state=all"), "GitHub consultado nesta execução"
    elif args.issues_file:
        payload = json.loads(args.issues_file.read_text(encoding="utf-8"))
        issues = payload["issues"] if isinstance(payload, dict) else payload
        source = f"snapshot local {args.issues_file}; conferir atualidade"
    else:
        issues, source = [], "sem consulta de estado; nada é presumido concluído"
    if args.command == "next":
        for task in next_tasks(tasks, evidence, issues):
            print(f"{task['id']} {task['priority']} {task['title']}")
    else:
        print(status_markdown(config, tasks, evidence, issues, source), end="")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, RuntimeError, OSError, TypeError) as error:
        print(f"Erro: {error}", file=sys.stderr)
        sys.exit(1)

