# Serviço systemd e recuperação de execução

UNI-017 adiciona `unifyd`, o serviço mínimo de sistema para a fronteira privilegiada. UNI-020/UNI-021 conectam esse serviço aos executores Pacman e Flatpak; ele recebe submissões D-Bus autorizadas por Polkit, grava o journal, executa transações nativas permitidas e recupera estados interrompidos sem presumir sucesso.

## Serviço implementado

- Binário: `unifyd`; caminho da unidade: `/usr/bin/unifyd`.
- Barramento: `dev.unify.Manager1` no system bus, usando a política D-Bus de UNI-016 e `with_polkit_authorization`.
- Journal padrão: `/var/lib/unify/operations.sqlite3`; o modo de teste aceita um caminho posicional alternativo.
- Na inicialização, `recover_interrupted_operations` abre o journal e marca operações em `dispatching`/`provider_started` como `unknown` + `verifying`, com detalhe `processo interrompido antes do resultado`. Operações nesse estado permanecem bloqueando conflitos até reconciliação com o gerenciador nativo; o serviço não as transforma em sucesso nem repete escrita.
- A fila não pertence à conexão do cliente. Um cliente pode desconectar após a submissão; o registro persistido não é cancelado nem morto por causa disso. Depois que o Pacman inicia, a transação também não é morta por timeout, desconexão ou restart do serviço.
- `GetOperation` e leituras de inventário/CLI comuns não exigem root. Somente o serviço de sistema precisa de privilégio para consultar Polkit com detalhes e, futuramente, executar transações nativas.

## Unidade e fronteira

`systemd/unifyd.service` define `Restart=on-failure`, `RestartSec=2s`, `StateDirectory=unify` modo `0750`, `LogsDirectory=unify`, `UMask=0022`, `NoNewPrivileges`, restrições de kernel/cgroups/realtime e `LimitNOFILE=1024`. A máscara mantém as permissões convencionais dos gerenciadores nativos. O modo `0750` do diretório de estado protege o journal. Para os executores nativos, `PrivateTmp=false`, `ProtectSystem=false`, `ProtectHome=false` e `RestrictSUIDSGID=false` são exceções documentadas: Pacman/Flatpak system precisam escrever a base e preservar bits legítimos, enquanto Flatpak/AppImage user precisam gravar a instalação na home do próprio UID proprietário. `PrivateTmp` precisa ficar desabilitado porque uma importação AppImage endereça o arquivo byte-exato visível no `/tmp` compartilhado do chamador; o helper abre esse arquivo já como o UID proprietário, sem executá-lo. `KillMode=process` evita matar um Pacman filho em restart do serviço. A unidade não declara `User=root`; essa diretiva removeria `CAP_SETUID`, que o sandbox de download `alpm` do Pacman 7 exige. Root é o padrão do systemd.

Diagnósticos de cliente mapeiam serviço indisponível para `systemctl status unifyd`/`journalctl -u unifyd`, agente ausente para ativação do agente Polkit na sessão, negação para falta de permissão e cancelamento para ausência de enqueue. A GUI/CLI nunca deve ser instruída a rodar como root.

## Reprodução descartável usada

```sh
sudo install -m 0755 target/debug/unifyd /usr/bin/unifyd
sudo install -m 0644 systemd/unifyd.service /etc/systemd/system/unifyd.service
sudo install -m 0644 dbus/dev.unify.Manager1.conf /etc/dbus-1/system.d/dev.unify.Manager1.conf
sudo systemctl daemon-reload
sudo systemctl restart unifyd
```

Na VM Ubuntu 24.04 com systemd, system bus e Polkit reais, o serviço ficou `active`, registrou `unifyd journal recuperado` e `unifyd pronto`, aceitou uma submissão uid 1000 autorizada e produziu diagnóstico acionável quando parado. Para a prova de recuperação, uma operação persistida foi colocada artificialmente em `dispatching` e o serviço foi reiniciado; o journal registrou `operacoes_interrompidas=1` e a operação ficou `unknown`/`verifying` com detalhe de interrupção. Isso valida recuperação do journal. UNI-020 complementa a prova com uma transação Pacman real de 200 MiB: o processo principal foi morto durante `provider_transaction`, o Pacman continuou fora do controle do cliente/serviço e a reconciliação terminou `success_confirmed` somente após nova consulta nativa.
