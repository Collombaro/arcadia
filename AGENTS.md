# AGENTS.md

As regras deste repositório estão no [CLAUDE.md](CLAUDE.md) e valem para qualquer agente. O caminho de uma mudança até a `develop` está em [CONTRIBUTING.pt-BR.md](CONTRIBUTING.pt-BR.md). Leia os dois antes de editar ou revisar.

## Code Review Rules

Escreva os comentários em português. Aponte o que quebra o app ou expõe a pessoa, com o arquivo, a linha e como acontece. Estilo e formatação já são conferidos pelo `npm run verificar`.

Trate como grave:

- Segredo, token, senha ou dado pessoal no código, em log, em mensagem de erro, em teste ou em print.
- Token gravado fora do cofre, ou arquivo de token que continua no disco depois que a ferramenta da loja termina.
- Caminho ou nome vindo de loja, manifesto ou arquivo importado usado em disco sem validação, ou exclusão fora da pasta esperada.
- Processo externo chamado por uma linha de shell montada com dado de fora.
- Migração publicada editada, removida ou renumerada, e mudança que perca saves, horas ou a biblioteca de quem atualiza.
- Permissão do Tauri ou CSP mais aberta sem motivo explicado.
- Ação que grave na conta da pessoa numa loja sem ela pedir.
- Pull request para a `main` que não seja lançamento nem `hotfix`.
