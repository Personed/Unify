# Lifecycle de AppImages gerenciadas — UNI-026/UNI-027

Estado: importação/remoção user validadas em `project/evidence/uni026/`; atualização recuperável user validada em `project/evidence/uni027/`. Limites e plataforma exata estão em [COMPATIBILITY.md](COMPATIBILITY.md).

## Modelo de posse

A descoberta passiva continua separada. Uma AppImage só vira gerenciada por importação explícita. A identidade operacional é o digest SHA-256 do arquivo, não o nome de exibição. O alvo usa provider `appimage`, escopo `user`, `owner_uid`, `native_id` igual ao digest hexadecimal e locator estável `managed/<digest>`.

A origem exata é preservada como `filehex:<hex lowercase dos bytes do caminho>` porque JSON exige UTF-8 e caminhos Unix podem conter bytes arbitrários. Caminho de exibição ou locator percent-encoded nunca é autoridade operacional.

Layout por usuário:

```text
~/.local/share/unify/appimages/<digest>/
  artifact.AppImage
  ownership.json
  backups/<digest-anterior>.AppImage   # somente após update schema 2
~/.local/share/unify/appimages/.mutations/
  <digest>-<pid>.json
~/.local/share/applications/unify-appimage-<prefixo-da-linhagem>.desktop
```

`ownership.json` registra digest, origem hexadecimal, arquitetura ELF, UID, artifact e launcher; schema, chave de linhagem, origem e metadados de backup inconsistentes tornam a posse inválida em vez de serem confiados. O launcher contém marcadores `X-Unify-Managed`, `X-Unify-Managed-App-Key` e `X-Unify-Managed-Digest`. Um lançador preexistente que não comprove pertencer à linhagem esperada não é sobrescrito nem removido.

## Importação

1. O planejamento abre a origem com `O_NOFOLLOW` e `O_NONBLOCK`, exige arquivo regular e assinatura ELF/AppImage tipo 1 ou 2, lê arquitetura `x86_64`/`aarch64` e calcula SHA-256 sem executar o arquivo.
2. O plano carrega digest, origem exata, owner UID, efeitos de cópia byte a byte e criação de launcher pertencente à instalação.
3. A revalidação repete a inspeção/digest antes do despacho. O helper reabre a origem uma vez, calcula o digest, retrocede o mesmo descritor e copia para staging preservando o modo executável; assim uma substituição de caminho após a verificação não troca silenciosamente o conteúdo copiado. O artifact final é relido e precisa ter o mesmo digest.
4. O helper grava em staging dentro da raiz gerenciada, sincroniza arquivo/diretório, renomeia para a posição final e só então instala o launcher de forma atômica. Se já existir instalação íntegra do mesmo digest, o resultado é idempotente; conteúdo divergente falha sem sobrescrever.

## Atualização recuperável

A atualização não infere versões nem compara nomes. O chamador precisa declarar o digest SHA-256 exato da nova AppImage e uma origem estruturada: arquivo local byte-exato ou URL HTTPS UTF-8 sem caracteres de controle. A URL é baixada por `/usr/bin/curl` com protocolo restrito a HTTPS; o artifact baixado só é aceito se o digest calculado for exatamente o digest planejado. Isso comprova integridade do artifact recebido, mas não autenticidade/procedência upstream nem assinatura do projeto AppImage.

Sequência do helper:

1. cria o marcador de mutação no início da operação e revalida ownership, UID, digest e launcher da versão ativa antes de copiar/baixar;
2. cria staging `.update-<atual>-<novo>-<pid>-<sufixo>` dentro da raiz gerenciada;
3. copia o arquivo local pelo descritor aberto ou baixa a URL HTTPS diretamente no staging;
4. relê o artifact staged e exige digest/arquitetura compatíveis;
5. copia a versão ativa verificada para `backups/<digest-anterior>.AppImage` no mesmo staging;
6. grava `ownership.json` schema 2 com `app_key` estável da linhagem, `updated_at`, `previous_digest` e `previous_artifact`;
7. move o staging completo para `managed/<digest-novo>` com `rename`, no mesmo sistema de arquivos;
8. substitui atomicamente o launcher estável da linhagem por um launcher que aponta para o novo artifact;
9. remove somente o diretório exato da versão anterior depois de comprovar que ele contém apenas os arquivos gerenciados esperados;
10. verifica novamente artifact/ownership/backup/launcher antes de reportar sucesso.

O `app_key` preserva a linhagem do primeiro digest importado; por isso o caminho do launcher permanece estável entre atualizações, enquanto `X-Unify-Managed-Digest` e `Exec` passam ao novo digest. O backup retém uma única versão anterior como evidência e insumo operacional interno. Esta fatia não oferece rollback automático nem comando público de rollback; rollback só poderá ser anunciado quando houver operação validada que restaure artifact, ownership e launcher com as mesmas garantias.

## Interrupção e limites de recuperação

Falha de download, artifact incompleto, digest divergente, arquitetura divergente, plano obsoleto ou disco cheio antes da troca terminam sem substituir a versão ativa; staging é removido quando o helper ainda consegue executar a limpeza. Restart do `unifyd` não mata uma mutação já iniciada: o helper continua como usuário dono e o serviço reconcilia pelo estado real quando retorna.

A troca de staging e a substituição do launcher são renomes atômicos individuais, mas a sequência inteira não é uma transação global do sistema de arquivos. Se o próprio helper ou a máquina for morto entre esses passos, pode restar versão anterior residual, launcher ainda apontando para o digest antigo ou staging órfão. O verificador reporta esse estado como divergente/parcial em vez de declarar sucesso; recuperação manual/reconciliação futura precisa preservar dados e não apagar conteúdo externo. Não prometemos atomicidade global.


## Remoção

A remoção exige `ownership.json` íntegro, digest do artifact e launcher pertencente ao mesmo digest quando presente. Somente artifact, ownership e launcher comprovadamente pertencentes são removidos. Dados pessoais, fontes descobertas, arquivos externos e conteúdo extra no diretório gerenciado são preservados; divergência externa exige reconciliação e não é apagada por semelhança de nome.

## Execução e autorização

Operações user usam as ações Polkit `dev.unify.operation.user.install/update/remove`; o serviço compara `owner_uid` com o UID Unix real do chamador. O executor do serviço não executa a AppImage e não usa timeout nem kill de uma mutação já iniciada. A unidade systemd precisa `PrivateTmp=false` porque o contrato endereça o arquivo byte-exato visível no `/tmp` compartilhado do chamador; o acesso ao artifact acontece no helper já reduzido ao UID proprietário. Ele invoca um helper estruturado como o usuário dono via `runuser`; argumentos são digest/origem/arquitetura validados, não shell nem caminho livre. Sucesso só vira `success_confirmed` após nova verificação de artifact/ownership/launcher ou ausência esperada.

O domínio de lock lógico é `appimage/user/<uid>`. Não há lock nativo porque não há gerenciador nativo de AppImage; a posse verificável do Unify é a autoridade apenas sobre os arquivos gerenciados importados. O helper mantém `.mutations/<digest>-<pid>.json` durante a mutação; após reinício do serviço, o reconciliador só espera quando o PID registrado ainda é o mesmo helper e o digest aparece em seus argumentos. Marcador de processo morto não prolonga `unknown`: a reconciliação usa o estado real do artifact/ownership/launcher. Não há rollback público nem atomicidade além dos renomes individuais no mesmo sistema de arquivos.

## Limites desta fatia

UNI-026 cobre importação/remoção e UNI-027 cobre atualização digest-fixada. O helper não executa a AppImage durante descoberta, importação, atualização, verificação ou remoção. Instalações system/multiusuário não são anunciadas nesta fatia. A atualização exige artifact completo de digest previamente conhecido; não há descoberta semântica de versões nem rollback automático/público.
