# Descoberta limitada de instalações manuais

A descoberta manual é passiva e somente leitura. Ela observa metadados e assinaturas, nunca executa `Exec`, `TryExec`, uma AppImage ou qualquer arquivo descoberto, e não concede posse nem autoriza remoção.

## Entradas desktop

O provider `desktop_entry` usa as raízes XDG de `applications` por escopo. Cada raiz precisa ser um diretório real; raízes symlink são rejeitadas. A varredura usa descritores com `NOFOLLOW`, não segue symlinks de diretório/arquivo e ignora FIFOs, sockets, dispositivos e outros arquivos especiais.

Limites de produção:

- até 64 raízes configuradas/resolvidas;
- profundidade máxima de 16 diretórios abaixo da raiz;
- até 4.096 diretórios distintos por raiz varrida;
- até 100.000 itens de árvore;
- até 20.000 arquivos `.desktop`;
- até 1 MiB por arquivo e 64 MiB agregados de conteúdo `.desktop`.

Exceder um limite falha a fonte de forma explícita. Arquivos malformados, duplicados de forma inválida, ocultos/`NoDisplay`, sem `Type=Application`, sem `Name` decodificável ou sem `Exec` não viram instalação. O conteúdo de `Exec` só é lido para verificar presença; caminhos e placeholders não são resolvidos nem executados.

O desktop-file ID é derivado do caminho relativo à raiz, com `/` convertido para `-`. A identidade canônica só usa um `launchable type="desktop-id"` exato e inequívoco do AppStream. Ambiguidade ou ausência de catálogo mantém identidade local não verificada. Essa evidência não comprova posse.

## AppImages descobertas

O provider `appimage` usa raízes configuradas ou os padrões de usuário `~/Applications`, `~/Downloads` e `~/.local/bin`. A varredura não é recursiva (profundidade 1), exige diretório real sem symlink na raiz e não segue symlinks de candidatos.

Limites de produção:

- até 64 raízes;
- até 100.000 itens avaliados;
- até 10.000 candidatos com extensão `.AppImage`;
- no máximo 11 bytes de cabeçalho por candidato e 110.000 bytes agregados de sondagem.

Somente arquivos regulares com assinatura ELF/AppImage tipo 1 ou 2 entram no inventário. A assinatura não certifica integridade, procedência nem validade do sistema de arquivos incorporado. Sem manifesto explícito, a identidade é local por caminho codificado byte a byte. Descoberta permanece separada da importação gerenciada de UNI-026 e não habilita remoção.
