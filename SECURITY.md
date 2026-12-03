# Segurança do Unify

## Fronteiras da primeira fase

- A CLI exige um usuário comum com UID e GID reais e efetivos iguais. O processo escreve no inventário do usuário. As consultas aos gerenciadores são de leitura.
- Comandos nativos usam executáveis absolutos em `/usr/bin`, argumentos fixos, locale `C` e execução direta. Nomes de pacotes, catálogos e caminhos encontrados são dados.
- O scanner de AppImages lê 11 bytes de arquivos regulares. Ignora symlinks na entrada, abre com `O_NOFOLLOW` e `O_NONBLOCK`, e valida o tipo após a abertura. Ele não executa, monta, extrai ou modifica o arquivo.
- Catálogos podem conter dados incorretos. DTD está desabilitada no XML e o tamanho descompactado é limitado. A saída de texto escapa caracteres de controle. IDs automáticos servem ao inventário.
- O SQLite usa arquivo privado do usuário, rejeita links simbólicos no arquivo final, valida proprietário e permissões e desabilita `trusted_schema`. Mantenha o banco em um diretório sob controle do usuário. O inventário pode conter nomes de software e caminhos pessoais.
- Os providers desta fase têm somente a capability de inventário. Instalação, atualização, manutenção e remoção ainda não têm métodos expostos.

## Critérios para operações futuras

O processo de inventário permanecerá sem elevação. Operações que exigirem poderes de sistema passarão por um componente de autorização separado, com IPC tipado, validação de origem e de instalação nativa, revalidação após aquisição dos locks e registro de decisões. Pacotes e AppImages só poderão ser removidos por uma evidência verificável de posse e uma seleção explícita. Dados do usuário serão preservados por padrão. Uma ação futura que os afete terá consentimento específico e critérios de recuperação. A execução deverá usar a transação da ferramenta nativa quando ela existir.

## Relato

Use o canal privado de vulnerabilidades do repositório se estiver habilitado. Inclua versão ou commit, distribuição, pré-condições, reprodução e impacto. Evite postar detalhes exploráveis ou caminhos pessoais em issues públicas.
