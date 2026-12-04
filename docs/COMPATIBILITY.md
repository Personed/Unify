# Compatibilidade observada e perfis de qualificação

## Baseline verificada

A referência desta matriz é o commit [`661f3eb252d4fff7c2e3d732d9470da0ca3768c3`](https://github.com/Personed/Unify/commit/661f3eb252d4fff7c2e3d732d9470da0ca3768c3). A execução GitHub Actions [`47041897502`](https://github.com/Personed/Unify/actions/runs/47041897502) terminou com sucesso nos jobs Ubuntu, Debian, Fedora, Arch e openSUSE. A [CI](../.github/workflows/ci.yml), o [preparo dos contêineres](../ci/container.sh) e o [smoke](../ci/smoke.sh) delimitam a evidência: build, verificações Rust e inventário nativo; somente o job Ubuntu prepara uma fixture Flatpak real e a consulta pelo Unify.

O próprio comando Flatpak instala a fixture. O Unify executa `scan`, `list` e `info`; portanto esse teste não verifica instalação de aplicativos pelo Unify. A fixture é local, instalada no escopo de usuário, sem execução da aplicação e sem ciclo completo de atualização/remoção pelo Unify. Ela não demonstra confiança de um remote público nem operações do escopo de sistema.

Nenhuma nova validação de runtime foi executada para esta atualização documental. Evidências históricas adicionais permanecem descritas em [VALIDATION.md](VALIDATION.md).

| Sistema | Provider nativo | Evidência de inventário | Operações de escrita pelo Unify | Flatpak observado |
| --- | --- | --- | --- | --- |
| Ubuntu 24.04 | APT/dpkg | Contêiner CI: pacotes instalados, versão de Bash e vínculo AppStream exato. | Não implementadas na baseline. | Instalação de fixture pelo comando Flatpak, seguida de inventário Unify de usuário; leitura do escopo de sistema sem fixture instalada nesse escopo. |
| Debian 13 | APT/dpkg | Contêiner CI; registro local anterior de 169 pacotes em `debian:13-slim` e 1.441 entradas APT no host Debian. | Não implementadas. | Operações não verificadas. |
| Fedora 44 | DNF/RPM | Contêiner CI: consulta RPM nativa, versão de Bash e vínculo AppStream. | Não implementadas. | Operações não verificadas. |
| Arch Linux base | Pacman | Contêiner CI: consulta Pacman nativa; VM Arch descartável UNI-020: instalação, atualização completa, remoção, lock, falhas e restart. | `install`/`update`/`remove` exigem autorização no host tradicional; atualização usa alcance completo `pacman -Syu`; rollback permanece indisponível. | Somente Arch x86_64 tradicional validado; derivados e Link-OS ainda não qualificados. |
| openSUSE Leap 16.0 | Zypper | Contêiner CI; registro local anterior de 115 pacotes, consulta Bash e vínculo AppStream. | Não implementadas. | Operações não verificadas. |
| Linux Mint, Zorin OS | APT selecionado por `os-release` | Fixtures de detecção de distribuição. | Não implementadas. | Não verificado. |
| CachyOS, Manjaro | Pacman selecionado por `os-release` | Fixtures de detecção de distribuição. | Não implementadas. | Não verificado. |
| Fedora Atomic, rpm-ostree, bootc | Modelo ainda não qualificado | Variantes declaradas e `/run/ostree-booted` são bloqueadas como imagem/imutável; imagem bootc em contêiner sem marcador é tratada como desconhecida. | Indisponíveis com `write_operations_note`; não presumir transação mutável compatível. | Prova de recusa conservadora em imagem real bootc; execução em sistema bootado continua não verificada. |
| Link-OS live/instalado | Pacman esperado pela base Arch | Pacote experimental testado em contêiner Arch; composição live e instalada ainda pendente. | Não implementadas na revisão empacotada. | Integração na composição ainda pendente. |

O job verde qualifica somente o que o script executou. Uma distribuição identificada por fixture não está automaticamente validada como sistema instalado, e um pacote DEB/RPM construído não aprova todos os providers desse sistema.

## Evidências por capacidade

| Capacidade | Evidência existente | Limite |
| --- | --- | --- |
| Snap | API snapd `/v2/snaps` no socket do sistema; em Ubuntu 22.04.5/snapd 2.76 o scan do Unify publicou 4 instalações, mesmo total da resposta real da API; fixtures preservam revisão/canal. | Inventário somente leitura; identidade não prova posse nem autoriza escrita. |
| AppImage | Leitura passiva de cabeçalhos, fixtures e registro de descoberta de AppImage oficial. | Não monta nem executa arquivos; importação gerenciada, atualização e remoção ainda não validadas. |
| Lançadores XDG | Fixtures de parser e vínculos exatos; registro histórico de 53 lançadores de sistema no host Debian, 11 vínculos AppStream e nenhum lançador de usuário. | `Exec` não é executado; descoberta e identidade não estabelecem posse de pacote ou capacidade de remoção. |
| Zypper | Em `opensuse/leap:16.0` sem rede, `/usr/bin/zypper ... --installed-only` saiu 106 por repositório não renovado, mas emitiu 115 solvables instalados; o scan do Unify publicou 115. Comparação com RPM: 121 linhas menos 6 pseudopacotes `gpg-pubkey` = 115. | O resultado aceito com status 106 precisa ser completo antes de substituir o snapshot; falhas de parse continuam preservando o snapshot anterior. |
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
