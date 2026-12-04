# Planos tipados de operação — UNI-013

`unify-core` define o esquema interno `PLAN_SCHEMA_VERSION = 1` para intenção, plano, confirmação e revalidação. Um plano referencia uma instalação exata e estruturada (`provider`, escopo, `native_id`, localizador/ref, arquitetura, origem e versões), nunca uma linha de comando ou argumentos arbitrários. A seleção exige exatamente um alvo; zero é ausência e mais de um é ambiguidade. Curingas e controles que poderiam expandir ou corromper alvos são rejeitados antes do planejamento.

O plano contém identificador, ação, alvo, origem/escopo pelo alvo, versões de/para, efeitos, pré-condições, validade, fingerprint de estado e fingerprint de efeitos. `estimated` significa estimativa antes da resolução nativa; `provider_reported` significa efeito informado pelo gerenciador. Nenhum dos dois é garantia global nem autorização para executar.

Na revalidação, plano expirado exige replanejamento. Mudança no alvo/estado invalida o plano. A confirmação vincula `plan_id` e `effects_fingerprint`; se o replanejamento alterar efeitos ou dependências, a confirmação anterior não vale. O planejamento é puro e não modifica instalações, não executa providers e não promete atomicidade ou rollback.

Exemplos ilustrativos estão em `contracts/examples/plans/` para Pacman, Flatpak usuário e AppImage gerenciada. Eles são exemplos de estrutura, não evidência de lifecycle implementado.
