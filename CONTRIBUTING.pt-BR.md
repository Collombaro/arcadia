# Como contribuir com a Arcádia

[English](CONTRIBUTING.md)

Obrigado por ajudar. Esta página explica como uma mudança entra no projeto. As convenções do código, as regras de segurança e o que testar estão no [CLAUDE.md](CLAUDE.md).

O projeto tem versões lançadas, que ficam no computador das pessoas. Por isso o trabalho pronto espera na `develop` até a próxima versão. As branches devem ser curtas: poucos dias de trabalho, no máximo. Divida o que for maior.

## Branches

| Branch | O que tem | De onde sai | Para onde vai |
| --- | --- | --- | --- |
| `main` | Só versões lançadas | | |
| `develop` | Trabalho pronto, à espera da próxima versão | `main` | `main`, por uma branch `release/` |
| `feature/nome` | Uma função nova ou melhoria | `develop` | `develop` |
| `fix/nome` | A correção de um erro | `develop` | `develop` |
| `docs/nome` | Só documentação | `develop` | `develop` |
| `release/X.Y.Z` | A versão em lançamento: só o número e os últimos acertos | `develop` | `main` e depois `develop` |
| `hotfix/nome` | Correção urgente de uma versão lançada | `main` | `main` e depois `develop` |

Os nomes são em inglês, em minúsculas e com hífen: `feature/controller-filters`. Nada é enviado direto para a `main` ou a `develop`.

## Pull requests

1. Comece de uma `develop` atualizada:

   ```sh
   git switch develop
   git pull
   git switch -c feature/nome
   ```

2. Trate de um assunto por branch. As mensagens de commit são em inglês e dizem o que muda: "Fix the tabs in narrow windows".
3. Rode `npm run verificar`. Ele precisa passar. A mesma verificação roda sozinha em todo pull request, e nada é juntado enquanto ela falha.
4. Abra o pull request **para a `develop`**, com o título em inglês, escrito como uma mensagem de commit, e preencha o modelo. A descrição pode ser em inglês ou português. Enquanto o trabalho não terminar, deixe como rascunho.
5. O Codex, agente de código da OpenAI, revisa o pull request seguindo o [AGENTS.md](AGENTS.md). Confira cada ponto que ele levantar: corrija os reais e responda aos outros dizendo por que não. A revisão começa sozinha quando o pull request é aberto e, nos que não são do mantenedor, também a cada leva de commits novos. Para pedir outra, o mantenedor comenta `@codex review`.
6. O mantenedor revisa e junta. A única exceção é o pull request para a `develop` aberto pelo Claude do próprio mantenedor, que o junta quando a verificação passa. Tudo o que vai para a `main` espera o mantenedor. Responda aos comentários com commits novos, sem reescrever a branch.
7. Junte com **Squash and merge**, para cada mudança virar um commit na `develop`. A branch cumpriu o papel dela e é apagada. O histórico continua nesse commit e no pull request, de onde dá para recuperá-la. Não reaproveite uma branch já juntada: crie outra a partir da `develop`.

Se a `develop` andou e há conflito, junte-a na sua branch e rode `npm run verificar` de novo.

## Lançamento

1. A auditoria de segurança e as conferências do [CLAUDE.md](CLAUDE.md) vêm antes.
2. Uma branch `release/X.Y.Z` sai da `develop`, e o pull request dela vai para a `main`. Junte com **Create a merge commit**, nunca com squash, para as duas branches manterem o mesmo histórico. Não abra o pull request a partir da própria `develop`: o GitHub poderia apagá-la depois do merge.
3. O commit na `main` recebe a tag `vX.Y.Z`, e a release é criada a partir dela.
4. Um pull request da `main` para a `develop`, também com merge commit, traz de volta o que mudou no lançamento.

Um `hotfix` segue os mesmos passos a partir da própria branch.

## Falhas de segurança

Não descreva uma vulnerabilidade em issue ou pull request público. Avise antes o mantenedor, em particular.
