# Bloqueadores e dependências

## Estado de referência

Esta lista acompanha a evolução a partir do commit `661f3eb252d4fff7c2e3d732d9470da0ca3768c3`, que fornece inventário somente leitura. A [CI remota dessa revisão](https://github.com/Personed/Unify/actions/runs/47041897502) passou nos cinco jobs da matriz. Esse resultado cobre build, verificações do backend, inventário nativo e a fixture Flatpak de inventário no Ubuntu; não cobre operações de escrita, GUI ou serviço privilegiado.

Issues são a lista operacional. [project/tasks.json](../project/tasks.json) define os critérios; [project/evidence.json](../project/evidence.json) registra evidências revisadas. Um impedimento de execução deve ser documentado sem transformar uma capacidade não verificada em capacidade concluída.

## Decisão de licença — mantenedor

Não há licença escolhida para o projeto na baseline. O mantenedor precisa registrar sua decisão e autorizar os textos e metadados correspondentes antes da publicação dos artefatos e da adoção na ISO. Não selecionar uma licença unilateralmente nem inferi-la de projetos usados como referência.

**Tarefa:** [UNI-003](https://github.com/Personed/Unify/issues?q=UNI-003). **Impacto:** publicação dos artefatos e promoção da integração. **Trabalho que continua:** implementação, documentação, testes locais e preparação das receitas. **Saída exigida:** decisão rastreável do mantenedor e arquivos coerentes com ela.

## Rede e ambientes descartáveis

Testes locais anteriores receberam HTTP 403 do proxy ao buscar metadados Fedora/Arch. Isso descreve a política de rede daquela instância; não é evidência de falha da CI remota, cujo run acima passou. Acesso a inventário em uma imagem base também não comprova que novas dependências possam ser instaladas nesse ambiente.

**Tarefa:** [UNI-004](https://github.com/Personed/Unify/issues?q=UNI-004). **Saída exigida:** ambiente autorizado com acesso aos destinos necessários, ferramentas e serviços, configuração reproduzível e preflight útil. Se a política local impedir os acessos, usar um runner/VM autorizado; não desativar verificações de integridade nem tentar evasão da política. Registrar separadamente indisponibilidade de rede, falta de capacidade de montagem e indisponibilidade de serviços.

Nenhum teste usa o PC principal do mantenedor nesta etapa. Ryzen 5 4600G, 16 GB de RAM e Radeon RX 580 8 GB são referência de hardware futura. Testes agora usam VMs ou contêineres descartáveis adequados ao cenário. Acesso a hardware ou contratação de infraestrutura depende da autorização vigente.

## Serviços reais e operações de escrita

O serviço privilegiado D-Bus/Polkit/systemd e as operações de gerenciamento ainda não estão implementados na baseline. Testes de parser, mocks e inventário não concluem essa entrega. São necessários ambientes com serviços reais para validar autorização concedida, negada e cancelada, sessões diferentes, locks, reinício e recuperação.

**Tarefas relacionadas:** [UNI-018](https://github.com/Personed/Unify/issues?q=UNI-018), [UNI-020](https://github.com/Personed/Unify/issues?q=UNI-020), [UNI-021](https://github.com/Personed/Unify/issues?q=UNI-021), [UNI-026](https://github.com/Personed/Unify/issues?q=UNI-026), [UNI-027](https://github.com/Personed/Unify/issues?q=UNI-027). **Saída exigida:** evidência por provider, escopo e operação; estados e capacidades continuam indisponíveis até a implementação validada.

## Suporte e sistemas imutáveis

Detectar um nome de distribuição não confirma compatibilidade de escrita. Fedora Atomic, rpm-ostree e bootc não têm modelo qualificado nesta baseline. A matriz deve declarar quais sistemas, versões, arquiteturas e operações são alvo de cada perfil e recusar caminhos incompatíveis.

**Tarefas:** [UNI-005](https://github.com/Personed/Unify/issues?q=UNI-005), [UNI-012](https://github.com/Personed/Unify/issues?q=UNI-012), [UNI-045](https://github.com/Personed/Unify/issues?q=UNI-045). **Saída exigida:** [matriz de compatibilidade](COMPATIBILITY.md) com evidências específicas, sem extrapolar inventário para lifecycle.

## Registro de fontes e padrões de distribuição

A v1 completa requer pelo menos 50 aplicativos oficiais distintos verificados no registro. A integração Link-OS precisa definir e testar suas fontes habilitadas, regras de escolha, escopos e atualização do próprio Unify via pacman. Curadoria de identidade não substitui verificações de origem, integridade ou posse.

**Tarefas:** [UNI-024](https://github.com/Personed/Unify/issues?q=UNI-024), [UNI-043](https://github.com/Personed/Unify/issues?q=UNI-043). **Saída exigida:** registro e política de fontes validados para o perfil, com preferências do usuário preservadas e falhas de verificação tratadas.

## GUI, pacotes e composição Link-OS

A GUI depende de contratos de backend validados. O pacote experimental do Link-OS é uma CLI fixada em commit e testada em contêiner; a integração gráfica, a mídia live e o sistema instalado ainda precisam de validação. Instalar o pacote Unify pelo pacman não comprova que o Unify instala aplicativos.

**Tarefas:** [UNI-030](https://github.com/Personed/Unify/issues?q=UNI-030), [UNI-031](https://github.com/Personed/Unify/issues?q=UNI-031), [UNI-032](https://github.com/Personed/Unify/issues?q=UNI-032), [UNI-038](https://github.com/Personed/Unify/issues?q=UNI-038), [UNI-043](https://github.com/Personed/Unify/issues?q=UNI-043). **Saída exigida:** gates do [contrato Link-OS](LINK_OS_INTEGRATION.md), incluindo SHA Unify, SHA Link-OS e hash ISO nas evidências.

As tarefas [LOS-036](https://github.com/Personed/Link-OS/issues/36), [LOS-037](https://github.com/Personed/Link-OS/issues/37) e [LOS-038](https://github.com/Personed/Link-OS/issues/38) já acompanham auditoria, pacote e adoção gráfica na distro. Permanecem opcionais para a primeira ISO conforme o planejamento existente; alterar essa relação exige decisão de escopo do mantenedor.

## Publicação e promoção

Faltam qualificação dos artefatos, revisão de segurança e decisão final para os perfis de integração e v1 completo. Um checklist escrito ou uma issue encerrada não substitui essas evidências.

**Tarefas:** [UNI-039](https://github.com/Personed/Unify/issues?q=UNI-039), [UNI-040](https://github.com/Personed/Unify/issues?q=UNI-040), [UNI-041](https://github.com/Personed/Unify/issues?q=UNI-041), [UNI-042](https://github.com/Personed/Unify/issues?q=UNI-042), [UNI-044](https://github.com/Personed/Unify/issues?q=UNI-044), [UNI-045](https://github.com/Personed/Unify/issues?q=UNI-045), [UNI-046](https://github.com/Personed/Unify/issues?q=UNI-046), [UNI-047](https://github.com/Personed/Unify/issues?q=UNI-047). **Saída exigida:** [checklist](RELEASE_CHECKLIST.md) aplicável concluído com evidências revisadas e autorização de publicação/promoção pelo fluxo vigente.
