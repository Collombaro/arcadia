# Arcádia

[English](README.md)

Um lugar só para os jogos da Steam, GOG, Epic, Amazon Games e itch.io, e para os avulsos. App para Windows feito com Tauri 2, Rust, React e SQLite.

As telas estão no [site da Arcádia](https://arcadia-app.pages.dev).

## O que faz

- Junta as lojas numa biblioteca só, agrupando edições do mesmo jogo, com a tela de Duplicados e o "Já tenho?".
- Abre os jogos, conta o tempo e pergunta onde você parou.
- Instala, atualiza, verifica e desinstala, com fila de downloads e horário para baixar.
- Guarda saves antes de desinstalar e leva um save de uma loja para outra.
- Guarda instaladores sem DRM da GOG e chaves ainda não usadas, avisa o que saiu da biblioteca e anota gastos.

A versão 1 ainda está em teste: parte dessas funções não foi conferida com jogos reais.

## Instalar

Baixe o instalador na página de releases, ou gere o seu como descrito abaixo. O Windows 10 ou 11 é necessário.

## Primeiros passos

1. Em **Integrações**, clique em Conectar em cada loja. A janela de login é a da própria loja.
2. Gêneros, capas e duração vêm do IGDB pelo servidor da Arcádia; se preferir a sua chave, crie uma [aplicação na Twitch](https://dev.twitch.tv/console/apps).
3. Clique num jogo para jogar, instalar, comparar as cópias ou gerenciar.

Os saves são localizados com o manifesto do [Ludusavi](https://github.com/mtkennerly/ludusavi-manifest) e os dados de DRM vêm do [PCGamingWiki](https://www.pcgamingwiki.com), quando ele responde ao app.

## Desenvolver no Windows

Precisa de [Rust](https://rustup.rs) (toolchain MSVC), [Node.js](https://nodejs.org) 22.12 ou mais novo e das Build Tools do Visual Studio com a carga "Desenvolvimento para desktop com C++". O WebView2 já vem no Windows 10 e 11.

```powershell
npm install
npm run tauri dev      # abre o app com recarga automática
npm test               # testes do backend
npm run tauri build    # gera o instalador em src-tauri/target/release/bundle/nsis
```

`npm run sidecars` baixa Legendary, gogdl e Nile com versão e SHA-256 fixados em `scripts/fetch-sidecars.mjs`. Os comandos acima já fazem isso.

## Onde fica cada coisa

| Pasta | O que tem |
| --- | --- |
| `src/` | Interface em React. `lib/api.ts` lista os comandos do backend |
| `src-tauri/src/` | Backend em Rust |
| `src-tauri/migrations/` | Esquema do banco. Mudanças entram como arquivo novo |
| `scripts/` | Download das ferramentas das lojas |
| `server/` | Servidor que guarda a chave do IGDB e manda os relatos de problema por e-mail ([como publicar](server/README.pt-BR.md)) |

Os dados ficam em `%APPDATA%\io.github.collombaro.arcadia`. Os logins vão para o Gerenciador de Credenciais do Windows. Legendary, gogdl e Nile leem o token de um arquivo, que só existe enquanto eles rodam (`src-tauri/src/session.rs`).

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

## Licença

GPLv3 ou posterior. Veja [LICENSE](LICENSE). Legendary, gogdl e Nile são projetos separados, com as próprias licenças GPLv3.
