# Servidor da Arcádia

[English](README.md)

Guarda a chave do IGDB, que não pode ir dentro do app nem no repositório, e responde às três perguntas que o app faz: jogos pelo código da loja, jogos pelo nome e duração. Também manda por e-mail os problemas relatados no app. É um Cloudflare Worker com um Durable Object, tudo dentro do plano gratuito.

- **Uma chave para todos:** um objeto só fala com o IGDB, então o limite de 4 pedidos por segundo vale para todos os usuários somados.
- **Cache:** cada jogo fica guardado por 30 dias; o que o IGDB não conhece, por 7.
- **Limite por pessoa:** 60 pedidos por minuto. Cada pedido leva até 500 códigos ou 10 nomes.
- **Privacidade:** recebe o nome e o código dos jogos. Não grava quem pediu; o IP só fica na memória, pelo minuto do limite.
- **Relatos de problema:** vão por e-mail, pelo Resend, e não ficam guardados aqui. O endereço de quem recebe só existe como segredo do Worker. O limite é de 5 por pessoa e 80 no total por dia; para contar, cada pessoa vira um código que muda todo dia e é apagado no seguinte.

## Publicar

Precisa de Node.js 22.19 ou mais novo, de uma conta gratuita na [Cloudflare](https://dash.cloudflare.com/sign-up) e do Client ID e do Client Secret do [app da Twitch](https://dev.twitch.tv/console/apps).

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

`npx wrangler tail` mostra os erros enquanto acontecem. Depois de publicar, a pasta `node_modules` (uns 300 MB) pode ser apagada.

## Limites do plano gratuito

São 100 mil pedidos e 100 mil gravações por dia, somando todos, e 100 e-mails por dia no Resend. Passou disso, o app avisa e continua a busca outro dia, e nada é cobrado. Se alguém abusar do endereço, a proteção por IP da Cloudflare só existe com domínio próprio.

O IGDB é gratuito para uso não comercial. Se a Arcádia um dia cobrar algo, é preciso [falar com eles](https://api-docs.igdb.com).

## Testar

```powershell
npm test
```

Roda o servidor de verdade no seu computador, contra um IGDB simulado.
