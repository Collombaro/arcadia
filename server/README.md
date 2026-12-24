# Arcádia server

[Português](README.pt-BR.md)

Holds the IGDB key, which cannot go in the app or the repository, and answers what the app asks about games. It also emails the problems reported in the app. It is a Cloudflare Worker with one Durable Object. The free plan is enough to run it.

- **One key for everyone:** a single object talks to IGDB, so its request limit covers all users together.
- **Cache:** each game is kept for a while; what IGDB does not know, for less time.
- **Limit per person:** there is a cap on requests per minute and on the size of each one.
- **Privacy:** it receives game names and IDs. It does not record who asked; the IP stays only in memory, for as long as the limit needs it.
- **Problem reports:** they go out by email, through Resend, and are not stored here. The recipient's address exists only as a Worker secret. There is a daily limit per person and in total; to count them, each person becomes a code that changes every day and is deleted the next.

The values of these limits are at the top of `src/index.js`.

## Deploy

You need the LTS version of Node.js, a free [Cloudflare](https://dash.cloudflare.com/sign-up) account, and the Client ID and Client Secret of your [Twitch app](https://dev.twitch.tv/console/apps).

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

`npx wrangler tail` shows errors as they happen. After deploying, you can delete the `node_modules` folder.

## Free plan limits

[Cloudflare](https://developers.cloudflare.com/workers/platform/limits/) and [Resend](https://resend.com/pricing) set daily limits, counting everyone. Past them, the app says so and continues the search another day.

Before running your own server, read the [IGDB terms of use](https://api-docs.igdb.com), above all for commercial use.

## Test

```powershell
npm test
```

Runs the real server on your computer against a simulated IGDB.
