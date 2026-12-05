# Importação de pacotes externos Pacman

UNI-025 implementa importação de arquivos locais `.pkg.tar.zst` em Arch Linux tradicional, escopo `system`, pelo executor Pacman já validado. O formato `.pkg.tar.zst` é o único formato externo suportado nesta fatia; `.deb`, `.rpm`, `.snap`, `.flatpak` e pacotes comprimidos com outro algoritmo permanecem fora do escopo.

## Entrada exigida

```sh
unify --json plan pacman import-external /caminho/absoluto/pacote-1.0-1-x86_64.pkg.tar.zst \
  --origin-url https://origem.example/pacote-1.0-1-x86_64.pkg.tar.zst \
  --sha256 DIGEST_SHA256_DO_ARQUIVO > plano.json
unify submit plano.json --yes --wait
```

O arquivo precisa ser regular, não symlink, caminho absoluto UTF-8 e ter uma assinatura destacada obrigatória ao lado com o nome `<arquivo>.sig`. A URL precisa ser HTTPS explícita e o digest precisa ser informado pelo usuário; `submit --yes` confirma os efeitos e a origem depois da revisão do plano. Arquivos em `/tmp` ou `/var/tmp` podem ficar invisíveis ao serviço por causa de `PrivateTmp=true`; use um caminho realmente compartilhado e legível, como a home do usuário.

## Verificações antes da transação

O planejamento e a revalidação antes do despacho executam somente leitura:

1. SHA-256 do arquivo é recalculado em streaming e precisa corresponder ao digest declarado.
2. `.PKGINFO` é extraído para stdout com `bsdtar -xOf`; nenhum arquivo é extraído para o sistema e nenhum script é executado na inspeção.
3. `pkgname`, `pkgver`, `arch`, dependências e tamanho instalado são analisados. Arquitetura diferente da arquitetura do host é recusada, exceto `any`.
4. `.INSTALL`, quando presente, é lido como texto para identificar funções `pre_install`, `post_install`, `pre_upgrade`, `post_upgrade`, `pre_remove` e `post_remove`. Essas funções são declaradas no plano porque pertencem ao Pacman durante a transação.
5. A assinatura destacada é verificada por `pacman-key --verify` contra o chaveiro nativo e precisa ter validade `full`/`ultimate`; uma assinatura meramente existente mas `[unknown]`/sem certificação é recusada. Pacote sem assinatura ou com assinatura inválida é recusado antes da mutação.
6. `pacman -U --print --print-format` produz a resolução nativa sem executar a transação; as linhas de alvos/dependências e um fingerprint SHA-256 delas entram no plano e precisam continuar idênticos no despacho.
7. Se o pacote já estiver instalado na mesma versão, a importação é recusada como no-op. Se estiver instalado em versão diferente, o plano explicita upgrade/downgrade externo.

## Proteção contra substituição

A verificação inicial não confia no caminho depois do planejamento. Antes de iniciar a transação, o serviço recalcula os digest de pacote e assinatura. Em seguida copia ambos para `/var/lib/unify/transactions/<operation-id>/` com diretório `0700` e arquivos `0600`, recalcula o digest do conteúdo efetivamente copiado e executa somente `staged-package.pkg.tar.zst`. Qualquer substituição do arquivo ou da assinatura entre planejamento/verificação e execução falha antes da transação ou faz o digest final divergir. O arquivo original não é passado ao Pacman depois da verificação.

## Execução e consulta final

A transação pertence ao Pacman e usa argumentos estruturados equivalentes a:

```sh
pacman --upgrade --noconfirm --noprogressbar --color never /var/lib/unify/transactions/<operation-id>/staged-package.pkg.tar.zst
```

A assinatura staged permanece ao lado como `staged-package.pkg.tar.zst.sig`, permitindo a verificação nativa normal do Pacman. Dependências são resolvidas pelo Pacman conforme os repositórios configurados. Não há timeout nem kill automático de transação mutável, locks nativos são preservados e o serviço reconcilia restart pelas regras já documentadas em [PACMAN_LIFECYCLE.md](PACMAN_LIFECYCLE.md). Sucesso só é confirmado após nova consulta `pacman -Q` ao nome/versão planejados.

## Confiança e limites

- A confiança operacional vem da assinatura com validade full/ultimate no chaveiro nativo Pacman, do SHA-256 revisado pelo usuário e da origem HTTPS declarada. A URL declara provenance revisável, mas o Unify não comprova que ela seja mantida pelo upstream nem faz download redundante do artifact nesta fatia.
- A validação E2E usou uma chave OpenPGP de teste importada e assinada localmente no chaveiro Pacman da VM descartável. Isso prova o mecanismo nativo de verificação, não torna a chave de teste uma raiz de confiança do produto.
- Somente Arch Linux x86_64 tradicional foi validado. Não há suporte declarado para derivados, outras arquiteturas, pacotes sem assinatura, repositório arbitrário, AUR, rollback, reparo ou atomicidade com outros providers.
- `post_install`/`post_upgrade` e demais scriptlets pertencem ao pacote e são executados pelo gerenciador nativo durante a transação; o plano os revela, mas o Unify não os executa para identificar o arquivo.

A evidência está em `project/evidence/uni025/` e inclui fixtures reais assinados, formato inválido, arquitetura incompatível, assinatura inválida/ausente, substituição detectada, instalação com dependência e upgrade, ambos reconsultados no Pacman.
