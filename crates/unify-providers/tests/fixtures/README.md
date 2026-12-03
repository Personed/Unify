# Fixtures de consultas

Os arquivos contêm registros sintéticos e estáveis nos formatos das consultas locais. Para obter amostras do próprio sistema, rode a consulta correspondente com `LC_ALL=C` e preserve os campos tabulados e vazios.

| Fixture | Consulta |
| --- | --- |
| `dpkg.tsv` | `dpkg-query -W -f='${Package}\t${Architecture}\t${Version}\t${db:Status-Status}\n'` |
| `rpm.tsv` | `rpm -qa --qf '%{NAME}\t%{ARCH}\t%{EPOCHNUM}\t%{VERSION}\t%{RELEASE}\n'` |
| `pacman.txt` | `pacman -Q --color never` |
| `flatpak.tsv` | `flatpak list --user --app --columns=ref,version,origin` |

A CI também exercita a saída real de cada query. O teste Flatpak cria, exporta e instala um aplicativo mínimo de teste em uma instalação do usuário isolada por `XDG_DATA_HOME`.
