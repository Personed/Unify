# Interface GTK4/libadwaita

UNI-030 adiciona `unify-gui`, uma central GTK4/libadwaita executada como usuário comum. A GUI não chama gerenciadores mutáveis diretamente e não executa como root: ela usa o CLI/contratos JSON para planejamento e o serviço `dev.unify.Manager1`/Polkit para submissão, histórico, progresso e cancelamento.

## Fluxos implementados

- Catálogo/busca por provider, com nome/ref exato, escopo, origem, versão, estado instalado e resumo quando o provider reporta esses dados.
- Inventário sem elevação por scan/reconciliação, com provider, escopo, identificador nativo, origem, versão e owner UID.
- Planejamento explícito antes da mutação; a revisão mostra ação, alvo, origem, efeitos e precondições e exige confirmação do usuário.
- Submissão ao serviço, progresso/estado durável por `GetOperation`, histórico limitado por `ListOperations` e reconexão pelo identificador da operação.
- Cancelamento somente nas fases suportadas. Operações terminais ou transações nativas iniciadas não são fingidas como canceláveis.
- Erros de provider, IPC e Polkit são exibidos como falhas reais; nenhum fluxo usa resultado simulado.

Atalhos de teclado: Ctrl+1/2/3 alternam catálogo/instalado/histórico, Ctrl+F foca busca, Ctrl+I/U/R planejam instalação/atualização/remoção do resultado selecionado e Ctrl+X solicita cancelamento da operação selecionada.

## Limites desta fatia

- A validação E2E desta revisão cobre Arch x86_64/Pacman em VM Wayland. Outros providers usam os mesmos contratos de plano já validados, mas não receberam evidência GUI própria nesta fatia.
- A importação AppImage local é exposta; atualização AppImage digest-fixada permanece na CLI quando depende de novo artifact/URL explícito.
- Snap usa trilha/risco explícito `latest/stable` na GUI; não há seleção completa de canal.
- A GUI exibe capacidades indisponíveis pelo erro real do backend; ela não substitui a qualificação de release nem aprova UG-06 isoladamente.
- A evidência de autorização negada foi induzida em VM descartável alterando a política Polkit de teste. O fluxo autorizado usou a política permissiva da VM; não valida um agente gráfico Polkit.

## Execução

O binário procura `unify` ao lado do executável, depois `/usr/bin/unify`; `UNIFY_CLI` pode apontar outro CLI compatível. O serviço `unifyd` precisa estar ativo para operações/histórico, enquanto scan e inventário continuam sem elevação.

## Nomes acessíveis

Os seletores de provedor e escopo, o campo do repositório Flatpak, a busca do catálogo e o caminho do AppImage têm nomes acessíveis explícitos. A seleção de escopo aparece como Usuário ou Sistema e mantém os mesmos valores do contrato com o backend. O teste do CI no Ubuntu desloca o foco por teclado em uma sessão Wayland virtual e lê os nomes dos seletores pelo AT-SPI. A busca Flatpak usa o escopo e o repositório escolhidos no catálogo. [UNI-031](https://github.com/Personed/Unify/issues/31)
