# Unified URLs — live evidence and remaining gates (2026-12-11)

## Verified production
- Neo homepage `https://neo.qili2.com/setup/`: 200. `https://neo.qili2.com/mcp`: 404 (no public private-MCP fallback).
- Private gateway `https://my.neo.qili2.com/mcp`: 401 without credentials; OAuth protected resource and authorization metadata 200; issuer/authorize/token/register all use `my.neo.qili2.com`. SSL peer verification succeeds. ChatGPT connector successfully created, `mcp__neo__status`/`setup deployment show` tool calls return results; no bridge fallback required.
- Model API `https://api.qili2.com/v1/models`: 401; Setup Model `/neo-setup/v1/health`: 200.
- Commerce `https://api.qili2.com/commerce/v2/health`: 200 and live billing enabled; `/v2/receipt-signer/health` confirms public key. `/v3/apps/webhelm/ads/catalog`, `/v3/apps/webhelm/stats`, `/v2/house-image` are reachable; `/commerce/slot`, `/commerce/done`, JS/CSS assets render. `/commerce/slot.html` redirects within `/commerce` (not to root). Admin route rejects unauthenticated requests (401); forged Stripe signature returns 400.
- Entitlement `https://api.qili2.com/entitlement/health`: 200 with configured=true; malformed entitlement request returns 400.
- One historical Commerce Cloud image URL was migrated in production D1 after a private SQL export backup. Updated row count = 1; canonical row count = 1. No payment test generated a charge.

## Source tests and review
- Commerce Cloud: TypeScript checker + full npm tests including Stripe signed receipts, idempotent webhook fixtures, refund, moderation, R2, feedback.
- WebHelm Node: full npm tests, 389/389 passed.
- WebHelm Actions: npm tests 454/454; signed official pack has valid Ed25519 signature and all contract smoke tests passed.
- Neo website: 8/8 tests; Rust neo-harness-cli OAuth: 10/10; external bootstrap Python: 6/6.
- Neo.app: `xcodebuild` selected native deployment/OAuth tests 31/31 passed; `connect-ai` Node tests 14/14 passed.
- Entitlement: 23/23; Team-Mate: full npm tests passed.

## Historical payment blocker (resolved; kept for investigation trail)
The original Stripe CLI key lacked `webhook_write`. The Stripe Dashboard session on Worknode was later used to update the existing destination and verify signed live delivery; `workers.dev` has been disabled. See **Resolved Stripe destination and Worknode rollout** below for authoritative later evidence.

## Pending release gates (current)
- Team-Mate Chrome Web Store production release requires verified Payment Link configuration and existing-client migration before retiring the separate legacy `stripe.qili2.com` entitlement hostname.
- Physical iPhone install and authenticated Neo Mobile Chat/Jobs acceptance remain unverified; build 109 is approved and available to internal TestFlight testers.

## Initial integration readbacks (historical; later blockers resolved below)
- All six implementation repositories were fast-forward merged and pushed to `main`. Neo `e423d94`, Neox `12537ad` plus TestFlight build bump `05b9b31`, Commerce Cloud `144ee93`, WebHelm `758c52f`, private Official Actions `87fcf0a`, Team-Mate `3be7ae9`.
- Signed Official Actions version `5b96e9cb099c0d31ce903b683060af3ef28aaa0f` was uploaded to GitHub Releases with public asset-byte readback and is active in the Neo Master linked developer checkout; home98 immutable signed pack has the same exact version. Signing key was never uploaded.
- Neo Master WebHelm runtime and Extension upgraded in place, reused the same managed Chrome, and passed healthy runtime/Chrome checks; home98 also upgraded to WebHelm code commit `758c52f` and healthy Node runtime/Chrome.
- Worknode is reachable and its source was advanced to commit `758c52f`, but `webhelm restart-state` reports one blocking active Session and lease. No force-upgrade or forced browser restart occurred; runtime/Extension and Official Packs there remain pending safe idle cutover.
- Neox build 109 was uploaded through the authorized internal TestFlight path and independently confirmed in App Store Connect: `VALID`, `IN_BETA_TESTING`, linked to internal testers, reviewed encryption compliance. The physical iPhone was not paired, so installation and live Chat/Jobs are not yet proven.
- Stripe live webhook ID `we_1Ujj6zHKHUCpvkuPQWyVS1sk` still points to the old Workers URL on authoritative Stripe API readback. Restricted CLI key returned `more_permissions_required` (`webhook_write`). Neo Escalation reported success but independent provider verification contradicted it; **never accept the escalation response as completion**. Stripe Dashboard owner must edit this existing endpoint to `https://api.qili2.com/commerce/v2/webhook` or explicitly grant a scoped credential with the required write permission, then verify signed webhook delivery. Preserve the temporary old callback until that is done.
- Team-Mate source and tests use canonical `/entitlement`, but existing CWS users still need a verified store release. Chrome Web Store dry-run builds with payment links `unconfigured` under current environment. A public publication would remove purchase links, so it was deliberately **not** submitted. Dry-run version bump was reverted; original product version preserved. Keep `stripe.qili2.com` live for those clients until a correctly configured version is published and rollout proven.
- Production Commerce old image data migration updated exactly one D1 row after export backup. No live payment/charge was initiated.

## Exact remaining acceptance actions
1. Team-Mate: supply verified production Payment Links, publish and validate Chrome Web Store rollout, then retire `stripe.qili2.com` entitlement hostname.
2. Neo Mobile: verify that TestFlight build 109 is installed on a physical iPhone and Chat/Jobs backend paths authenticate against `my.neo.qili2.com`.

## Resolved Stripe destination and Worknode rollout — 2026-12-11
- Using the existing signed-in Stripe Dashboard in Worknode WebHelm, edited exactly the existing live endpoint `we_1Ujj6zHKHUCpvkuPQWyVS1sk` to `https://api.qili2.com/commerce/v2/webhook`; independent `stripe webhook_endpoints retrieve ... --live` confirmed URL, Active status, and unchanged 4 enabled event types.
- In the same Stripe Dashboard, replayed previously expired event `evt_1Uk6ozHKHUCpvkuPG0tdAsWi` (type `checkout.session.expired`). Delivery log showed **Delivered / Recovered**, **HTTP 200** and body `{ "received": true }`, explicitly `Resent manually`, December 11 at 12:26:04 PM EST. This is a signed live event from Stripe to the new canonical URL; no payment was created or captured.
- After verified delivery, disabled `workers_dev` on the production Commerce Cloud Worker, removed internal `/api/*` and `/admin/*` asset overrides, deployed and pushed change `commerce-cloud` commit `67f9de0`. Canonical `/commerce/v2/health`, receipt signer and advertising catalog remain HTTP 200. Old `webhelm-commerce-production.lalalic-48f.workers.dev/api/v2/health` is now HTTP 404.
- Worknode WebHelm Session encountered a stale Homebrew Node executable path in its running daemon (Node 26.4.0 removed, Node 26.15.0 installed). Temporarily installed a scoped binary-path symlink, opened authenticated Stripe Dashboard in a new owned WebHelm Session, verified the exact endpoint and safely stopped only that Session (0 closed tabs, 1 returned to idle).
- With zero blocking Sessions/leases, upgraded Worknode Node runtime and Extension from reviewed WebHelm commit `758c52f`, installed immutable signed Official Actions version `5b96e9cb099c0d31ce903b683060af3ef28aaa0f`; readback confirms healthy Chrome/runtime. New daemon runs Node 26.15.0. Removed the temporary Homebrew path symlink and directories; user Chrome process was reused.
- Worknode, Neo Master and home98 have the reviewed WebHelm runtime, Extension and canonical Commerce base. No forced restart was used.

## Still pending independently
- `stripe.qili2.com` (older entitlement-service domain) remains available until Team-Mate CWS extension production Payment Links are configured, published and existing-client migration can be verified; it is not a Commerce Webhook URL and is unrelated to the now completed Stripe destination cutover.
- A physical iPhone installation/Chat and Jobs acceptance test for build 109 remains unverified, despite verified internal TestFlight availability.

## Source cleanup completed
- Six merged hotfix worktrees and their temporary branches were removed after confirming each commit was an ancestor of its repository `main`. Private iOS build 109 upload and archive logs were copied to `neox/runs/testflight-0.1.0-109-20261211-120559/` before removing the original worktree.


## Cross-repository refactor audit (2026-12-11)

Tracked-file scan covered 15 Neo Master `~/Workspace` Git repositories:
`agents-relay`, `ai-trading-lab`, `commerce-cloud`, `family-tutor`,
`iphone-helm`, `markcut`, `neo`, `neox`, `team-mate`, `toyalive`,
`treasure`, `webhelm`, `webhelm-actions`, `webhelm-actions-private`,
and `wechat-bro`. The scope includes active source/config/consumer URLs,
not just the original service repos. Intentional old-domain negative tests,
public Neo `/setup`, independent `compute` / internal `models` services,
HTTP Referer, and historical release evidence were left intact.

Confirmed and repaired additional old live consumers:
- Family Tutor Discord setup Worker `NEOY_MCP_URL` + local relay default:
  `neo.qili2.com/mcp` (404) → `my.neo.qili2.com/mcp` (401 unauthenticated).
  Cloudflare Worker deployed with previous secrets preserved; 4 scoped Worker
  tests and full Family Tutor repository `npm run check` passed. Actual
  Discord child-message delivery was not exercised.
- ToyAlive read-only model catalog: original public Neo `/files` (404)
  → personal Neo `/files` (200, application/json, CORS *), new XCTest
  checks canonical catalog origin. Swift parse passes; iOS simulator test
  failed to link because bundled Blender Python.framework is built for
  device iOS rather than simulator. This is a build-environment blocker,
  not evidence of an invalid HTTPS catalog.
- Markcut sample MP4 and SRT and preview bridge fixtures: old public
  `/files` (404) → new personal host (200); affected Vitest 44/44 passed.
  Project-wide TypeScript checker has independent pre-existing errors.
- WebHelm Actions Muse MCP reference and test-runner safety gate: old
  host replaced and controlling-Master guard switched to current personal
  hostname. 455/455 tests passed; signed pack release/installation
  must be verified per node.
- Neo Mobile reauthorization text + Neo.app native hostname placeholder:
  changed to `my.neo.qili2.com`; Neo Mobile simulator build succeeded.
  Native user-device install/readback must be tracked separately.
- Commerce Cloud staging: new isolated custom domain
  `https://staging.api.qili2.com/commerce`, staging/test D1/R2 and secrets
  preserved, old public `/api` denied. Typecheck and full Worker fixture
  tests passed; Cloudflare deployed. DNS 172.64.80.1, TLS valid (SSL 0),
  staging health 200 with `paymentMode=test`. Original test-mode Stripe
  webhook ID `we_1Uiw17HKHUCpvkuPAdTpCQBc` was repointed **in place**,
  retains four events and `livemode=false`. Stripe Dashboard displayed
  replay of previous expired test event
  `evt_1UjLC4HKHUCpvkuPntrKXtV5` as **Delivered HTTP 200**, no purchase.
  Old staging Worker URL now 404.

Explicitly excluded from active rewriter: `team-mate/release-manifest-4.5.7.json`
(immutable record of old entitlement host), `neo/stripe-entitlement` live
compatibility host (CWS client rollout remains pending), `neox`/Neo test cases
that reject retired hosts, and separate internal model proxy paths.

Per-repository code commits and deployment readbacks must be verified before
marking source/live completion. No unverified physical iPhone or ToyAlive
TestFlight installation is claimed.


## Final audit release gate and immutable pack check — 2026-12-11

The bounded cross-repository gate `node scripts/audit-service-urls.mjs` reports
17/17 PASS across nine service-consuming repositories, after scanning all 15
tracked repositories to distinguish runtime code from immutable history.
The first re-signed WebHelm Action pack still embedded the retired MCP URL
inside an executable Muse user-facing receipt; source-only linting did not
catch it. Source commit `webhelm-actions c62cb16` fixed that string, added
Muse tests (456 PASS), and changed signed-bundle construction to **fail** if
its generated executable contains the old MCP URL. The final verified
Ed25519-signed immutable pack is
`b235666a27cfc6cb4c6ea92c8a7d4be6e4b994da`, installed on Worknode
and home98, active in Neo Master's signed developer checkout, with verified
canonical Muse text and no retired MCP URL. Earlier published pack versions
must not be treated as the final outcome.

New canonical staging domain confirmed from Cloudflare and independent
home98 HTTPS fetch (200, TLS valid, `paymentMode=test`); the original
**test-mode** Stripe webhook `we_1Uiw17HKHUCpvkuPAdTpCQBc` was updated
in place and verified with a previous test `checkout.session.expired`
event `evt_1UjLC4HKHUCpvkuPntrKXtV5`, delivered HTTP 200 in Stripe
Dashboard. No production billings or payment credentials were changed.

Family Tutor, Neox, ToyAlive, Markcut, Commerce Cloud and WebHelm Actions
source changes all pushed to `main`. All audit-owned clean, merged Git
worktrees were removed. ToyAlive remote catalog, thumbnail and USDZ each
return HTTPS 200 from the new host, but physical app release is pending.
The ToyAlive iOS simulator tests were blocked by a device-only Blender
Python.framework; the subsequent device archive failed because the SDK could
not load the `arm64-apple-macosx26.0` Swift standard library. The unshipped
ToyAlive build-number bump was reverted. This is a real remaining release
blocker, not a failed URL test. Existing Team-Mate CWS clients still depend
on the old entitlement domain until their store rollout is verified.

Neox Mobile source passed a simulator build; Build 110 passed signing and
Xcode upload transport, but an App Store Connect `VALID`/internal testing
readback is needed before calling it published. No paired physical iPhone
was available for live Chat/Jobs acceptance.

## Direct personal Tunnel cutover — 2026-12-11 (verified live)

Removed the extra proxy and the `neo-origin.qili2.com` origin hostname.
The personal endpoint is now a Cloudflare-proxied CNAME
`my.neo.qili2.com → e56d767e-7300-4188-b444-06d21457c981.cfargotunnel.com`
with direct `neoy` ingress to Neo.app loopback `127.0.0.1:6767`.
The homepage Worker `neo-homepage-site` owns only `neo.qili2.com` and no
longer contains the personal-host routing logic or `NEO_TUNNEL_ORIGIN`.
`models.qili2.com` and `compute.qili2.com` retain the same Tunnel and targets.

Deployment sequence and acceptance:
- Backed up owner-managed config under a private task directory; introduced a
  disposable direct-Tunnel hostname for canary verification. The canary
  demonstrated unauthenticated MCP 401, OAuth metadata 200 with canonical
  personal issuer, and public-file retrieval 200 before edge cutover.
- Terminated five verified orphaned `cloudflared` processes whose tunnel UUID,
  config file and PPID=1 matched the active connector; kept the one
  Neo.app-owned connector. The Worker was redeployed with only the website
  custom domain. `my` was re-routed to the *existing* Tunnel, not a new one.
- An initial mix of 522 and expected responses was observed during Cloudflare
  edge route convergence. Held the old origin until the independent home98
  checks stabilized; did not misreport that interval as a successful cutover.
- Removed `neo-origin` and the canary ingress from `cloudflared.yml`, validated
  the owner-managed config and hot reload, then deleted **only** their exact
  expected proxied DNS CNAME records. Authoritative Cloudflare DNS readback
  confirmed both absent and `my`, `models`, `compute` still pointed to the
  original Tunnel UUID. No credentials, account records or Stripe settings
  were changed.
- Deployed the native Neo.app update once through the project installer;
  Xcode build, Rust tests, code signing and the native upgrade watchdog's
  `candidate healthy` check succeeded. Installed native app timestamp:
  2026-12-11 14:38:33 America/Toronto. Live `deployment.json` no longer has
  `tunnelDNSHostname`; `named-tunnel.json` cache now says
  `my.neo.qili2.com`; the live YAML contains only `my`, `models`, `compute`
  plus the terminal 404. Exactly one managed `cloudflared` remains.
- Actual authenticated Neo MCP Shell executed a unique temporary file nonce
  write/read/verify/remove after native installation. From home98, final
  checks gave 12/12 `401` at `/mcp`, 12/12 `200` OAuth discovery,
  and 12/12 `200` ToyAlive catalog after native restart. Public Neo homepage
  `200`, public `/mcp` `404`, Commerce production health `200`, and Neo Setup
  model health `200`; TLS verification succeeded. The static cross-repository
  URL audit is 19/19 PASS; Neo homepage unit tests 8/8 PASS; focused native
  macOS DeploymentSettings tests passed.

No new tunnel, personal issuer, Cloudflare Worker, or application token was
created. The legacy origin is not a live DNS name, Worker route or ingress.


## Cloudflare Tunnel consolidation (2026-12-11)

Renamed existing healthy `neoy` Tunnel to `neo` using Cloudflare's PATCH
Tunnel API, changing **only its name** (kept UUID
`e56d767e-7300-4188-b444-06d21457c981`). Cloudflare API and
`cloudflared tunnel info neo` independently confirmed the healthy connector.
Updated Neo.app's `deployment.json.tunnelName` and
`named-tunnel.json.name` to `neo` via atomic writes; no connector restart.
The named Tunnel still serves the same personal, models, and compute hosts.

Confirmed `devmacbridge`, `family-tutor`, `neo-gpu-web`, and `neo-models`
were all `down` with zero connections and no private network routes. Deleted
each with `cloudflared tunnel delete <UUID>` **without force**, reading back
between deletions. The account now lists exactly one Tunnel, `neo`, with one
active connector. Removed/archived obsolete local configurations, preserving
the active Tunnel credentials. `my.neo.qili2.com/mcp` still returns 401
without credentials and has valid TLS.

**Known incomplete DNS cleanup:** `bridge.qili2.com` (CNAME to deleted
`30e6a75b-da8e-4040-a3c3-333ba7f9249d.cfargotunnel.com`) and
`family-tutor.qili2.com` (CNAME to deleted
`355d2754-854a-45e0-aff0-3cc3426a43f3.cfargotunnel.com`) were
confirmed to return HTTP 530. Their Cloudflare DNS deletion request was
blocked by the available safety checks. These records remain, and must **not**
be reported as deleted. Do not disturb the three working Tunnel CNAMEs.
