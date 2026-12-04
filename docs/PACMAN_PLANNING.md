# Catálogo e planejamento Pacman

UNI-019 adiciona consulta e planejamento. UNI-020 executa o lifecycle validado descrito em [PACMAN_LIFECYCLE.md](PACMAN_LIFECYCLE.md); AUR continua fora de escopo.

- Busca disponível (`pacman -Ss`) usa o banco de sincronização e é distinta do inventário instalado (`pacman -Q`). Resultados informam repositório, nome, versão e marcador `[installed]` sem transformar disponibilidade em posse.
- Detalhes (`pacman -Si`) preservam repositório, arquitetura, versão, provides e dependências nativas.
- Planos de pacote usam os contratos de UNI-013 e incluem efeitos `pacman_dependency` mais a restrição de consistência da base completa. Dependências são metadados do Pacman, não resolução final da transação.
- Atualização da base é planejada somente como efeito `pacman_full_system_upgrade`. Não existe plano de atualização parcial após sincronizar índices.
- Bancos `.db` ausentes ou mais antigos que a validade configurada bloqueiam planejamento. O estado nunca é inferido pelo nome da distribuição.
- AUR não é capability do Pacman. Qualquer integração futura exige provider, contrato e validação próprios.
- `--dbpath` pode apontar para um banco descartável de teste. Isso serve para validação isolada de planejamento; execução real segue a revalidação e o executor de UNI-020.
