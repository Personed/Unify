# Linha de base de desempenho do Unify

A [UNI-032](https://github.com/Personed/Unify/issues/32) mede a inicialização da CLI, o scan, a busca e o custo do observador opcional. Esta etapa usa inventários reproduzíveis no Linux, com metas provisórias para uma amostra de até 500 AppImages.

## Protocolo

Em um checkout limpo do código a medir, use Python 3.11 ou posterior e um compilador C disponível como `cc`. Compile a CLI em release.

```sh
cargo build --locked --release -p unify-cli --bin unify
python3 scripts/benchmark_inventory.py \
  --binary target/release/unify \
  --commit "$(git rev-parse HEAD)" > cli-baseline.json
```

O script cria 50 e 500 AppImages sintéticas em diretórios temporários, com HOME, diretórios XDG e bancos SQLite isolados. Ele só consulta os providers nativos detectados no sistema. O JSON registra as fontes e o número de instalações encontradas para interpretar diferenças entre ambientes. A execução para se o contrato da CLI, a integridade do inventário, o resultado da busca ou o estado do observador divergirem do esperado.

Cada amostra lança um processo novo. No cenário frio, o banco ainda precisa ser criado. No cenário quente, ele já contém o inventário produzido pelo scan inicial. O cache do sistema operacional segue ativo nos dois cenários. O `doctor` mede a inicialização da CLI junto da verificação de integridade. O observador usa três intervalos de dois segundos por amostra, sem mudanças nas fontes. A CPU do `watch` inclui o scan inicial e os três ciclos de observação.

O relatório inclui dez amostras de cada comando e três janelas do observador por tamanho de inventário. Cada amostra registra tempo de parede, tempo de CPU e pico de RSS reportados para a invocação. O auxiliar em C usa `wait4` em um processo leve para evitar que o pico de memória do Python seja atribuído à CLI. A mediana e o p95 de ordem mais próxima são calculados a partir dos valores brutos. Com dez ou três amostras, o p95 corresponde ao maior valor medido.

## Metas propostas

| Métrica | Limite proposto para o p95 |
| --- | ---: |
| Tempo de parede do `doctor` frio ou quente | 50 ms |
| Tempo de parede do scan frio ou quente | 500 ms |
| Tempo de parede da busca no banco populado | 100 ms |
| CPU do observador na janela de seis segundos | 200 ms |
| Pico de RSS por invocação | 64 MiB |

As metas aguardam revisão e medição em ambiente representativo. A aprovação da UNI-032 também depende de observar uma sessão gráfica ociosa e de confirmar os números em armazenamento e inventários próximos dos ambientes de uso. O hardware Ryzen 5 4600G, 16 GB de RAM e RX 580 segue reservado à validação futura.

## Primeira coleta em tmpfs

Executada em 7 de dezembro de 2026 em contêiner Debian 13 x86_64, kernel `6.18.64`, sobre AMD EPYC 9V74 com 9 CPUs lógicas visíveis e 9,73 GiB de memória reportados em `/proc/meminfo`. O inventário ficou em tmpfs. O build release `unify-cli 0.1.0` foi produzido a partir de `e829e6973ab2d9fbde6aba4dc3c51c5b4f1418c5`. [Amostras brutas e SHA-256 do executável](../project/evidence/uni032/cli-baseline.json)

| Métrica | 50 AppImages · mediana / p95 | 500 AppImages · mediana / p95 |
| --- | ---: | ---: |
| Inicialização com `doctor` frio (ms) | 2,22 / 3,70 | 2,22 / 2,50 |
| Inicialização com `doctor` quente (ms) | 1,71 / 3,34 | 2,60 / 3,21 |
| Scan frio (ms) | 11,18 / 14,12 | 14,83 / 17,61 |
| Scan quente (ms) | 10,86 / 13,38 | 14,72 / 24,93 |
| Busca quente (ms) | 1,80 / 3,22 | 3,26 / 6,43 |
| CPU do observador (ms) | 17,48 / 19,66 | 35,19 / 40,79 |
| Maior p95 de RSS (MiB) | — / 6,24 | — / 6,90 |

APT e as fontes de lançadores responderam sem instalações no contêiner. O AppImage respondeu com todas as fixtures. Flatpak e Snap estavam indisponíveis. As seis janelas do observador terminaram com três ciclos e sem eventos ou reconciliações. Os resultados ficaram dentro das metas provisórias neste ambiente. A validação em sessão gráfica e a aprovação das metas seguem pendentes.

## Segunda coleta em ext4

A mesma CLI em release foi medida em um diretório temporário criado no volume ext4 do ambiente de trabalho. A segunda coleta manteve os tamanhos, as repetições e as fontes da primeira. Para reproduzir, defina `TMPDIR` como um diretório gravável no volume desejado antes de executar o benchmark. [Amostras brutas em ext4](../project/evidence/uni032/cli-baseline-ext4.json)

| Métrica | 50 AppImages · p95 | 500 AppImages · p95 |
| --- | ---: | ---: |
| Inicialização com `doctor` frio (ms) | 5,36 | 5,39 |
| Inicialização com `doctor` quente (ms) | 3,59 | 4,98 |
| Scan frio (ms) | 27,28 | 52,86 |
| Scan quente (ms) | 20,03 | 31,08 |
| Busca quente (ms) | 2,43 | 10,40 |
| CPU do observador (ms) | 55,85 | 40,58 |
| Maior p95 de RSS (MiB) | 6,25 | 7,29 |

Com 500 entradas, o p95 do scan frio foi de 52,86 ms nesta coleta e de 17,61 ms na coleta em tmpfs. A comparação registra duas rodadas na mesma máquina com o mesmo executável. Ambas mantiveram o cache do sistema ativo e ficaram dentro das metas provisórias.
