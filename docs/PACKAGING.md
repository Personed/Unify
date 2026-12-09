# Preparação de pacotes Linux

Em um ambiente descartável, instale as dependências de build adotadas pela CI da distribuição e compile os quatro binários a partir do commit escolhido. [Configuração da CI](../ci/container.sh)

```sh
cargo build --locked --release -p unify-cli -p unify-gui -p unify-ipc \
  --bin unify --bin unify-gui --bin unifyd --bin unify-appimage-helper
stage_dir=$(mktemp -d)
bash packaging/stage.sh target/release "$stage_dir"
```

O diretório recebe os arquivos do pacote sob `usr/`. O comando roda como usuário comum e requer um destino existente e vazio.

| Caminho no pacote | Componente |
| --- | --- |
| `/usr/bin/unify` e `/usr/bin/unify-gui` | CLI e interface gráfica |
| `/usr/bin/unifyd` e `/usr/bin/unify-appimage-helper` | Serviço de sistema e helper de AppImage |
| `/usr/lib/systemd/system/unifyd.service` | Unidade do serviço |
| `/usr/share/dbus-1/system.d/dev.unify.Manager1.conf` | Política do barramento de sistema |
| `/usr/share/polkit-1/actions/dev.unify.policy` | Ações de autorização |
| `/usr/share/applications/dev.unify.Unify.desktop` | Lançador da interface |

A matriz do backend valida o lançador e executa o inventário com o Pacman real e a CLI do diretório de staging no Arch.

## Pacote nativo do Arch

Em Arch Linux x86_64, prepare um diretório de build a partir de uma revisão Git e compile como usuário comum com `makepkg`. Instale `base-devel`, Python 3.11 ou superior e as dependências da receita do pacote no ambiente descartável.

```sh
work=$(mktemp -d)
python3 packaging/arch/prepare.py HEAD "$work/bundle"
(cd "$work/bundle" && makepkg)
```

A preparação gera o `PKGBUILD` com a versão do Cargo, o commit exato e o SHA-256 do arquivo-fonte. O Cargo baixa as dependências do lockfile na preparação e compila os quatro executáveis em modo release com o lockfile e a rede congelados. O pacote inclui o registro do ambiente de build gerado pelo `makepkg`.

O workflow **Unify Arch package** roda quando um PR altera arquivos de empacotamento. Para executar o mesmo teste manualmente, use a opção **Compilar e testar o pacote nativo do Arch** do workflow **Unify backend**.

O teste gera uma chave OpenPGP descartável e usa um repositório local com assinatura obrigatória para pacotes e índices. O Pacman deve recusar o pacote sem assinatura, instalar a cópia assinada e atualizar para uma revisão superior pelo mesmo repositório. O teste registra os hashes dos pacotes, dos índices e das assinaturas, verifica os arquivos atribuídos ao pacote e confere a preservação do banco do usuário após a atualização e a remoção.

A atualização de teste usa os mesmos binários. AppStream, migração de uma versão anterior do Unify e ciclo de vida do serviço em VM permanecem etapas da qualificação. A publicação depende da decisão da licença e das evidências da candidata. [Checklist de release](RELEASE_CHECKLIST.md)
