# Catálogo curado de aplicações oficiais — UNI-024

`registry/official-apps.json` é o registro versionado de fontes no formato de UNI-022. `registry/official-apps-report.json` é o relatório de curadoria que complementa cada entrada com licença declarada, arquiteturas observadas, método/data de verificação e fontes primárias. Nenhum arquivo instala aplicações.

## Método reproduzível

`scripts/curate_official_apps.py` usa somente biblioteca padrão e executa exclusivamente leitura HTTPS:

1. lê a coleção popular do Flathub;
2. aceita somente `desktop-application` com `verification_verified=true`, licença declarada, arquitetura `x86_64`/`aarch64`, homepage upstream HTTPS e metadados AppStream confirmando verificação Flathub;
3. baixa somente o `.flatpakref` oficial `https://dl.flathub.org/repo/appstream/<id>.flatpakref`;
4. exige `Name` igual à identidade, `Branch=stable`, `RuntimeRepo` HTTPS e calcula SHA-256;
5. conta cada `app_id` uma única vez e coloca entradas sem comprovação em `pending`, com motivo.

A data e o responsável ficam no relatório. A revisão inicial é `1`; qualquer mudança de seleção/metadados exige revisão nova e evidência nova. A geração registrada para UNI-024 usou `--generated-at 2026-12-05T03:30:00Z --responsible Devin`.

## Verificação

`scripts/validate_official_apps.py` valida estrutura, unicidade, correspondência registro/relatório, licença, formatos, arquiteturas, compatibilidade, fonte primária, digest e motivos de pendências sem instalar aplicações. Com `--online`, ele rebaixa somente os `.flatpakref` e confere digest/campos. O registro também é validado contra `unify-source-registry.schema.json` e exercido pelo parser semântico Rust de UNI-022 em teste automatizado. A amostra revisada fica em `registry/official-apps-review.json` e é regenerável por `scripts/review_official_apps_sample.py`.

## Interpretação e limites

- “Fonte oficial verificada” nesta revisão significa que o Flathub marcou o app como verificado por método `manual`, `website` ou `login_provider` e que o `.flatpakref` veio do repositório HTTPS oficial do Flathub. Isso não afirma que todo empacotamento seja mantido diretamente pelo fornecedor upstream.
- A compatibilidade registrada é conservadora (`archlinux`, `ubuntu`) e descreve a fonte/formato Flatpak em plataformas onde o lifecycle Flatpak do Unify já foi validado; não é validação funcional de cada aplicativo nem cobre outras distribuições.
- A assinatura destacada do registro permanece pendente porque não existe chave operacional oficial do mantenedor nesta fatia. O digest do artifact não é raiz de confiança isolada; ele é uma verificação de integridade dos metadados baixados. A infraestrutura de assinatura/verificação de UNI-023 existe, mas uma chave oficial precisa ser decidida e distribuída pelo mantenedor antes de tratarmos o registro como autenticado end-to-end.
- A licença é copiada da declaração de metadados do fornecedor/Flathub. Ela não é parecer jurídico nem comprova relicenciamento.
- Canais/versões duplicados não contam; cada identidade aparece uma única vez.
