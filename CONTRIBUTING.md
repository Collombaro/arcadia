# Contributing to Arcádia

[Português](CONTRIBUTING.pt-BR.md)

Thank you for helping. This page covers how a change gets into the project. Code conventions, security rules and test requirements are in [CLAUDE.md](CLAUDE.md), in Portuguese.

The project has released versions that stay on people's computers, so finished work waits on `develop` until the next release. Branches should be short: a few days of work at most. Split what is bigger.

## Branches

| Branch | What it holds | Where it comes from | Where it goes |
| --- | --- | --- | --- |
| `main` | Released versions only | | |
| `develop` | Finished work waiting for the next release | `main` | `main`, on release |
| `feature/name` | One new feature or improvement | `develop` | `develop` |
| `fix/name` | One bug fix | `develop` | `develop` |
| `docs/name` | Documentation only | `develop` | `develop` |
| `hotfix/name` | Urgent fix for a released version | `main` | `main`, then `develop` |

Names are in English, lowercase, with hyphens: `feature/controller-filters`. Nothing is pushed directly to `main` or `develop`.

## Pull requests

1. Start from an up-to-date `develop`:

   ```sh
   git switch develop
   git pull
   git switch -c feature/name
   ```

2. Keep to one subject per branch. Commit messages are in English and say what changes: "Fix the tabs in narrow windows".
3. Run `npm run verificar`. It has to pass. The same checks run by themselves on every pull request, and nothing is merged while they fail.
4. Open the pull request **against `develop`**, with an English title written like a commit message, and fill in the template. The description can be in English or Portuguese. Open it as a draft while the work is unfinished.
5. Codex, OpenAI's coding agent, reviews the pull request following [AGENTS.md](AGENTS.md). Check each point it raises: fix the real ones and answer the others saying why not. To ask for another review, comment `@codex review`.
6. The maintainer reviews and merges. The only exception is a pull request to `develop` opened by the maintainer's own Claude, which merges it once the checks pass. Everything that goes to `main` waits for the maintainer. Answer comments with new commits instead of rewriting the branch.
7. Merge with **Squash and merge**, so each change becomes one commit on `develop`, and delete the branch.

If `develop` moved and there are conflicts, merge it into your branch and run `npm run verificar` again.

## Releases

1. The security audit and the release checks in [CLAUDE.md](CLAUDE.md) come first.
2. A pull request from `develop` to `main` brings the new version. Merge it with **Create a merge commit**, never with squash, so the two branches keep the same history. Do not delete `develop`.
3. The commit on `main` gets the `vX.Y.Z` tag, and the release is created from it.

A `hotfix` follows the same steps from its own branch. Then a pull request from `main` to `develop`, also with a merge commit, brings the fix back.

## Security problems

Do not describe a vulnerability in a public issue or pull request. Tell the maintainer in private first.
