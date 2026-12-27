# Política de privacidade

[English](PRIVACY.md)

A Arcádia não tem contas próprias, anúncios nem telemetria. Sua biblioteca, horas, notas e configurações ficam no seu computador. Esta página lista tudo o que o app manda pela rede.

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
| [PCGamingWiki](https://www.pcgamingwiki.com) | O jogo que você está comparando | Quando você compara as cópias de um jogo |
| O servidor da Arcádia, que manda um e-mail ao mantenedor | O que você escrever em **Relatar um problema**, o contato se você preencher, as versões do app e do Windows e os últimos erros, sem a sua pasta de usuário | Só quando você envia um relato. A tela mostra tudo antes |

Toda conexão também mostra o seu endereço IP ao outro lado, como qualquer acesso à internet. O servidor da Arcádia não grava quem pediu dados de jogos; o endereço só fica na memória, pelo tempo que o limite de pedidos precisa. Os relatos não ficam guardados no servidor: veja [o guia do servidor](server/README.pt-BR.md).

As senhas são digitadas na página da própria loja e nunca chegam à Arcádia. Os tokens de login ficam no Gerenciador de Credenciais do Windows.

## Apagar seus dados

Desconecte uma loja em **Integrações** para remover o login dela. Desinstale a Arcádia nas configurações do Windows. A biblioteca fica em `%APPDATA%\io.github.collombaro.arcadia`; apague essa pasta para removê-la.

## Contato

Abra uma [issue](../../issues) ou use **Relatar um problema** no app.
