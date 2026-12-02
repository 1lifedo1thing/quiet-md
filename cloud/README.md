# Quiet cloud sync: the service

The server side of [docs/design/cloud-sync.md](../docs/design/cloud-sync.md): two Cloudflare Workers sharing one D1 database and one R2 bucket. This code lives only on the `feat/cloud-sync` branch until the maintainer approves merging it.

| Directory | What |
|---|---|
| `shared/` | The contract with the app: `protocol.json` (limits, error codes, headers), `objects.ts` (the object format), `api.ts` (request and response bodies), `vectors.json` (objects both sides must encode and hash identically). The Rust side is `crates/core/src/remote/cloud/`; `cargo test remote::cloud` and `npm test` both check against these files. |
| `api/` | Worker `api` (api.quiet.md): routes, sign-in, the `Account` Durable Object (object index, trees and commits, usage, rate limits) and the `Library` Durable Object (head compare-and-swap, commit log, live WebSocket). Blobs go to R2 under `u/<user id>/`. |
| `web/` | Worker `web` (app.quiet.md): pages for people and, later, the web client. |
| `migrations/` | D1 schema. |
| `test/` | vitest inside workerd (`@cloudflare/vitest-pool-workers`). |

## Working on it

```sh
cd cloud
npm install
npm test               # object format parity and the API end to end, in workerd
npm run typecheck
npm run migrate:dev    # once: the local D1
npm run dev            # api on http://localhost:8787, dev sign-in: id_token "dev:<email>"
```

`DEV_AUTH` is set only in the `dev` environment and is ignored unless `ENVIRONMENT` is `dev`. Staging and production need `GOOGLE_CLIENT_IDS` (the desktop and web client ids, public) and, for the web Worker, the web client's secret through `wrangler secret put`. Nothing is deployed from here without the maintainer's OK.

## Rules

- Change the object format or the API on both sides together: `shared/` and `crates/core/src/remote/cloud/{object,api}.rs`, plus `vectors.json` when an encoding changes.
- Every lookup goes through the session's user id. A library id or an object id alone never grants access.
