# CLAUDE.md

Guia para agentes de IA e para quem contribui com a Arcádia: um app para Windows que junta as bibliotecas da Steam, GOG, Epic, Amazon Games e outras fontes. É software livre (veja [LICENSE](LICENSE)). O [README](README.pt-BR.md) explica o que o app faz.

Código, comentários, mensagens de erro e documentação são em português. Nomes de identificadores e mensagens de commit são em inglês. O que apresenta o projeto para fora (README, guia de contribuição, descrição do repositório e notas de versão) existe em inglês e português: mudou um, mude o outro. No README não entra nada que envelheça: número de versão, contagem, limite de terceiros, "em teste" ou lista fechada de lojas e idiomas. Isso vai nas notas de cada versão.

## Começar

Precisa de Rust estável, Node.js 22.12 ou mais novo e, no Windows, das Build Tools do Visual Studio (C++).

```sh
npm install
npm run tauri dev        # abre o app com recarga automática
npm run verificar        # tudo que precisa passar antes de um commit
npm run tauri build      # instalador em src-tauri/target/release/bundle/nsis
npm run build:dev-app    # "Arcadia Dev": banco, logins e ícone separados
npm run build:clean-app  # "Arcadia Teste"; procura builds em Arcadia-Teste-builds, na Área de Trabalho (scripts/pacote-de-teste.mjs)
npm run build:teste      # build rápida da Arcadia Teste, só para instalar por cima (scripts/build-teste.mjs)
```

No Ubuntu, `bash scripts/preparar-linux.sh` instala o necessário, inclusive para checar o código de Windows sem um Windows. O app só é suportado no Windows: passar no Linux não prova que funciona.

## Arquitetura

| Caminho | O que tem |
| --- | --- |
| `src/pages`, `src/components` | Interface em React e Tailwind |
| `src/lib/api.ts` | Única ponte com o backend (`invoke`) e os tipos das respostas |
| `src-tauri/src/commands.rs` | Comandos do Tauri |
| `src-tauri/src/stores/` | Integração com cada loja |
| `src-tauri/src/metadata/` | IGDB e PCGamingWiki |
| `src-tauri/src/session.rs`, `credentials.rs`, `login.rs` | Logins e cofre do sistema |
| `src-tauri/src/tools.rs` | Legendary, gogdl e Nile, chamados como processos separados |
| `server/` | Worker da Cloudflare: guarda a chave do IGDB e manda os relatos de problema por e-mail |
| `src-tauri/src/db.rs`, `src-tauri/migrations/` | SQLite e esquema |

Dados do usuário ficam na pasta de dados do app (`%APPDATA%`), e logins no Gerenciador de Credenciais do Windows. O servidor só recebe títulos e números de jogos, para buscar os dados deles, e os relatos que a pessoa manda.

## Convenções

- **Comando novo:** escreva em `commands.rs`, registre em `lib.rs` e exponha em `src/lib/api.ts`. Componentes não chamam `invoke` direto.
- **Textos da interface:** todo texto visível passa por `t("texto em português")` e ganha inglês e espanhol em `src/lib/locales/texts.ts`. O `npm run build` falha se faltar. Frases que vêm do Rust entram na lista `ENGINE` do mesmo arquivo, e essa o build não confere.
- **Erros:** use o `Error` de `error.rs`, com mensagem que a pessoa entenda e que diga o que fazer. Fora de testes, nada de `unwrap` em dado que vem de loja, arquivo ou rede.
- **Banco:** mudança de esquema é um arquivo novo em `migrations/`, com o próximo número, listado em `db.rs`. Migração publicada nunca é editada. Se dois branches usarem o mesmo número, o que entra depois renumera.
- **Código só de Windows:** fica atrás de `cfg(windows)` e precisa passar na checagem para Windows.
- **Testes:** ficam no próprio módulo (`mod tests`). Regra nova ou bug corrigido vem com teste. Teste não acessa rede, contas reais nem o cofre do sistema: use respostas de exemplo e o trait `Vault`.
- **Dependências:** prefira o que já existe. Uma nova precisa ter licença compatível com a GPLv3 e manutenção ativa, e vai com o lockfile atualizado.
- **Ferramentas das lojas:** versão e SHA-256 são fixos em `scripts/fetch-sidecars.mjs`. Ao atualizar, baixe do repositório oficial e confira o que mudou antes de trocar o hash.

## Interface

- Nenhuma loja fixa na navegação: as abas nascem do que a pessoa conectou.
- Conectar uma loja é um botão, com o login na página da própria loja. Chave ou código só como alternativa.
- O padrão é o layout Palco com o tema Grafite; outros layouts e temas são opção da pessoa e não são descartados. No padrão: cantos retos, fonte Archivo, sem pílulas, brilhos ou ícones decorativos. Outros temas podem fugir disso, sempre pelos campos do JSON (`src-tauri/themes/`), nunca com exceção para um tema dentro de um componente.
- A barra do topo leva o essencial. Função de apoio nova entra no menu Perfil, não em aba genérica.
- Memória importa: pagine listas grandes e meça o pico ao mexer em capas ou rolagem.
- Mudança visual vem com print. Use `--exemplo` (Arcádia Dev ou build de debug) para não expor uma biblioteca real.

## Segurança e privacidade

- Nenhum segredo no repositório, em logs, em mensagens de erro, em issues ou em testes. O Client Secret do IGDB e a chave do e-mail ficam só no servidor (`server/README.pt-BR.md`), nunca no app.
- A Arcádia não vê nem guarda senhas: o login acontece na página da loja.
- Tokens ficam no cofre. Os arquivos que as CLIs exigem só existem enquanto elas rodam.
- Processos externos recebem argumentos separados, nunca uma linha montada para um shell. A única exceção são os comandos que a própria pessoa escreveu para rodar antes ou depois de um jogo: nada vindo de loja, manifesto ou arquivo importado entra neles.
- Nada que grave na conta da pessoa numa loja, como liberar conquista, sem ela pedir. Nada que altere o jogo ou leia a memória dele quando houver anti-cheat.
- Nomes e caminhos vindos das lojas ou de manifestos não são confiáveis: valide antes de usar em disco, e nunca apague fora da pasta esperada.
- Não afrouxe a CSP (`tauri.conf.json`) nem as permissões (`capabilities/`) sem explicar o motivo no commit.
- Nada de telemetria.
- Mudou o que o app manda pela rede: atualize `PRIVACY.md` e `PRIVACY.pt-BR.md`.
- Bancos, logs, prints e exemplos de resposta com dados reais de alguém não entram no repositório.

## Branches e pull requests

O passo a passo está em [CONTRIBUTING.pt-BR.md](CONTRIBUTING.pt-BR.md). O que não pode falhar:

- `main` só tem versão lançada. `develop` é a base do trabalho. Nada é enviado direto para nenhuma das duas, nem documentação.
- Cada mudança nasce da `develop` numa branch própria (`feature/`, `fix/` ou `docs/`, com nome em inglês) e volta por pull request para a `develop`, com o modelo preenchido. Só `hotfix/` sai da `main`.
- Nenhum pull request é juntado sem o ok do mantenedor, nem os abertos pelo Claude dele: com a verificação verde e os pontos reais do Codex resolvidos, fica aberto na fila. Dado o ok para aquele pull request, o Claude pode juntar.
- `.github/workflows/checks.yml` roda `npm run verificar` em todo pull request (se só mudou documentação, só as regras rápidas). Com ele falhando, nada é juntado.
- O Codex revisa cada pull request pelas regras do [AGENTS.md](AGENTS.md). A revisão dele é uma opinião: confirme no código antes de mudar algo, e responda a cada ponto. Regra nova de revisão entra lá. Nos pull requests de outras pessoas, quem pede a revisão é `.github/workflows/codex-review.yml`, com um token do mantenedor no ambiente `codex-review`: esse workflow nunca baixa nem roda código do pull request.
- Para a `develop`, squash. Para a `main`, merge commit, a partir de uma branch `release/X.Y.Z` ou `hotfix/`, nunca da própria `develop`, que o GitHub poderia apagar.
- Branch juntada é apagada e não é reaproveitada.
- Não reescreva o histórico da `main` nem da `develop`.

## Antes do commit

`npm run verificar` precisa passar: versões iguais, migrações intactas, sem segredos, interface, formatação, clippy sem avisos, testes e, no Linux, a checagem para Windows. No Windows, o código já é compilado para Windows pelo clippy e pelos testes.

Se falhar, conserte a causa. Não pule teste, não silencie aviso e não afrouxe a verificação.

Faça um commit por mudança, com o assunto dizendo o que muda ("Fix the tabs in narrow windows"). Não misture refatoração com correção.

Ao relatar o trabalho, separe o que foi **testado no Windows com conta, jogo ou serviço real** do que só passou nos testes automáticos. Ações que instalam, apagam ou sobrescrevem jogos e saves só são testadas com autorização do dono da máquina e com cópia do que pode se perder.

## Auditoria de segurança antes de toda release

Obrigatória antes de publicar uma release ou distribuir um instalador.

1. Dependências: `npm audit` e `cargo audit --file src-tauri/Cargo.lock` (se faltar, `cargo install cargo-audit --locked`). Confira também se há aviso de segurança para as versões fixadas de Legendary, gogdl e Nile.
2. Código: revise o que mudou desde a última release (na primeira, o projeto todo), com atenção a tokens, login, chamadas às CLIs, caminhos de arquivo e permissões do Tauri. Use revisores automáticos se houver (`/security-review` ou as skills de auditoria da Trail of Bits).
3. Falha que exponha conta, token ou arquivo da pessoa impede a release até ser corrigida. As outras são registradas com a decisão tomada.
4. Anote nas notas da release o que foi auditado, com quais ferramentas e o que ficou de fora.

Vulnerabilidade encontrada por alguém de fora não deve ser descrita em issue pública antes da correção: avise o mantenedor em particular.

## Release

1. Auditoria acima e `npm run verificar`.
2. Mesma versão em `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json`.
3. O instalador sai do workflow `Installer` (`.github/workflows/installer.yml`), que roda a cada mudança na `main` ou numa branch `release/`, e também à mão. Ele deixa o `Arcadia-setup.exe` como artefato da execução, com o SHA-256 no resumo. Junto saem a assinatura da atualização e o `latest.json`, que a Arcádia instalada lê; a assinatura usa a chave do mantenedor, nos segredos `TAURI_SIGNING_PRIVATE_KEY` e `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` do ambiente `release-signing`. O job que assina para até o mantenedor aprovar a execução; antes de aprovar, confira de qual branch e commit ela veio. Só esse job usa o ambiente, e nenhum outro workflow deve usar. Essa chave não vai para o repositório, e sem ela quem já instalou não recebe mais atualização. Antes de publicar, instale por cima da versão anterior, para conferir a migração do banco. Com a assinatura da SignPath ligada, a execução para duas vezes (app e instalador) à espera da aprovação do mantenedor.

   Se for preciso compilar no PC, use um clone limpo do commit. O Rust grava no executável o caminho das dependências, que inclui o nome da pasta de usuário. No PowerShell, troque esse caminho antes de compilar:

   ```powershell
   $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo"
   npm run tauri build
   ```

   Confirme que `C:\Users\` não aparece em `src-tauri/target/release/arcadia.exe`.
4. Crie `release/X.Y.Z` a partir da `develop` e abra o pull request dela para a `main`, com as notas da versão em inglês e português.
5. Depois de juntado e com o instalador do workflow testado, crie a tag `vX.Y.Z` na `main` e a release a partir dela, com o instalador `Arcadia-setup.exe` (o link do site depende desse nome), o `latest.json` da mesma execução (sem ele ninguém é avisado da versão) e o SHA-256 do instalador nas notas.
6. Leve a `main` de volta para a `develop` por pull request, com merge commit.
