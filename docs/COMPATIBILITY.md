# Compatibilidade observada e perfis de qualificação

## Baseline verificada

A referência desta matriz é o commit [`661f3eb252d4fff7c2e3d732d9470da0ca3768c3`](https://github.com/Personed/Unify/commit/661f3eb252d4fff7c2e3d732d9470da0ca3768c3). A execução GitHub Actions [`47041897502`](https://github.com/Personed/Unify/actions/runs/47041897502) terminou com sucesso nos jobs Ubuntu, Debian, Fedora, Arch e openSUSE. A [CI](../.github/workflows/ci.yml), o [preparo dos contêineres](../ci/container.sh) e o [smoke](../ci/smoke.sh) delimitam a evidência: build, verificações Rust e inventário nativo; somente o job Ubuntu prepara uma fixture Flatpak real e a consulta pelo Unify.

O próprio comando Flatpak instala a fixture. O Unify executa `scan`, `list` e `info`; portanto esse teste não verifica instalação de aplicativos pelo Unify. A fixture é local, instalada no escopo de usuário, sem execução da aplicação e sem ciclo completo de atualização/remoção pelo Unify. Ela não demonstra confiança de um remote público nem operações do escopo de sistema.

Nenhuma nova validação de runtime foi executada para esta atualização documental. Evidências históricas adicionais permanecem descritas em [VALIDATION.md](VALIDATION.md).

| Sistema | Provider nativo | Evidência de inventário | Operações de escrita pelo Unify | Flatpak observado |
| --- | --- | --- | --- | --- |
| Ubuntu 24.04 | APT/dpkg | Contêiner CI: pacotes instalados, versão de Bash e vínculo AppStream exato. | `install`/`update`/`remove` validados na seção APT/UNI-033; rollback/reparo permanecem indisponíveis. | Instalação de fixture pelo comando Flatpak, seguida de inventário Unify de usuário; leitura do escopo de sistema sem fixture instalada nesse escopo. |
| Debian 13 | APT/dpkg | Contêiner CI; registro local anterior de 169 pacotes em `debian:13-slim` e 1.441 entradas APT no host Debian. | `install`/`update`/`remove` validados na seção APT/UNI-033; rollback/reparo permanecem indisponíveis. | Operações não verificadas. |
| Fedora 44 | DNF/RPM | Contêiner CI: consulta RPM nativa, versão de Bash e vínculo AppStream. | `install`/`update`/`remove` validados na seção DNF/UNI-034 somente para Fedora tradicional x86_64; rollback/reparo permanecem indisponíveis. | Fedora Atomic/bootc/rpm-ostree e outras arquiteturas não verificados. |
| Arch Linux base | Pacman | Contêiner CI: consulta Pacman nativa; VM Arch descartável UNI-020: instalação, atualização completa, remoção, lock, falhas e restart; VM Arch descartável UNI-025: importação `.pkg.tar.zst` assinada, dependência, upgrade, formato/arquitetura/assinatura inválidos e substituição. | `install`/`update`/`remove` e importação externa exigem autorização no host tradicional; atualização sync usa alcance completo `pacman -Syu`; importação exige digest, origem HTTPS declarada e assinatura aceita pelo chaveiro nativo; rollback permanece indisponível. | Somente Arch x86_64 tradicional validado; derivados e Link-OS ainda não qualificados. |
| openSUSE Leap 16.0 | Zypper | Contêiner CI; registro local anterior de 115 pacotes, consulta Bash e vínculo AppStream. | VM QEMU openSUSE Leap 16.0 em UNI-035. | Install/update/remove validados somente nessa célula. |
| Linux Mint, Zorin OS | APT selecionado por `os-release` | Fixtures de detecção de distribuição. | Não implementadas. | Não verificado. |
| CachyOS, Manjaro | Pacman selecionado por `os-release` | Fixtures de detecção de distribuição. | Não implementadas. | Não verificado. |
| Fedora Atomic, rpm-ostree, bootc | Modelo ainda não qualificado | Variantes declaradas e `/run/ostree-booted` são bloqueadas como imagem/imutável; imagem bootc em contêiner sem marcador é tratada como desconhecida. | Indisponíveis com `write_operations_note`; não presumir transação mutável compatível. | Prova de recusa conservadora em imagem real bootc; execução em sistema bootado continua não verificada. |
| Link-OS live/instalado | Pacman esperado pela base Arch | Pacote experimental testado em contêiner Arch; composição live e instalada ainda pendente. | Não implementadas na revisão empacotada. | Integração na composição ainda pendente. |

O job verde qualifica somente o que o script executou. Uma distribuição identificada por fixture não está automaticamente validada como sistema instalado, e um pacote DEB/RPM construído não aprova todos os providers desse sistema.


## Importação externa Pacman validada em UNI-025

A validação usa a mesma classe de VM QEMU/KVM descartável Arch Linux x86_64 com systemd, D-Bus, Polkit, Pacman, bsdtar, zstd e pacman-key reais. Somente arquivos `.pkg.tar.zst` regulares e não symlink com assinatura destacada `<arquivo>.sig` são elegíveis. O plano revela caminho, SHA-256, origem HTTPS declarada, nível/limites de confiança, dependências diretas, resolução nativa fingerprintada e scriptlets `.INSTALL` que o Pacman executará. O executor revalida tudo, copia pacote e assinatura para staging root-owned digest-conferido e só então chama `pacman -U`; sucesso exige nova consulta `pacman -Q`. Detalhes e limites estão em [PACMAN_EXTERNAL_IMPORT.md](PACMAN_EXTERNAL_IMPORT.md); artefatos ficam em `project/evidence/uni025/`.

## Lifecycle APT validado em UNI-033

A validação desta fatia usa VMs QEMU/KVM descartáveis Ubuntu 24.04.5 x86_64 e Debian 13 x86_64 com systemd, D-Bus e Polkit reais. O alvo suportado é somente `apt/system` em hosts tradicionais; pacotes são endereçados por nome exato e opcionalmente `nome:arquitetura`. Os planos usam simulação `apt-get` fingerprintada, a execução pertence ao APT/dpkg e a remoção não usa purge. Artefatos ficam em `project/evidence/uni033/`; garantias completas estão em [APT_LIFECYCLE.md](APT_LIFECYCLE.md).

| Sistema | APT/dpkg observados | Fluxos confirmados | Falhas e preservação | Limite |
| --- | --- | --- | --- | --- |
| Ubuntu 24.04.5 x86_64 | APT 2.8.3, dpkg 1.22.6ubuntu6.6 | Instalação real de `sl`, atualização real de `distro-info` com dependência `python3-distro-info` e remoção sem purge. | Conflito explícito entre fixtures, conffile editado preservado em atualização/remoção, plano obsoleto, autorização negada, lock fcntl externo, cancelamento antes do provider, disco cheio controlado, restart com reconciliação e rede interrompida. | Uma VM x86_64; não qualifica derivados Ubuntu nem outras arquiteturas. |
| Debian 13 x86_64 | APT 3.0.4, dpkg 1.22.22 | Instalação real de `sl`, atualização real de `openssl` com `libssl3t64` e remoção sem purge. | Mesma matriz de falhas da VM Ubuntu, adaptada aos pacotes Debian. | Uma VM x86_64; não qualifica Debian 12/14, derivados nem outras arquiteturas. |

Não há rollback automático, atomicidade com outros providers, reparo APT validado, suporte a Zypper/Snap ou uso de lock por existência de arquivo. Locks são detectados por tentativa fcntl e nunca removidos. A capability de escrita é publicada somente em host APT tradicional compatível; sistemas imutáveis ou desconhecidos permanecem conservadoramente sem escrita nativa.

## Lifecycle DNF/RPM validado em UNI-034

A validação usa uma VM QEMU/KVM descartável Fedora Linux 44 Cloud Edition x86_64 com systemd, D-Bus, Polkit, dnf5 e RPM reais. O alvo suportado é somente `dnf/system` em Fedora tradicional; pacotes são endereçados por nome exato e opcionalmente `nome:arquitetura`, com NEVRA canônico e fingerprint da resolução `dnf --assumeno` persistidos no plano. Artefatos ficam em `project/evidence/uni034/`; garantias completas estão em [DNF_LIFECYCLE.md](DNF_LIFECYCLE.md).

| Sistema | DNF/RPM observados | Fluxos confirmados | Falhas e preservação | Limite |
| --- | --- | --- | --- | --- |
| Fedora Linux 44 Cloud Edition x86_64 | dnf5 5.4.1.0, RPM 6.0.2 | Instalação de fixture RPM com dependência, atualização 1.0→2.0 com dependência e remoção confirmados por nova consulta RPM. | Lock fcntl do repositório de sistema DNF coordenado sem remoção, plano obsoleto, autorização negada, restart do serviço durante transação, dados do usuário preservados e journal/log por operação. | Uma VM Cloud x86_64; não qualifica Workstation/Server, outras arquiteturas, derivados nem Fedora Atomic/bootc/rpm-ostree. |

Não há rollback automático, atomicidade com outros providers, reparo DNF validado nem instalação de `.rpm` solto nesta CLI. Fedora Atomic/bootc/rpm-ostree continua fora do caminho de escrita DNF na base; a recusa conservadora é exercida por testes do modelo de compatibilidade e pela validação bootc registrada em UNI-012.


## Lifecycle Flatpak validado em UNI-021

A referência desta atualização é o commit [`8bb1770ae366a7d0b85c2cb3e55cda1c935caa5f`](https://github.com/Personed/Unify/commit/8bb1770ae366a7d0b85c2cb3e55cda1c935caa5f), mergeado por [PR #67](https://github.com/Personed/Unify/pull/67) com CI verde e verificação pós-merge. O contrato implementado cobre refs `app/` completas, remote explícito, branch, arquitetura, instalações padrão user/system e owner UID em user; instalações nomeadas não são selecionadas silenciosamente e permanecem fora da capability.

| Sistema | Evidência | Fluxos confirmados | Falhas e preservação | Limite |
| --- | --- | --- | --- | --- |
| Arch Linux x86_64, Flatpak 1.18.6 | VM QEMU/KVM descartável com systemd, D-Bus e Polkit reais; remote local assinado descartável e runtime real Flathub. Artefatos em `project/evidence/uni021/`. | Instalação user/system, atualização user e remoção user/system confirmadas por nova consulta. | Runtime ausente classificado; plano obsoleto rejeitado; autenticação negada e UID diverso sem execução; serviço ausente diagnosticado; dados user preservados. | Uma VM Arch tradicional; não qualifica derivados nem Link-OS. |
| Ubuntu 24.04 x86_64, Flatpak 1.14.6 | VM QEMU/KVM descartável Ubuntu 24.04.5 com systemd, D-Bus e Polkit reais; remote local assinado descartável e runtime real Flathub. Artefatos em `project/evidence/uni021-ubuntu/`. | Busca de ref exata, instalação user/system, atualização user com `filesystems=home` e remoção user/system confirmadas por nova consulta. | Dados user preservados; instalação system permaneceu ao remover user. | Uma VM Ubuntu 24.04; não qualifica Debian/Fedora/openSUSE ou derivados para lifecycle. |

Nos dois ambientes, a remoção omitiu `--delete-data`. A busca é listagem/filtro de refs de um remote explícito, não índice AppStream completo. Não há rollback automático nem atomicidade entre refs ou providers. A validação de lifecycle não substitui a validação de inventário dos providers nativos nem aprova UG-04 para uma candidata de release.

## Lifecycle AppImage gerenciada validado em UNI-026/UNI-027

A referência desta atualização é o commit [`4c4251986e0ae5c230ee6d3bd5b87e4bc4641d05`](https://github.com/Personed/Unify/commit/4c4251986e0ae5c230ee6d3bd5b87e4bc4641d05). A validação desta fatia usa uma VM QEMU/KVM descartável Ubuntu 24.04.5 x86_64 com systemd, D-Bus e Polkit reais. O artifact de teste é um ELF executável x86_64 estaticamente ligado, marcado como AppImage tipo 2 e instrumentado para criar `/tmp/unify-appimage-executed` caso seja executado; nenhum fluxo do Unify executou esse arquivo e o marcador permaneceu ausente. Artefatos ficam em `project/evidence/uni026/`.

| Fluxo | Resultado observado |
| --- | --- |
| Descoberta passiva | `unify scan` publicou uma instalação AppImage user sem criar o marcador de execução. |
| Importação normal | `success_confirmed`; artifact byte a byte igual, modo executável `755`, `ownership.json`, owner UID 1000, origem hexadecimal exata e launcher marcado. |
| Origem symlink | Planejamento rejeitado por `O_NOFOLLOW`, sem submissão executável. |
| Substituição após planejamento | Operação `failed` antes da mutação; nenhum diretório gerenciado foi criado para o digest planejado. |
| Caminho não UTF-8 | Importação `success_confirmed`; `origin_hex` preservou os bytes exatos do caminho. |
| Conteúdo extra no diretório gerenciado | Remoção `failed` com `ownership_conflict`; arquivo extra, artifact e launcher foram preservados. |
| Remoção final | `success_confirmed`; somente artifact/ownership/launcher gerenciados foram removidos, enquanto origem não UTF-8 e AppImage apenas descoberta permaneceram. |
| Disco cheio controlado | tmpfs de 768 KiB sobre a raiz gerenciada causou `failed`/`disk_full`, sem artifact final e sem encher o disco raiz. |
| Autorização negada | Plano user alterado para UID diverso foi rejeitado com `AccessDenied` e não entrou na fila/journal. |
| Restart do serviço | `unifyd` foi morto durante a importação de 512 MiB; o helper continuou sob `runuser`, o serviço reiniciou e a reconciliação confirmou sucesso somente após a conclusão. |

Limites: somente escopo `user` não-root; somente arquiteturas ELF reconhecidas `x86_64`/`aarch64`; validação executada em Ubuntu 24.04 x86_64. UNI-027 valida atualização digest-fixada com backup de uma versão anterior. Rollback público/automático permanece indisponível. Não há atomicidade global com outros providers nem autenticidade/procedência além do digest e da origem registrada.


Atualização validada em UNI-027 na mesma classe de VM Ubuntu 24.04 x86_64, usando a versão real anterior `f1747cf60058e99f1bb9099ee9787d16c10241313b7acec81810ea1b1e568c11` e a versão real nova `52a58d7edf49eecf62b9d04e574406509cf58f204f0616b72724df03b1f3d37e` por HTTPS:

| Fluxo | Resultado observado |
| --- | --- |
| Atualização HTTPS digest-fixada | `success_confirmed`; artifact novo e backup tiveram hashes exatos, launcher estável da linhagem permaneceu no mesmo caminho com novo digest/Exec, artifact/backup executáveis `755`, ownership schema 2 e dados fora da posse preservados. |
| Artifact baixado divergente | `failed`/`artifact_changed`; versão ativa e launcher permaneceram íntegros. |
| Rede indisponível | `failed`/`network_interruption` antes da troca, sem efeito. |
| Plano obsoleto | arquivo local alterado após planejamento causou `failed` antes da mutação. |
| Disco cheio | tmpfs controlada causou `failed`/`disk_full` sem substituir ativo. |
| Restart do serviço | `unifyd` morto durante update de 512 MiB; helper continuou e a reconciliação confirmou artifact novo e backup. |
| Cancelamento | operação queued independente foi cancelada antes do provider; transação já em andamento não foi morta e concluiu confirmada. |

Os artefatos e o limite de recuperação manual em hard crash ficam em `project/evidence/uni027/`.


## Lifecycle Zypper/RPM validado em UNI-035

A referência operacional desta atualização é o commit `9e12ebdd624e857d303b4dae6da1f5d41ecc7a4b`; artefatos estão em `project/evidence/uni035/`. A validação usa uma VM QEMU/KVM descartável openSUSE Leap 16.0 Minimal x86_64 com systemd, D-Bus, Polkit, Zypper 1.14.101, libzypp 17.38.16 e RPM 4.20.1 reais.

| Fluxo | Resultado observado |
| --- | --- |
| Catálogo/plano read-only | Catálogo nativo consultado; plano preservou edição, arquitetura, repositório, dependência e fingerprint da resolução. |
| Instalação | `success_confirmed`; fixture 1.0 e dependência instalados por transação Zypper/RPM. |
| Atualização | `success_confirmed`; fixture e dependência atualizados 1.0→2.0. |
| Conflito | Resolver Zypper recusou instalação conflitante no planejamento, sem escolher solução interativa. |
| Lock `/run/zypp.pid` | Operação permaneceu `queued` com PID vivo no lock e removeu o pacote somente depois da liberação; o lock não foi removido pelo Unify. |
| Remoção | `success_confirmed`; pacote alvo removido e dados fora da posse preservados byte a byte. |
| Plano obsoleto | Rejeitado antes da transação quando o pacote foi instalado nativamente depois do planejamento. |
| Autorização negada | Submissão remove foi negada pelo Polkit antes do provider e sem mutação. |
| Restart do serviço | `unifyd` morto durante script RPM lento; processo nativo concluiu e reconciliação confirmou instalação. |

Limites: somente essa VM openSUSE Leap 16.0 x86_64. Não qualifica Tumbleweed, SLES, outras arquiteturas, derivados, MicroOS/transactional-update, reparo, rollback, `.rpm` solto ou agente gráfico interativo.

## Lifecycle Snap validado em UNI-036

A referência operacional desta atualização é a evidência em `project/evidence/uni036/` da candidata que a introduz. A validação usa uma VM QEMU/KVM descartável Ubuntu 24.04 x86_64 com systemd, D-Bus, Polkit e snapd reais. Garantias completas estão em [SNAP_LIFECYCLE.md](SNAP_LIFECYCLE.md).

| Fluxo | Resultado observado |
| --- | --- |
| Instalação | Canal explícito, change assíncrona snapd, tarefas em `outcome_detail` e confirmação por nova consulta. |
| Atualização | Revisão antiga 27 atualizada para a revisão estável observada no canal `latest/stable`. |
| Remoção | Sem `purge`; snapshot/dados nativos preservados quando o snapd recusou remover diretório não vazio, e remoção posterior confirmada após limpeza descartável do artefato de teste. |
| Falhas | Autorização negada antes do provider, snapd indisponível, plano obsoleto, daemon ocupado e restart do serviço exercitados sem intercalação de mutações concorrentes. |

Limites: somente a linha Ubuntu 24.04 x86_64 da matriz; apps strict com canal explícito; sem classic/devmode/jailmode/base, branches, `.snap` local, rollback, reparo ou atomicidade com outros providers.

## Evidências por capacidade

| Capacidade | Evidência existente | Limite |
| --- | --- | --- |
| APT | Lifecycle system validado nas VMs Ubuntu 24.04/Debian 13 descritas na seção UNI-033, com simulação fingerprintada, dependências/conflitos explícitos, conffiles preservados, locks fcntl e reconciliação. | Somente essas duas VMs x86_64; sem purge, reparo, rollback, atomicidade global ou qualificação de derivados/outras arquiteturas. |
| Flatpak | Lifecycle user/system validado em VMs Arch e Ubuntu 24.04 descritas na seção UNI-021, com refs/remotes explícitos, owner UID, confirmação de efeitos/permissões, preservação de dados e nova consulta nativa. | Somente essas duas VMs x86_64; busca limitada a refs, sem instalações nomeadas, rollback, atomicidade entre refs/providers ou qualificação de outras distribuições. |
| Snap | Lifecycle system validado na VM Ubuntu 24.04 da seção UNI-036, usando API snapd real com canal explícito, changes assíncronas e confirmação de estado. Inventário anterior: em Ubuntu 22.04.5/snapd 2.76 o scan publicou 4 instalações, mesmo total da API. | Somente apps strict e a linha validada; identidade/capability não cobrem classic/base/branches, rollback nem outras distribuições. |
| AppImage | Leitura passiva de cabeçalhos, fixtures, descoberta sem execução e lifecycle user de importação/atualização/remoção validado na VM Ubuntu descrita nas seções UNI-026/027. | Não monta nem executa arquivos; somente escopo user; atualização exige digest completo fixo e URL HTTPS/arquivo local; rollback, autenticação de procedência e outras distribuições não qualificadas. |
| Lançadores XDG | Fixtures de parser e vínculos exatos; registro histórico de 53 lançadores de sistema no host Debian, 11 vínculos AppStream e nenhum lançador de usuário. | `Exec` não é executado; descoberta e identidade não estabelecem posse de pacote ou capacidade de remoção. |
| Zypper | Lifecycle system validado na VM openSUSE Leap 16.0 da seção UNI-035; inventário também validado em contêiner. Registro anterior: em `opensuse/leap:16.0` sem rede, `/usr/bin/zypper ... --installed-only` saiu 106 por repositório não renovado, mas emitiu 115 solvables instalados; o scan do Unify publicou 115. Comparação com RPM: 121 linhas menos 6 pseudopacotes `gpg-pubkey` = 115. | O resultado aceito com status 106 precisa ser completo antes de substituir o snapshot; falhas de parse continuam preservando o snapshot anterior. |
| SQLite | Testes de snapshots, concorrência, interrupção e migração de identidade descritos em `VALIDATION.md`. | Integridade do inventário não comprova recuperação das transações dos gerenciadores. |
| Pacote Unify no Link-OS | [Receita e relatório experimentais](https://github.com/Personed/Link-OS/blob/700c2130cb50c2fd8272983a82903339642649be/docs/UNIFY.md): pacote anterior e atual instalados/atualizados/removidos pelo pacman com preservação do banco. | Não são operações de aplicativos pelo Unify; não substituem build normal limpo, licença decidida ou validação na ISO. |

## Perfis que ainda precisam ser qualificados

| Perfil | Matriz exigida | Aceite |
| --- | --- | --- |
| Integração Link-OS | Arch x86_64; Pacman com atualização completa; Flatpak usuário/sistema; AppImage gerenciada; GUI GTK4/libadwaita, Hyprland/Caelestia e serviço D-Bus/Polkit reais. | Testes em VM live e instalada, pacote novo/anterior, falhas e reboot; SHA Unify + SHA Link-OS + hash ISO. |
| Unify v1 completo | Distribuições, versões, arquiteturas e operações declaradas no perfil aprovado; catálogo de pelo menos 50 aplicativos oficiais verificados; artefatos Arch, DEB, RPM e portátil. | Qualificação específica por célula anunciada, incluindo operações reais, GUI, serviços, instalação e migração. |

A aprovação Link-OS não preenche automaticamente células APT, DNF/RPM, Zypper ou Snap. A aprovação de um provider em uma distribuição não cobre derivados apenas identificados por `os-release`. [UNI-005](https://github.com/Personed/Unify/issues?q=UNI-005) estabelece a matriz de suporte, [UNI-043](https://github.com/Personed/Unify/issues?q=UNI-043) qualifica a composição e [UNI-045](https://github.com/Personed/Unify/issues?q=UNI-045) qualifica a v1 completa.

A fonte versionada da matriz de suporte é [project/support_matrix.json](../project/support_matrix.json); este documento resume evidências observadas e não amplia células por inferência.

## Como atualizar esta matriz

Para cada nova alegação de suporte, registrar commit, ambiente, versões dos gerenciadores, arquitetura, provider, escopo, operação, procedimento, resultado esperado/observado e evidência revisada em [project/evidence.json](../project/evidence.json). Usar estados explícitos: não implementado, não executado, bloqueado por ambiente, falhou ou verificado. Fixtures, contêineres, VMs e hardware são classes de evidência distintas.

Os HTTP 403 dos mirrors relatados em testes locais são bloqueios daquele ambiente de execução. Eles não contradizem o sucesso da CI remota vinculada acima, nem explicam automaticamente uma falha futura. Infraestrutura e serviços pendentes estão em [BLOCKERS.md](BLOCKERS.md). Os critérios de promoção estão em [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md).
