# Lifecycle de AppImages gerenciadas — UNI-026

Estado: implementado para importação/remoção user e validado na evidência versionada em `project/evidence/uni026/`; limites e plataforma exata estão em [COMPATIBILITY.md](COMPATIBILITY.md).

## Modelo de posse

A descoberta passiva continua separada. Uma AppImage só vira gerenciada por importação explícita. A identidade operacional é o digest SHA-256 do arquivo, não o nome de exibição. O alvo usa provider `appimage`, escopo `user`, `owner_uid`, `native_id` igual ao digest hexadecimal e locator estável `managed/<digest>`.

A origem exata é preservada como `filehex:<hex lowercase dos bytes do caminho>` porque JSON exige UTF-8 e caminhos Unix podem conter bytes arbitrários. Caminho de exibição ou locator percent-encoded nunca é autoridade operacional.

Layout por usuário:

```text
~/.local/share/unify/appimages/<digest>/
  artifact.AppImage
  ownership.json
~/.local/share/unify/appimages/.mutations/
  <digest>-<pid>.json
~/.local/share/applications/unify-appimage-<prefixo>.desktop
```

`ownership.json` registra digest, origem hexadecimal, arquitetura ELF, UID, artifact e launcher. O launcher contém marcadores `X-Unify-Managed` e `X-Unify-Managed-Digest`. Um lançador preexistente que não comprove pertencer ao mesmo digest não é sobrescrito nem removido.

## Importação

1. O planejamento abre a origem com `O_NOFOLLOW` e `O_NONBLOCK`, exige arquivo regular e assinatura ELF/AppImage tipo 1 ou 2, lê arquitetura `x86_64`/`aarch64` e calcula SHA-256 sem executar o arquivo.
2. O plano carrega digest, origem exata, owner UID, efeitos de cópia byte a byte e criação de launcher pertencente à instalação.
3. A revalidação repete a inspeção/digest antes do despacho. O helper reabre a origem uma vez, calcula o digest, retrocede o mesmo descritor e copia para staging preservando o modo executável; assim uma substituição de caminho após a verificação não troca silenciosamente o conteúdo copiado. O artifact final é relido e precisa ter o mesmo digest.
4. O helper grava em staging dentro da raiz gerenciada, sincroniza arquivo/diretório, renomeia para a posição final e só então instala o launcher de forma atômica. Se já existir instalação íntegra do mesmo digest, o resultado é idempotente; conteúdo divergente falha sem sobrescrever.

## Remoção

A remoção exige `ownership.json` íntegro, digest do artifact e launcher pertencente ao mesmo digest quando presente. Somente artifact, ownership e launcher comprovadamente pertencentes são removidos. Dados pessoais, fontes descobertas, arquivos externos e conteúdo extra no diretório gerenciado são preservados; divergência externa exige reconciliação e não é apagada por semelhança de nome.

## Execução e autorização

Operações user usam as ações Polkit `dev.unify.operation.user.install/remove`; o serviço compara `owner_uid` com o UID Unix real do chamador. O executor do serviço não executa a AppImage e não usa timeout nem kill de uma mutação já iniciada. A unidade systemd precisa `PrivateTmp=false` porque o contrato endereça o arquivo byte-exato visível no `/tmp` compartilhado do chamador; o acesso ao artifact acontece no helper já reduzido ao UID proprietário. Ele invoca um helper estruturado como o usuário dono via `runuser`; argumentos são digest/origem/arquitetura validados, não shell nem caminho livre. Sucesso só vira `success_confirmed` após nova verificação de artifact/ownership/launcher ou ausência esperada.

O domínio de lock lógico é `appimage/user/<uid>`. Não há lock nativo porque não há gerenciador nativo de AppImage; a posse verificável do Unify é a autoridade apenas sobre os arquivos gerenciados importados. O helper mantém `.mutations/<digest>-<pid>.json` durante a mutação; após reinício do serviço, o reconciliador só espera quando o PID registrado ainda é o mesmo helper e o digest aparece em seus argumentos. Marcador de processo morto não prolonga `unknown`: a reconciliação usa o estado real do artifact/ownership/launcher. Não há rollback nem atomicidade além da troca de staging no mesmo sistema de arquivos.

## Limites desta fatia

UNI-026 cobre importação e remoção. Atualização recuperável é UNI-027. O helper não executa a AppImage durante descoberta, importação, verificação ou remoção. Instalações system/multiusuário não são anunciadas nesta fatia.
