# Contrato JSON da CLI — versão 1

Este documento define o contrato público emitido por `unify --json` a partir da UNI-006. Ele se aplica à CLI de inventário e de gerenciamento. O protocolo D-Bus tem contrato próprio; a CLI serializa planos e respostas IPC dentro deste envelope sem expor um atalho mutável.

## Envelope obrigatório

Toda resposta JSON de comando parseado com sucesso usa este envelope:

```json
{
  "contract": { "name": "unify.cli", "version": 1 },
  "command": "scan",
  "status": "ok",
  "data": {},
  "errors": []
}
```

- `contract.name` é `unify.cli` e `contract.version` é o inteiro `1`.
- `command` é um de `scan`, `watch`, `catalog`, `plan`, `submit`, `operation`, `list`, `providers`, `doctor`, `diagnose`, `search` ou `info`.
- `status` é `ok`, `partial_failure` ou `failed`.
- `data` contém o resultado do comando, ou `null` em erro fatal antes de haver resultado.
- `errors` é sempre um array. Em `scan` com falhas parciais ele agrega os erros estruturados das fontes; o detalhe também permanece na fonte correspondente.
- Consumidores devem ignorar campos adicionais desconhecidos e rejeitar explicitamente uma versão de contrato que não saibam interpretar.

Erros de análise da linha de comando produzidos pelo `clap` antes da interpretação das opções continuam sendo diagnóstico textual do `clap` com código 2; eles ocorrem antes de o programa saber se `--json` foi solicitado. Depois do parse, erros fatais em execução com `--json` são emitidos no mesmo envelope em stdout, com `data: null` e stderr reservado ao modo texto.

## Códigos de saída

| Código | Significado |
| --- | --- |
| 0 | Comando concluído; `status` normalmente `ok`. |
| 1 | Resultado operacional sem sucesso completo, como fonte de scan falhada ou integridade SQLite inválida. |
| 2 | Uso inválido ou rejeição de política/entrada, incluindo termo vazio, aplicativo não encontrado, metadados explícitos inválidos e execução com privilégio elevado. |
| 3 | Falha fatal de ambiente, armazenamento, serialização ou erro interno antes de produzir o resultado. |

## Códigos de erro estruturados

`errors[].code` é estável dentro da versão do contrato. `message` é diagnóstico para humanos, não um identificador. `retryable` informa somente se uma nova tentativa posterior pode ter resultado diferente; não é uma promessa de sucesso. `source`, quando presente, identifica provider e escopo afetados.

| Código | Classe |
| --- | --- |
| `invalid_usage` | Entrada válida como JSON de comando, mas semanticamente inválida. |
| `privilege_prohibited` | CLI/scanner executado com elevação ou credenciais incompatíveis. |
| `not_found` | Algo solicitado não existe no inventário. |
| `permission_denied` | Permissão de arquivo/processo negada fora de um provider. |
| `inventory_unavailable` | Inventário SQLite indisponível ou operação de leitura impossibilitada. |
| `inventory_corrupt` | `PRAGMA integrity_check` falhou. |
| `metadata_invalid` | Catálogo/manifesto explícito inválido. |
| `provider_tool_missing` | Executável ou supervisor necessário do provider ausente. |
| `provider_service_unavailable` | Serviço/daemon do provider não respondeu ou não pôde ser contatado. |
| `provider_authorization_denied` | Autorização do provider/backend negada. |
| `provider_timeout` | Consulta de leitura excedeu o prazo. |
| `provider_output_limit` | stdout/stderr da consulta excedeu o limite. |
| `provider_failed` | Falha do provider sem classe mais específica comprovada. |
| `serialization_failed` | Resultado não pôde ser serializado. |
| `scan_superseded` | Resultado rejeitado porque um scan mais novo já publicou aquela fonte. |
| `internal_error` | Falha sem classificação pública mais precisa. |

Autorização negada é um erro/estado operacional. Ela não é tratada como capability implementada nem como ferramenta ausente.

## Capacidades e disponibilidade são dimensões separadas

`capabilities` descreve o contrato implementado pelo provider. O campo opcional `write_operations_note` explica uma restrição do modelo de deployment da base (por exemplo, sistema imutável ou compatibilidade desconhecida); ele nunca transforma uma operação `unsupported` em suporte.

- `discovery` é booleano porque a descoberta é o requisito mínimo do provider atual.
- Operações usam `unsupported` quando não implementadas, `unprivileged` quando implementadas sem privilégio e `requires_authorization` quando implementadas mediante autorização.
- `update_semantics` usa `unsupported`, `best_effort` ou `transactional`.

`availability` descreve a observação do backend no ambiente. Seus estados são distintos:

| Estado | Significado |
| --- | --- |
| `available` | Backend integrado ou verificado como disponível. |
| `unknown` | Executável/artefato existe, mas a consulta não exerceu o backend ou serviço. |
| `tool_missing` | Executável necessário ausente. |
| `service_unavailable` | Serviço/daemon exigido indisponível. |
| `authorization_required` | Operação depende de autorização ainda não obtida. |
| `authorization_denied` | Autorização foi negada. |

Na implementação atual, `unify providers` não executa um scan nem consulta daemons: executáveis presentes ficam `unknown`, executáveis ausentes ficam `tool_missing` e providers integrados ficam `available`. Portanto `unknown` não comprova disponibilidade do backend. Falhas reais de scan são relatadas por fonte e classificadas como erro estruturado quando a causa é reconhecida. Não inferir `service_unavailable` somente da presença/ausência de um executável.

## Dados por comando

- `scan`: `data` tem `distribution`, `sources` e `warnings`. Cada fonte preserva `source.provider` e `source.scope`; `updated` inclui contagem, `unavailable` inclui `availability` e `failed` inclui erro estruturado. `last_success` é timestamp Unix ou `null`.
- `watch`: `data` tem `mode`, contadores de ciclos/eventos/perdas/reconciliações, limites do observador e `last_scan` no mesmo formato de `scan`. Detalhes em [INVENTORY_WATCH.md](INVENTORY_WATCH.md).
- `catalog`: `data` contém `provider`, `scope`, `term`, `remote` quando aplicável e `results`. Resultados são objetos de catálogo nativos ou refs completas; a busca não executa mutação.
- `plan`: `data.plan` contém o plano versionado, com alvo estruturado, ação, validade, efeitos, precondições, confiança e fingerprints. Gerar esse objeto não executa mutação.
- `submit`: `data.submission` contém a resposta IPC de aceitação (`operation_id`, `duplicate`, `caller`). `data.operation` é a view terminal quando `--wait` é usado, ou `null` após apenas enfileirar; `data.progress` lista transições observadas. O estado terminal é operacional, não um novo envelope: falha/cancelamento terminam com código 1.
- `operation`: `data.operation` contém a view IPC pública ou resposta de cancelamento; `data.progress` lista transições em `wait`. Uma espera expirada usa `provider_timeout` e a operação pode ser reconectada pelo mesmo identificador. Detalhes operacionais em [CLI_MANAGEMENT.md](CLI_MANAGEMENT.md).
- `providers`: `data.providers[]` contém `source`, `backend`, `availability` e `capabilities` por provider/escopo.
- `doctor`: `data` contém integridade, versão do esquema SQLite e contagens. Esse número é a versão do banco, não a versão do contrato JSON.
- `diagnose`: `data` contém o mesmo diagnóstico de inventário, um check de serviço IPC e linhas por provider com `installation`, `source_health`, `repair` e `rollback`. O comando é somente leitura; status `unsupported` significa indisponibilidade explícita, não falha de execução.
- `list` e `search`: `data.applications[]` contém aplicativos observados.
- `info`: `data` contém um aplicativo e suas instalações.

## Alvos inequívocos

Instalações preservam `source.provider`, `source.scope`, `native_id`, `locator`, `version`, `architecture`, `origin` e `path` quando fornecidos pela fonte. Para Flatpak, `locator` conserva a ref completa `app/<id>/<arquitetura>/<branch>`; `architecture` e `origin` permanecem em campos próprios. Para RPM/DEB, o localizador inclui os campos necessários para distinguir instalações paralelas. Um ID AppStream identifica o aplicativo lógico, mas não substitui esse endereço de instalação em operações futuras.

## Compatibilidade e migração

Antes da UNI-006, `--json` emitia o objeto de dados diretamente, sem envelope nem versão. Essa forma anterior é considerada formato experimental v0 e não é convertida silenciosamente. Consumidores que ainda dependem dela precisam migrar para ler `data` e validar `contract.version == 1`.

Dentro da versão 1, campos novos podem ser adicionados como extensão compatível; consumidores devem ignorá-los. Mudanças de tipo, remoção/renomeação de campos, alteração de significado de enums ou mudança de códigos de saída exigem nova versão de contrato e migração documentada. Consumidores devem tratar códigos de erro desconhecidos como falha operacional genérica: valores novos podem ser adicionados dentro da mesma versão quando representarem uma classificação mais precisa, sem alterar o significado dos existentes. Fixtures de exemplo estão em `contracts/examples/`; o esquema de referência está em `contracts/json/unify-cli-response.schema.json`. O esquema documenta os campos estáveis, mas a implementação Rust e os testes de integração são a prova executada nesta fase.

## Limites atuais

- A disponibilidade de Snap/Flatpak ainda depende de consultas reais do scan; `providers` é uma inspeção deliberadamente barata.
- A classificação de falhas de daemon por texto de saída é melhor esforço e permanece `provider_failed` quando a causa não é reconhecida.
- Somente APT system nas plataformas UNI-033, Pacman system, Flatpak user/system e AppImage gerenciada user têm comandos de gerenciamento CLI nesta revisão. Demais providers/escopos permanecem sem execução CLI validada, mesmo quando inventariados.
