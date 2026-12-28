# Arcádia

[English](README.md)

Um lugar só para os jogos que você tem em lojas como Steam, GOG e Epic, e para os avulsos. App para Windows feito com Tauri, Rust, React e SQLite, com a interface em vários idiomas.

![Tela inicial com o último jogo, uma nota de onde você parou e os downloads recentes](docs/images/home.pt-BR.jpg)

![Biblioteca com as capas de jogos de várias lojas](docs/images/library.pt-BR.jpg)

As imagens usam uma biblioteca fictícia. Veja mais no [site da Arcádia](https://arcadia-app.pages.dev).

## O que faz

- Junta as lojas numa biblioteca só, agrupando edições do mesmo jogo e mostrando o que foi comprado duas vezes.
- Abre os jogos, conta o tempo e pergunta onde você parou.
- Instala, atualiza, verifica e desinstala, com fila de downloads e horário para baixar.
- Guarda saves antes de desinstalar e leva um save de uma loja para outra.
- Traz coleções, favoritos e ocultos de outros programas de biblioteca.
- Mostra o que os donos de um jogo instalado anunciaram na Steam.
- Se você ligar, mostra no Discord o jogo aberto.
- Lista os mods já instalados num jogo.
- Guarda instaladores sem DRM e chaves ainda não usadas, avisa o que saiu da biblioteca e anota gastos.

O que cada loja permite varia. As notas de cada versão dizem o que é novo, quais são os limites e o que ainda não foi testado.

## Instalar

Baixe o instalador na [página de versões](../../releases), ou gere o seu como descrito abaixo. Precisa do Windows 10 ou mais novo.

## Primeiros passos

1. Em **Integrações**, clique em Conectar em cada loja. A janela de login é a da própria loja.
2. Gêneros, capas e duração vêm do IGDB pelo servidor da Arcádia; se preferir a sua chave, crie uma [aplicação na Twitch](https://dev.twitch.tv/console/apps).
3. Clique num jogo para jogar, instalar, comparar as cópias ou gerenciar.

Os saves são localizados com o manifesto do [Ludusavi](https://github.com/mtkennerly/ludusavi-manifest). Os dados técnicos vêm das lojas e, quando disponível, do [PCGamingWiki](https://www.pcgamingwiki.com).

## Desenvolver no Windows

Precisa de [Rust](https://rustup.rs) (toolchain MSVC), da versão LTS do [Node.js](https://nodejs.org) e das Build Tools do Visual Studio com a carga "Desenvolvimento para desktop com C++". O app usa o WebView2, que já vem no Windows.

```powershell
npm install
npm run tauri dev      # abre o app com recarga automática
npm test               # testes do backend
npm run tauri build    # gera o instalador em src-tauri/target/release/bundle/nsis
```

`npm run sidecars` baixa as ferramentas das lojas com versão e SHA-256 fixados em `scripts/fetch-sidecars.mjs`. Os comandos acima já fazem isso.

Os comentários e as mensagens de erro do código são em português; as mensagens de commit, em inglês. Para mandar uma mudança, leia [CONTRIBUTING.pt-BR.md](CONTRIBUTING.pt-BR.md).

## Onde fica cada coisa

| Pasta | O que tem |
| --- | --- |
| `src/` | Interface em React. `lib/api.ts` lista os comandos do backend |
| `src-tauri/src/` | Backend em Rust |
| `src-tauri/migrations/` | Esquema do banco. Mudanças entram como arquivo novo |
| `scripts/` | Download das ferramentas das lojas |
| `server/` | Servidor que guarda a chave do IGDB e manda os relatos de problema por e-mail ([como publicar](server/README.pt-BR.md)) |

Os dados ficam em `%APPDATA%\io.github.collombaro.arcadia`. Os logins vão para o Gerenciador de Credenciais do Windows. As ferramentas das lojas leem o token de um arquivo, que só existe enquanto elas rodam (`src-tauri/src/session.rs`).

### Arcádia Dev

```powershell
npm run build:dev-app
```

Gera um segundo app, "Arcadia Dev", com ícone, banco e logins próprios, que pode ficar instalado ao lado da versão normal. Só nele (e no `tauri dev`) existem:

```powershell
arcadia.exe --diagnostico resultado.json   # confere a instalação sem abrir a janela
arcadia.exe --exemplo                      # abre com uma biblioteca fictícia
```

### Arcádia Teste

```powershell
npm run build:clean-app
```

Gera a mesma versão que o usuário recebe, sem as ferramentas de desenvolvimento, mas com banco e logins próprios. Serve para testar a primeira abertura sem mexer nos dados da versão normal.

## Assinatura de código

As versões assinadas usam assinatura de código gratuita fornecida pela [SignPath.io](https://about.signpath.io), com certificado da [SignPath Foundation](https://signpath.org). Uma versão sem assinatura diz isso nas notas dela. Os instaladores assinados são gerados pelo GitHub Actions a partir deste repositório ([workflow](.github/workflows/installer.yml)), e cada assinatura é aprovada à mão.

- Autores e revisores: [Collombaro](https://github.com/Collombaro)
- Aprovadores: [Collombaro](https://github.com/Collombaro)

## Privacidade

A Arcádia não tem telemetria. Veja na [política de privacidade](PRIVACY.pt-BR.md) tudo o que ela manda pela rede.

## Licença

GPLv3 ou posterior. Veja [LICENSE](LICENSE). As ferramentas das lojas que acompanham o app, como [Legendary](https://github.com/legendary-gl/legendary), [gogdl](https://github.com/Heroic-Games-Launcher/heroic-gogdl) e [Nile](https://github.com/imLinguin/nile), são projetos separados, com as próprias licenças. A instalação grava, na pasta do app, a licença em `LICENSE.txt` e os avisos de terceiros em `THIRD-PARTY-NOTICES.txt`, com o código-fonte de cada ferramenta.

Copyright © 2026 Collombaro. A licença não cobre os nomes "Arcádia" e "Arcadia" nem o ícone: uma versão modificada precisa dos próprios. Veja [autoria, nome e ícone](TRADEMARKS.pt-BR.md).
