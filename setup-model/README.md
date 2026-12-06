# Neo setup-only model API

A small pilot endpoint at `https://api.qili2.com/neo-setup/v1`, independent of the owner-only model proxy and of WebChat. The Worker uses OpenRouter DeepSeek V4 Flash (`deepseek/deepseek-v4-flash`). The owner OpenRouter key is stored only in the Worker secret OPENROUTER_API_KEY; it is never distributed to clients.

Only the `api.qili2.com/neo-setup/*` route is special. The general `api.qili2.com/v1/*` model API and its existing API-key authentication are unchanged.

POST /session accepts exactly a supported platform (chatgpt, grok, claude, gemini, z) and an HTTPS MCP endpoint, and issues a five-minute high-entropy bearer lease bound to those setup parameters. POST /chat/completions accepts the fixed `neo_setup_v1` start marker, the model alias neo-setup, and the two setup tools. The Worker discards client system/developer instructions, injects its own setup-only system prompt on every turn, and substitutes its own tool schemas. A Durable Object checks the prior transcript digest and outstanding tool-call IDs and prevents replay/concurrent turns; the lease closes after the final result or provider failure. Read paths use logical `SKILL.md`, `references/*.md`, and `setup-context.md` names, resolved and checked locally. Final replies are restricted to predefined setup handoff statuses and messages, not general prose.

The model receives only validated setup parameters, Skill/context reads, and borrowed-session JS results. The server cannot independently prove the authenticity of tool results or constrain the semantics of arbitrary JS merely by prompting. Local read restrictions, borrowed-session enforcement and the original Action verifier remain authoritative. Server-owned prompts and transcript checking are defense in depth, not device attestation or a complete prompt-injection defense.

Pilot limits: 10 leases/day globally, 6 per IP/day, 8 inference calls/lease, 40 globally/day; 32 KiB request body, 768 generated tokens. One Durable Object atomically reserves every inference, including failed requests. This is bounded anonymous enrollment, not verified device identity; it can be exhausted by unauthenticated visitors. Scale-up requires a dedicated enrollment/abuse-control policy. No general model proxy or ToyAlive access is granted. Model inference is billed to the owner OpenRouter account; limits are intentionally small. The route can be disabled independently without touching the existing API.

Test: node --test setup-model/worker.test.mjs
Deploy: wrangler deploy --config setup-model/wrangler.json

Provision the existing owner key securely using Wrangler secret put OPENROUTER_API_KEY; never commit or print the key. The upstream model is fixed server-side; reasoning is disabled for the bounded setup loop.
