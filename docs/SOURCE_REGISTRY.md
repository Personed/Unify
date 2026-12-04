# Registro declarativo de fontes v1

`contracts/json/unify-source-registry.schema.json` define o formato versionado de fontes de aplicações. A representação escolhida é JSON porque o contrato público do backend já usa JSON Schema e porque `serde(deny_unknown_fields)` permite rejeitar campos não reconhecidos antes de qualquer uso.

## Modelo

As identidades são distintas e não intercambiáveis:

- `applications[].id`: identidade da aplicação, preferencialmente AppStream/reverse-DNS;
- `sources[].id` + `channel`: origem/canal daquela aplicação;
- `artifact.id`: artefato endereçável/verificável;
- `registry.id` + `revision`: versão do conjunto de metadados.

`artifact` declara formato, URL HTTPS, arquiteturas, digest e assinatura opcional. `compatibility` declara distribuições e esquema mínimo. `limits` declara bytes máximos de download, timeout de conexão/leitura e redirects. `verification` declara upstream, expiração de metadados e se assinatura é obrigatória. Expiração, confiança, revogação e proteção contra rollback de metadados são implementadas em UNI-023; este formato apenas reserva os campos e rejeita estrutura incompatível.

## Rejeições obrigatórias

A validação rejeita campos desconhecidos e portanto não possui `command`, `shell`, `script`, `arguments` ou hooks pós-instalação. Também rejeita URLs não HTTPS ou com userinfo, digest incoerente com o algoritmo, arquitetura/distribuição duplicada, provider/formato incompatível, fonte/canal ambíguo, IDs de aplicação ou artefato duplicados, limites ausentes/excessivos e assinatura obrigatória ausente.

Fixtures válidos e inválidos ficam em `contracts/examples/registry/`. A validação semântica implementada em `unify_core::registry` complementa o JSON Schema para unicidade e compatibilidade provider/formato.
