# Arcádia server

[Português](README.pt-BR.md)

Holds the IGDB key, which cannot go in the app or the repository, and answers the three questions the app asks: games by store ID, games by name, and game length. It also emails the problems reported in the app. It is a Cloudflare Worker with one Durable Object, all within the free plan.

- **One key for everyone:** a single object talks to IGDB, so the limit of 4 requests per second covers all users together.
- **Cache:** each game is kept for 30 days; what IGDB does not know, for 7.
- **Limit per person:** 60 requests per minute. Each request takes up to 500 IDs or 10 names.
- **Privacy:** it receives game names and IDs. It does not record who asked; the IP stays only in memory, for the minute the limit covers.
- **Problem reports:** they go out by email, through Resend, and are not stored here. The recipient's address exists only as a Worker secret. The limit is 5 per person and 80 in total per day; to count them, each person becomes a code that changes every day and is deleted the next.

## Deploy

You need Node.js 22.19 or newer, a free [Cloudflare](https://dash.cloudflare.com/sign-up) account, and the Client ID and Client Secret of your [Twitch app](https://dev.twitch.tv/console/apps).

```powershell
cd server
npm install
npx wrangler login                            # opens the browser to authorize
npx wrangler secret put TWITCH_CLIENT_ID      # paste the Client ID when asked
npx wrangler secret put TWITCH_CLIENT_SECRET  # paste the Client Secret when asked
npx wrangler deploy
```

The first `secret put` asks whether to create the Worker: answer yes. The last command shows the address, such as `https://arcadia.YOUR-NAME.workers.dev`. Put it in `SERVER`, in `src-tauri/src/metadata/igdb.rs`, and build the app again. The address can be public.

To receive problem reports, which are optional, create a free [Resend](https://resend.com) account **with the email address that will receive them**. Without your own domain, it only delivers to the account's address. Then create a key with sending permission only and run:

```powershell
npx wrangler secret put MAIL_KEY   # paste the Resend key
npx wrangler secret put REPORT_TO  # type the account's email address
```

Every report arrives with `[Bug report Arcádia]` at the start of the subject, for your email filter. Without these two secrets, the app says that reporting is unavailable and everything else works.

To check it:

```powershell
curl.exe -X POST https://arcadia.YOUR-NAME.workers.dev/v1/search -H "content-type: application/json" -d '{\"titles\":[\"Portal 2\"]}'
```

`npx wrangler tail` shows errors as they happen. After deploying, you can delete the `node_modules` folder (about 300 MB).

## Free plan limits

100,000 requests and 100,000 writes per day, counting everyone, and 100 emails per day on Resend. Past that, the app says so and continues the search another day, and nothing is charged. If someone abuses the address, Cloudflare's per-IP protection only exists with your own domain.

IGDB is free for non-commercial use. If Arcádia ever charges for something, you have to [talk to them](https://api-docs.igdb.com).

## Test

```powershell
npm test
```

Runs the real server on your computer against a simulated IGDB.
