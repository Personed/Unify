# Harness de falhas e preservação de dados

UNI-018 entrega primitivas reproduzíveis em `tests/failure_harness/` para compor cenários em VMs/discos descartáveis. O harness é uma ferramenta de injeção e asserção; ele não aprova provider, capability ou gate.

## Primitivas implementadas

- **Lock externo:** cria somente um lock controlado dentro do root da fixture e falha se já existir, para nunca remover locks nativos preexistentes.
- **Rede interrompida:** sobe um servidor TCP local que fecha/reseta a conexão, comprovando que o mecanismo de interrupção é observável pelo cliente sem depender da rede externa.
- **Disco cheio:** usa `/dev/full` para produzir `ENOSPC` real sem encher o disco hospedeiro.
- **Plano obsoleto:** attesta digest do estado nativo e expiração; mutação do estado torna o plano inválido antes da transação.
- **Autorização negada:** fixture determinística distingue autorizado/negado/desafio; a prova real de Polkit vem de UNI-016 e deve ser repetida na matriz de cada provider.
- **Reinício:** `RestartProbe` inicia, mata e reinicia um processo controlado sem criar marcador de sucesso.
- **Cancelamento por fase:** oráculo do harness rejeita cancelamento em transação nativa quando a capability não é cooperativa; a semântica de produção continua validada pelos testes Rust do journal UNI-014.
- **Preservação:** snapshots SHA-256 comparam estado da fixture e `home/user/important-data.txt` antes/depois.

## Matriz obrigatória

`project/failure_matrix.json` liga os cenários às tarefas de provider que precisam executá-los com gerenciadores/artefatos reais. Por exemplo, UNI-020 precisa da matriz completa em Arch/Pacman real; UNI-021 em Flatpak user/system; AppImages e pacotes externos têm escopos separados. Resultado parcial ou desconhecido não pode aparecer como sucesso.

O harness estar pronto significa apenas que os mecanismos de injeção/assertion existem e foram testados. Uma capability de escrita continua `unsupported`/não qualificada até a tarefa correspondente registrar a execução real exigida, com artefato/candidato, estado nativo antes/depois e evidência de dados preservados.

## Execução local

```sh
python3 -m unittest discover -s tests/failure_harness -v
python3 tests/failure_harness/run_fixture.py <artefato-ou-referencia>
```

`run_fixture.py` emite JSON com digest/referência do artefato, resultado da fixture, digests de estado antes/depois, preservação de dados e resultado por cenário. Esse relatório deve ser anexado ou resumido na evidência da tarefa que executar a matriz real; ele não é evidência de suporte de distribuição nem de operação de pacote.

Os testes não usam rede externa, não removem locks preexistentes e não escrevem fora do root temporário, exceto pela escrita deliberada em `/dev/full`, que não altera dados.
