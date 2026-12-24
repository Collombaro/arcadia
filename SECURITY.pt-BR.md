# Política de segurança

[English](SECURITY.md)

## Avisar uma vulnerabilidade

Não abra uma issue nem um pull request público. Use o formulário privado do GitHub: [**Report a vulnerability**](../../security/advisories/new). Só você e o mantenedor veem. Pode ser em português ou inglês.

Conte:

- a versão da Arcádia, que aparece na tela **Relatar um problema**;
- o que alguém conseguiria fazer com a falha e do que precisaria antes;
- os passos para reproduzir.

Nunca mande suas senhas, tokens, banco de dados ou registros com dados pessoais. Se um registro for necessário, tire antes nomes, e-mails e endereços.

A Arcádia é mantida por uma pessoa, no tempo livre, então não há prazo fixo de resposta. Espere a correção antes de publicar os detalhes. Se você quiser, seu nome entra nas notas da versão.

## Versões com correção

As correções entram só na versão mais recente.

## O que mais importa

- Exposição de logins, tokens ou chaves das lojas.
- Nome de jogo, resposta de loja, manifesto ou arquivo importado que execute um comando, ou que grave ou apague fora da pasta esperada.
- Página da internet que alcance os comandos do app.
- O servidor em `server/` revelar as chaves dele ou quem fez um pedido.

Falhas das próprias lojas devem ir para elas. Nas ferramentas que acompanham o app, avise o projeto de cada uma, e a nós também se a Arcádia piorar o problema.
