# Confiança, atualização e revogação do registro

Este documento define a verificação implementada em `unify_core::registry_trust`. Ela comprova a autoria e a vigência dos metadados do registro declarativo; **não** prova posse de uma instalação, não autoriza escrita e não substitui Polkit, planejamento ou confirmação de efeitos.

## Raiz de confiança e bootstrap

1. O mantenedor gera a chave Ed25519 fora do repositório e guarda a chave privada em armazenamento separado. O repositório nunca recebe seed ou chave privada operacional.
2. A chave pública é distribuída por canal de release/revisão confiável. O operador faz bootstrap fixando essa chave pública em uma política local. `bootstrap_key` calcula `key_id` como SHA-256 hexadecimal da chave pública; um `key_id` divergente é rejeitado.
3. A política local é a raiz de confiança. Ela não é baixada do registro nem alterada implicitamente por metadados remotos. Toda inclusão, substituição ou revogação de chave exige decisão explícita do operador/mantenedor e revisão do artefato de rotação.
4. A política registra validade por chave (`valid_from`, `valid_until`) e revogação (`revoked_at`). Uma chave é recusada quando ainda não vigente, expirada ou quando `revoked_at <= now`.

Os formatos públicos têm JSON Schema em `contracts/json/unify-registry-trust.schema.json`, `unify-registry-signature.schema.json` e `unify-registry-key-rotation.schema.json`. `serde(deny_unknown_fields)` continua rejeitando campos não reconhecidos.

## Assinatura de metadados

A assinatura é destacada e cobre uma mensagem binária de domínio separado, não uma serialização JSON implícita. A mensagem contém:

- separador `unify-registry-signature-v1\0`;
- `registry_id` com comprimento explícito;
- `revision`, `signed_at` e `expires_at` em big-endian;
- `key_id` com comprimento explícito;
- SHA-256 dos bytes exatos do registro.

A verificação exige que `registry_id`, `revision` e `expires_at` do documento de assinatura sejam idênticos aos metadados do registro. Alterar esses campos, o corpo do registro, a data ou a chave invalida a assinatura ou a correspondência. `expires_at <= now` expira o registro. Uma atualização só é aceita com `revision` estritamente maior que a revisão anteriormente verificada; igualdade ou redução é rollback recusado.

## Verificação de artefato

Após o registro ser aceito, cada artefato baixado é verificado antes de uso por `verify_artifact`:

1. `verification.metadata_expires_at`, quando presente, precisa estar no futuro;
2. o tamanho recebido não pode exceder `limits.max_download_bytes`;
3. SHA-256/SHA-512 do conteúdo precisa ser idêntico ao digest declarado no registro assinado;
4. quando `verification.require_signature` é verdadeiro, `artifact.signature.kind` precisa ser `ed25519` e uma assinatura destacada hexadecimal precisa verificar uma mensagem de domínio `unify-artifact-signature-v1` que cobre ID/URL do artefato, algoritmo/digest declarado e SHA-256 do conteúdo;
5. a chave assinante precisa estar na política local, vigente e não revogada.

Nesta versão a raiz local é comum a metadados e artefatos; não há delegação separada por papel nem suporte de verificação a Minisign/cosign. Entradas estruturais com outros `kind` não são tratadas como autenticadas. A assinatura do artefato complementa o digest; digest sozinho só é suficiente porque veio de um registro já assinado e nunca prova, isoladamente, quem publicou o arquivo.

## Atualização de confiança e rotação

Uma chave nova não é confiável apenas por aparecer no registro. A atualização usa um documento `KeyRotation` assinado por uma chave já presente, vigente e não revogada na política local. A mensagem de rotação cobre identidade do registro, vigência, chave assinante, fingerprint, chave pública e campos de validade/revogação da nova chave. A rotação é recusada quando:

- ainda não está vigente ou já expirou;
- a assinatura não corresponde à chave assinante;
- qualquer campo assinado foi alterado;
- a chave nova já existe na política, evitando replay.

Aplicar a rotação significa adicionar explicitamente a nova chave verificada à política local. A remoção da chave antiga e sua revogação são operações de manutenção separadas, com janela documentada e revisão operacional. Se uma chave for comprometida, o operador revoga essa chave localmente e publica/instala uma política com substituto previamente rotacionado; metadados remotos não podem reabilitar uma chave revogada.

## Política offline e download de metadados

A política declara `offline.mode`:

- `disabled`: nenhum cache offline é aceito;
- `allow_valid_cache`: cache somente até `expires_at` e dentro de `max_cache_age_seconds`.

Modo offline nunca estende validade nem aceita assinatura inválida. Cache expirado é inutilizável mesmo sem rede.

`download` declara limites obrigatórios para o futuro transporte de metadados: `max_metadata_bytes`, timeout de conexão/leitura e `max_redirects` entre 0 e 5. O verificador atual recebe bytes já obtidos; não há downloader remoto nesta fatia. Quando o transporte for implementado, ele deve aplicar esses limites antes de passar os bytes à verificação, sem tratar redirect como mudança de origem confiável.

## Procedimento de manutenção

1. Gerar nova chave fora do repositório e registrar somente a chave pública/fingerprint.
2. Assinar rotação com a chave operacional vigente, com `effective_at` e expiração curtos o bastante para a janela de operação.
3. Revisar a rotação, aplicar a inclusão da chave nova na política local e distribuir essa alteração pelo canal de release.
4. Publicar registro novo assinado pela chave nova com `revision` maior e `expires_at` explícito.
5. Após comprovação operacional, revogar/remover a chave antiga na política distribuída. Nunca reutilizar `revision`; em incidente, publicar revisão nova e revogar a chave comprometida.

## Fixtures verificáveis

Fixtures determinísticas ficam em `contracts/examples/registry-trust/` e cobrem política inicial, registro revisionado assinado, rotação, política após rotação, revogação, expiração, registro adulterado e ataque a metadados da assinatura. As chaves dos fixtures são de teste, derivadas de seeds fixas somente para reprodução. O gerador `cargo run -p unify-core --example registry_trust_fixtures` recria esses arquivos sem gravar segredo operacional. `crates/unify-core/tests/registry_trust.rs` valida os JSON Schemas e prova aceitação/rejeição criptográfica.

## Limites desta fatia

- Não há threshold de várias assinaturas, transparência pública, separação de papéis entre chaves de metadados/artefatos nem downloader remoto.
- Não há importação automática de chaves nem instalação/remoção de aplicação.
- Confiança no registro autentica metadados/artefatos declarados, mas não cria posse de instalação nem autoriza operação destrutiva.
