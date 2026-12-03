# Design do software

## Modelo e resolução

`Application` reúne um ID, um nome de exibição e a evidência de resolução. `Installation` guarda provider e escopo, ID nativo, localizador, versão, arquitetura, origem e caminho, conforme informados pela fonte. O registro observado conserva o timestamp Unix e a evidência daquela instalação. O localizador do dpkg é `pacote:arquitetura`. O RPM conserva o NEVRA para distinguir instalações simultâneas. Zypper registra edição, arquitetura e repositório. O Pacman usa o nome do pacote. O Flatpak usa a ref completa por escopo. O AppImage usa o caminho absoluto canonizado na raiz e codificado byte a byte.

A resolução usa primeiro um manifesto TOML exato por fonte e `native_id`. A seguir usa o ID da ref de aplicativo Flatpak, um vínculo inequívoco entre o nome do pacote e o componente no AppStream ou um vínculo exato entre o desktop-file ID observado e um `launchable type="desktop-id"` no catálogo. O desktop-file ID é calculado relativamente ao diretório `applications`, trocando `/` por `-`, conforme a [especificação Desktop Entry](https://specifications.freedesktop.org/desktop-entry/latest-single/#desktop-file-id); a associação usa o valor `launchable` definido pelo [AppStream](https://www.freedesktop.org/software/appstream/docs/chap-Metadata.html#tag-launchable). IDs preservam maiúsculas, minúsculas e possíveis sufixos `.desktop`. Se um desktop-file ID não tiver componente ou apontar para componentes conflitantes, a instalação mantém sua identidade local. O nome sozinho é dado de exibição. Um manifesto com entradas conflitantes é rejeitado antes de atualizar o inventário.

Cada identidade também registra uma classe de confiança por instalação: `unverified` para identidade local sem vínculo canônico, `provider_reported` para ID declarado pelo provider, `catalog_matched` para vínculo exato com AppStream e `explicit_mapping` para vínculo exato no manifesto local. A classe é armazenada no JSON da aplicação dentro do snapshot SQLite; a migration 0002 preenche registros antigos a partir da evidência já persistida. As classes documentam o canal da evidência e não certificam assinatura, procedência ou autenticidade.

Os metadados padrão vêm de `metainfo`, catálogos `swcatalog` e diretórios legados `app-info`. Os leitores suportam XML e DEP-11 YAML com gzip, com limite de 64 MiB descompactados por arquivo. Catálogos explícitos precedem os padrão para nomes. Todos os vínculos exatos participam da detecção de conflitos por pacote. Erros em catálogos padrão são avisos. Erros em entradas explícitas abortam a varredura.

## Consultas

| Provider | Fonte |
| --- | --- |
| APT | `dpkg-query --show` com formato tabulado e estado instalado |
| DNF | `rpm --query --all` com campos NEVRA na base que o DNF usa |
| Pacman | `pacman --query --color never` |
| Zypper | `zypper --xmlout search --details --type package --installed-only`, sem refresh |
| Snap | `snap list --unicode=never --format=json`, consultado no daemon do sistema |
| Flatpak | `flatpak list --app` com ref, versão e origem, uma consulta por escopo |
| AppImage | Diretórios configurados, sem recursão. Cabeçalho ELF e assinatura AppImage tipo 1 ou 2 |

A seleção da distribuição usa `/etc/os-release`, com fallback para `/usr/lib/os-release` quando o primeiro está ausente. `ID` conhecido tem precedência sobre `ID_LIKE`. Debian usa o provider APT. A distribuição desconhecida ainda pode usar Flatpak e AppImage. Instalações nomeadas do Flatpak, árvores de outros usuários e descoberta dentro do sistema de arquivos de AppImages ficam fora da primeira fase.

O AppImage é identificado pela assinatura de formato e extensão. A assinatura identifica um candidato e seu caminho. Ela não certifica integridade, procedência ou validade do sistema de arquivos incorporado. Sem manifesto, cada candidato usa uma identidade local por caminho.

## Persistência

O SQLite guarda snapshots por fonte em `inventory_installations` e registra a última consulta bem-sucedida em `inventory_sources`. A versão do esquema reside em `PRAGMA user_version`. As migrations são incrementais e executadas dentro de uma transação. Versões futuras são rejeitadas.

O scan adquire a reserva de escrita antes das consultas, durante até 10 segundos à espera de outra transação. A substituição só começa após uma fonte retornar o conjunto completo. Uma fonte bem-sucedida vazia remove as observações da fonte do inventário. Falha de descoberta preserva o snapshot, enquanto as outras fontes bem-sucedidas podem avançar. Falha de persistência reverte o scan inteiro. `last_seen` descreve uma observação e pode pertencer a um scan anterior.

## Semântica da CLI

`scan` retorna código 1 para falhas de fontes ou erros fatais. Flatpak ausente é reportado como indisponível. `list` pode retornar uma lista vazia. `info` exige um ID exato e retorna 1 para ID desconhecido. `search` procura por substring sem diferenciar maiúsculas em nome, ID, pacote, localizador e origem das instalações locais. Os comandos aceitam `--json`.
