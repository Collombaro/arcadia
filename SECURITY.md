# Security policy

[Português](SECURITY.pt-BR.md)

## Report a vulnerability

Please do not open a public issue or pull request. Use GitHub's private form instead: [**Report a vulnerability**](../../security/advisories/new). Only you and the maintainer can see it. English and Portuguese are both fine.

Tell us:

- the version of Arcádia, shown on the **Report a problem** screen;
- what someone could do with the flaw, and what they would need first;
- the steps to reproduce it.

Never send your own passwords, tokens, database or logs with personal data. If a log is needed, remove names, emails and addresses first.

Arcádia is maintained by one person in their free time, so there is no fixed deadline for an answer. Please wait for the fix before you publish the details. If you want, the release notes will credit you.

## Supported versions

Fixes go into the latest release only.

## What matters most

- Exposure of store logins, tokens or keys.
- A game name, store answer, manifest or imported file that runs a command, or that writes or deletes outside the expected folder.
- A web page that reaches the app's own commands.
- The server in `server/` revealing its keys or who made a request.

Flaws in the stores themselves go to the stores. For the tools that ship with the app, tell their own projects, and tell us too if Arcádia makes the problem worse.
