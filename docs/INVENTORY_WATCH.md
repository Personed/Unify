# Observação e reconciliação limitada do inventário

UNI-010 adiciona o comando `unify watch` e a implementação `unify_inventory::watch`. O observador é opcional e sem elevação. O comando `unify scan` continua sendo o modo sem observador: ele executa uma reconciliação completa sob demanda e permanece funcional quando `watch` não está em execução.

## Modelo

O observador usa polling limitado de metadados, não varredura contínua de conteúdo nem daemon privilegiado. Um ciclo observa somente tipo, inode, tamanho e mtime dos caminhos dentro das raízes. Ao detectar lote de mudanças, o CLI não aplica edições incrementais no SQLite: executa o scan completo já validado. Isso faz remoções, renomes e alterações externas convergirem pelo mesmo caminho de publicação por fonte e preserva o snapshot anterior quando um provider falha.

As raízes incluem diretórios AppImage/desktop do usuário/sistema e representantes pequenos do estado nativo quando presentes, como `/var/lib/dpkg/status`, `/var/lib/rpm/rpmdb.sqlite`, `/var/lib/pacman/local`, refs Flatpak e `state.json` do snapd. O observador não lê conteúdo de pacotes nem executa arquivos descobertos.

## Agrupamento, perdas e reconciliação

- `debounce_ms` agrupa rajadas em uma reconciliação.
- `max_batch_events` limita eventos preservados para diagnóstico; excesso incrementa `dropped_events` e exige reconciliação.
- Estouro de profundidade, entradas ou bytes de caminho degrada a observação e exige uma reconciliação, sem crescer memória indefinidamente. A degradação repetida não dispara scans em loop; uma nova reconciliação é pedida quando a árvore volta dentro do limite.
- Mudanças concorrentes durante o scan são vistas no poll seguinte porque o snapshot do observador não é atualizado pelo scan.
- Como o mecanismo é polling, uma create+delete transitória dentro do intervalo e sem efeito final não produz evento. Isso não altera inventário porque o estado final é igual; qualquer efeito remanescente no sistema altera fingerprints e provoca reconciliação.

## Limites observáveis

`WatchLimits` torna explícitos frequência e consumo:

- `poll_interval_ms` e `debounce_ms` limitam frequência (mínimo 100 ms em cada um);
- `max_roots`, `max_depth`, `max_entries` e `max_path_bytes` limitam memória/trabalho por observação;
- `max_batch_events` limita eventos retidos por lote.

O relatório JSON do comando inclui esses limites e contadores de `observations`, `max_entries_seen`, `max_path_bytes`, `limit_observations`, eventos, perdas e reconciliações. A implementação consulta metadados apenas em processo do usuário e dorme entre polls; não há thread permanente executando scan.

## Cancelamento

Ctrl-C cancela o observador por `WatchCancellation` sem matar consultas nativas já iniciadas pelo scan. O sono é interrompido em fatias pequenas e o relatório final marca `cancelled`. Para testes controlados, `--max-cycles` limita a execução. Cancelamento do observador não cancela nem destrói transações mutáveis de providers; este comando é somente leitura.

## Saída e contrato

`unify --json watch` emite um envelope `unify.cli` v1 com `command: "watch"`. `data` informa contadores, limites e `last_scan` completo. Falhas de providers na última reconciliação continuam estruturadas por fonte e produzem `partial_failure`; não apagam snapshots anteriores.

## Evidência e limites desta fatia

Testes cobrem criação, alteração, remoção, rename, rajada truncada, limite de varredura, cancelamento e reconciliação CLI real de remoção de AppImage. O mecanismo ainda é polling local e não usa inotify/Fanotify; ele não pretende observar todos os arquivos do sistema. Raízes grandes demais ficam degradadas em vez de consumir memória ilimitada.
