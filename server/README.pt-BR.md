# Servidor da Arcádia

[English](README.md)

Guarda a chave do IGDB, que não pode ir dentro do app nem no repositório, e responde ao que o app pergunta sobre os jogos. Também manda por e-mail os problemas relatados no app. É um Cloudflare Worker com um Durable Object. O plano gratuito basta para rodar.

- **Uma chave para todos:** um objeto só fala com o IGDB, então o limite de pedidos dele vale para todos os usuários somados.
- **Cache:** cada jogo fica guardado por um tempo; o que o IGDB não conhece, por menos.
- **Limite por pessoa:** há um máximo de pedidos por minuto e de tamanho de cada um.
- **Privacidade:** recebe o nome e o código dos jogos. Não grava quem pediu; o IP só fica na memória, pelo tempo que o limite precisa.
- **Relatos de problema:** vão por e-mail, pelo Resend, e não ficam guardados aqui. O endereço de quem recebe só existe como segredo do Worker. Há um limite diário por pessoa e no total; para contar, cada pessoa vira um código que muda todo dia e é apagado no seguinte.

Os valores desses limites estão no começo de `src/index.js`.

## Publicar

Precisa da versão LTS do Node.js, de uma conta gratuita na [Cloudflare](https://dash.cloudflare.com/sign-up) e do Client ID e do Client Secret do [app da Twitch](https://dev.twitch.tv/console/apps).

```powershell
cd server
npm install
npx wrangler login                            # abre o navegador para autorizar
npx wrangler secret put TWITCH_CLIENT_ID      # cole o Client ID quando pedir
npx wrangler secret put TWITCH_CLIENT_SECRET  # cole o Client Secret quando pedir
npx wrangler deploy
```

O primeiro `secret put` pergunta se deve criar o Worker: responda que sim. O último comando mostra o endereço, como `https://arcadia.SEU-NOME.workers.dev`. Coloque-o em `SERVER`, no arquivo `src-tauri/src/metadata/igdb.rs`, e gere o app de novo. O endereço pode ser público.

Para receber os relatos de problema, que são opcionais, crie uma conta gratuita no [Resend](https://resend.com) **com o e-mail que vai recebê-los**. Sem domínio próprio, ele só entrega no e-mail da conta. Depois, crie uma chave com permissão só de envio e rode:

```powershell
npx wrangler secret put MAIL_KEY   # cole a chave do Resend
npx wrangler secret put REPORT_TO  # digite o e-mail da conta
```

Todo relato chega com `[Bug report Arcádia]` no começo do assunto, para o filtro do seu e-mail. Sem esses dois segredos, o app avisa que o envio está fora do ar e o resto funciona.

Para conferir:

```powershell
curl.exe -X POST https://arcadia.SEU-NOME.workers.dev/v1/search -H "content-type: application/json" -d '{\"titles\":[\"Portal 2\"]}'
```

`npx wrangler tail` mostra os erros enquanto acontecem. Depois de publicar, a pasta `node_modules` pode ser apagada.

## Limites do plano gratuito

A [Cloudflare](https://developers.cloudflare.com/workers/platform/limits/) e o [Resend](https://resend.com/pricing) têm limites diários, somando todos. Passou deles, o app avisa e continua a busca outro dia.

Antes de rodar o seu servidor, leia os [termos do IGDB](https://api-docs.igdb.com), principalmente para uso comercial.

## Testar

```powershell
npm test
```

Roda o servidor de verdade no seu computador, contra um IGDB simulado.
