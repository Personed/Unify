# Infraestrutura descartável e preflight

UNI-004 separa preparação de desenvolvimento/validação de qualquer publicação de produção. Os ambientes registrados em [ci/environments.json](../ci/environments.json) são descartáveis, somente de desenvolvimento e não autorizam publicação, uso do PC principal ou execução privilegiada de PRs não confiáveis.

## Ambientes registrados

A matriz de inventário usa imagens públicas versionadas por tag: Ubuntu 24.04, Debian 13 slim, Fedora 44, Arch Linux base e openSUSE Leap 16.0. O modo Ubuntu também monta uma fixture Flatpak real de usuário. Essas tags não são digests imutáveis; a referência exata usada em cada execução deve ser registrada nos logs do runner. Nenhum ambiente de serviço systemd/D-Bus/Polkit é declarado como capaz até que uma VM ou runner autorizado comprove essas capacidades.

## Preflight

Execute antes de operações longas:

```sh
python3 ci/preflight.py --distro ubuntu --network-probe --json-out /tmp/unify-preflight.json
```

O relatório JSON registra imagem/modo, ferramentas e versões, espaço livre, capacidades de sistema e probe de mirror. HTTP 403 é classificado como bloqueio de proxy ou mirror com mensagem explícita para respeitar a política de rede e usar ambiente autorizado; a ferramenta não tenta evasão. Ausência de ferramentas, pouco espaço e fase `production` também são bloqueios. A CI executa o preflight dentro de cada contêiner depois da instalação mínima e antes do download/toolchain Rust.

## Limites

- Contêineres de inventário provam consultas de leitura; não são evidência de lifecycle mutável, systemd, Polkit ou integração Link-OS.
- O probe de mirror é um diagnóstico de reachability naquele momento, não uma garantia de disponibilidade futura nem de assinatura/conteúdo.
- Runners privilegiados, quando necessários no futuro, devem usar código revisado e aprovação explícita; PRs não confiáveis não podem executar neles.
