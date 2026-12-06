# Neo setup-only model API

A small pilot endpoint at `https://api.qili2.com/neo-setup/v1`, independent of the owner-only model proxy and of WebChat. The Worker uses OpenRouter DeepSeek V4 Flash (`deepseek/deepseek-v4-flash`). The owner OpenRouter key is stored only in the Worker secret OPENROUTER_API_KEY; it is never distributed to clients.

Only the `api.qili2.com/neo-setup/*` route is special. The general `api.qili2.com/v1/*` model API and its existing API-key authentication are unchanged.

POST /session accepts exactly a supported platform (chatgpt, grok, claude, gemini, z) and an HTTPS MCP endpoint, and issues a high-entropy bearer lease without a fixed expiry bound to those setup parameters. POST /chat/completions accepts the fixed `neo_setup_v1` start marker, the model alias neo-setup, and the two setup tools. The Worker discards client system/developer instructions, injects its own setup-only system prompt on every turn, and substitutes its own tool schemas. A Durable Object checks the prior transcript digest and outstanding tool-call IDs and prevents replay/concurrent turns; the lease closes after the final result, provider failure, or authenticated POST /session/close. Read paths use logical `SKILL.md`, `references/*.md`, and `setup-context.md` names, resolved and checked locally. Final replies are restricted to predefined setup handoff statuses and messages, not general prose.

The model receives only validated setup parameters, Skill/context reads, and borrowed-session JS results. The server cannot independently prove the authenticity of tool results or constrain the semantics of arbitrary JS merely by prompting. Local read restrictions, borrowed-session enforcement and the original Action verifier remain authoritative. Server-owned prompts and transcript checking are defense in depth, not device attestation or a complete prompt-injection defense.

There are no hard-coded daily, IP, session, inference-turn, generation-token or elapsed-time quotas. Each lease has isolated Durable Object conversation state. It is explicitly closed by the client, or by terminal inference/failure; abandoned leases without a close remain valid, so device authentication and external spend controls are important. The 1 MiB transport payload guard and tool argument/schema validation are defensive protocol checks, not usage quotas. Cloudflare and OpenRouter service limits still apply. Public enrollment is not device identity; attackers may obtain leases and incur charges. Manage the OpenRouter key spending limit and external rate controls independently of the code. The general API stays separate.

Test: node --test setup-model/worker.test.mjs
Deploy: wrangler deploy --config setup-model/wrangler.json

Provision the existing owner key securely using Wrangler secret put OPENROUTER_API_KEY; never commit or print the key. The upstream model is fixed server-side; reasoning is disabled for the setup loop.


### Account-level model key

The production Worker uses Cloudflare Secrets Store `qili2-shared`'s
account-level `OPENROUTER_API_KEY`, bound as `OPENROUTER_SHARED`, with the
same store and secret name as WebHelm Commerce. It obtains the key with
`await env.OPENROUTER_SHARED.get()` and never sends it to clients. The old
Worker-scoped secret remains available for rollback until this binding has
been verified. One shared secret update rotates credentials for both Workers.
The Secrets Store secret must be created before deploying this binding.
