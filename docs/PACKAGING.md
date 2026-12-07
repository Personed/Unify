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

A CI do Arch monta esse layout com os binários da compilação de teste, valida o lançador e executa o teste de inventário com o Pacman real e a CLI do diretório de staging. A instalação, a atualização, a remoção e a recuperação do serviço precisam ser exercitadas com o pacote final em ambiente descartável. A publicação também exige a decisão de licença e as evidências da candidata. [Checklist de release](RELEASE_CHECKLIST.md)
