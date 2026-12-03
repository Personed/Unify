# PRD do Unify

## Problema

Quem usa aplicativos distribuídos via RPM, DEB, Pacman, Flatpak e AppImage precisa descobrir qual ferramenta controla cada instalação antes de atualizar ou remover software. O Unify deve oferecer uma identidade comum e delegar as operações à ferramenta responsável pela instalação.

## Público e primeira entrega

Usuários e administradores de Fedora, Ubuntu e Arch Linux precisam descobrir o software instalado e reconhecer quando o mesmo aplicativo aparece em várias origens. O primeiro marco é uma CLI em Rust com `scan`, `list` e `info`, inventário SQLite persistente, detecção de distribuição e providers locais somente leitura. A saída deve informar a fonte, o escopo, a identidade, a evidência usada e a versão quando disponível.

## Critérios de aceitação

- Uma varredura consulta as ferramentas nativas e retorna instalações reais em cada distribuição alvo, com um teste da CLI inteira como usuário comum.
- Um ID AppStream pode agrupar múltiplas instalações. Uma relação ambígua recebe um ID local. A identidade conserva a evidência usada e cada instalação conserva seu identificador nativo.
- O inventário continua disponível entre processos. Uma fonte que falha mantém seu snapshot anterior e sinaliza o erro.
- A descoberta de AppImages usa leitura passiva. O scanner preserva aplicativos e dados de usuário.
- Os providers declaram capacidades e o projeto estabelece fronteiras que permitem reforçar a separação de privilégios antes das operações de escrita.
- A CI reproduz compilação, testes e consulta de um pacote real em Fedora, Ubuntu e Arch Linux.

## Evolução

O ciclo de vida inclui instalação, atualização, manutenção e remoção dirigidas pelo provider. Cada atualização deverá seguir a transação nativa quando o provider oferecer essa garantia. Operações que afetam instalações ou dados exigirão uma identidade nativa verificável e autorização adequada. A interface gráfica fica condicionada à validação do backend.
