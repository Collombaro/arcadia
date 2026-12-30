# Política de privacidade

[English](PRIVACY.md)

A Arcádia não tem contas próprias, anúncios nem telemetria. Sua biblioteca, horas, notas e configurações ficam no seu computador. Esta página lista tudo o que o app e o site mandam pela rede.

Última atualização: 28 de dezembro de 2026.

## Quem responde

A Arcádia é um projeto pessoal, sem fins lucrativos, mantido por [Collombaro](https://github.com/Collombaro), no Brasil. Para assuntos de privacidade, escreva para [procollombaro@gmail.com](mailto:procollombaro@gmail.com).

## O que sai do seu computador

| Para quem | O quê | Quando |
| --- | --- | --- |
| As lojas que você conectar (como Steam, GOG, Epic, Amazon Games, itch.io) | Seu login e os pedidos da biblioteca, conquistas e downloads | Depois que você conecta a loja |
| O servidor da Arcádia, que pergunta ao [IGDB](https://www.igdb.com) | Títulos e números dos jogos nas lojas, para trazer gêneros, capas e tempo de jogo | Quando a biblioteca é atualizada. Com a sua chave da Twitch, o app pergunta direto ao IGDB |
| Servidores de imagens das lojas e do IGDB | O endereço de cada capa ou imagem | Quando o app a mostra pela primeira vez |
| [GitHub](https://github.com/Collombaro/arcadia/releases) | Um pedido pela última versão da Arcádia e, se você mandar atualizar, o download do instalador | Ao abrir o app. Dá para desligar em **Configurações** |
| [GitHub](https://github.com/mtkennerly/ludusavi-manifest) | Um download da lista pública de onde ficam os saves | Quando você usa os recursos de save |
| A Steam | O número do jogo na Steam ou, para um jogo de outra loja, o nome dele | Quando você abre **O que mudou** ou os requisitos de um jogo |
| O Discord aberto no seu PC, que o mostra no seu perfil | O nome do jogo e a hora em que ele abriu | Só com o status ligado em **Configurações** |
| A Steam | Os números dos itens da Oficina instalados, para saber os nomes | Quando você abre **Mods** num jogo |
| [Nexus Mods](https://www.nexusmods.com) | A sua chave do Nexus, a versão da Arcádia e o mod que você mandou baixar; e um pedido da lista de jogos deles | Ao conectar o Nexus, quando você clica em **Mod Manager Download** no site e ao procurar mods de um jogo lá |
| [PCGamingWiki](https://www.pcgamingwiki.com) | O jogo que você está comparando | Quando você compara as cópias de um jogo |
| O servidor da Arcádia, que manda um e-mail ao mantenedor | O que você escrever em **Relatar um problema**, o contato se você preencher, as versões do app e do Windows e os últimos erros, sem a sua pasta de usuário | Só quando você envia um relato. A tela mostra tudo antes |

Toda conexão também mostra o seu endereço IP ao outro lado, como qualquer acesso à internet. O servidor da Arcádia não grava quem pediu dados de jogos; o endereço só fica na memória, pelo tempo que o limite de pedidos precisa. Os relatos não ficam guardados no servidor: veja [o guia do servidor](server/README.pt-BR.md).

As senhas são digitadas na página da própria loja e nunca chegam à Arcádia. Os tokens de login e a chave do Nexus ficam no Gerenciador de Credenciais do Windows.

## O site

O [site](https://arcadia-app.pages.dev) é hospedado na Cloudflare, que recebe o seu endereço IP para entregar as páginas. Ele não tem anúncios nem contagem de visitantes. O formulário de contato manda ao mantenedor o seu e-mail e a mensagem. Para limitar abusos, o site guarda um código calculado a partir do seu IP, que muda todo dia e é apagado depois.

## Para que servem e quem recebe

Os dados de jogos são usados para mostrar a biblioteca. Os relatos e as mensagens são usados só para responder e corrigir problemas. Nada é vendido nem usado em publicidade.

Para isso, o projeto usa a Cloudflare (site e servidor) e o Resend (envio dos e-mails), e os e-mails ficam na caixa de correio do mantenedor. Essas empresas podem tratar os dados fora do Brasil.

Os relatos e as mensagens são apagados em até 12 meses, ou antes, se você pedir.

## Seus direitos

Pela Lei Geral de Proteção de Dados (LGPD), você pode perguntar o que o projeto tem sobre você, pedir uma cópia, a correção ou a exclusão, escrevendo para o e-mail acima. Você também pode reclamar à [ANPD](https://www.gov.br/anpd).

## Apagar seus dados

Desconecte uma loja em **Integrações** para remover o login dela. Desinstale a Arcádia nas configurações do Windows. A biblioteca fica em `%APPDATA%\io.github.collombaro.arcadia`; apague essa pasta para removê-la.

## Contato

Escreva para [procollombaro@gmail.com](mailto:procollombaro@gmail.com) ou use **Relatar um problema** no app. Para assuntos sem dados pessoais, há também as [issues](../../issues), que são públicas.
