# Neo setup-only model API

A small pilot endpoint at `https://api.qili2.com/neo-setup/v1`, independent of the owner-only model proxy and of WebChat. The Worker uses OpenRouter DeepSeek V4 Flash (`deepseek/deepseek-v4-flash`). The owner OpenRouter key is stored only in the Worker secret OPENROUTER_API_KEY; it is never distributed to clients.

POST /session issues a five-minute high-entropy bearer lease; issuance is rate-limited by IP but inference does not depend on a fixed client IP. POST /chat/completions accepts only model neo-setup, text messages, and the two allowed tools: Pi native `read({path,offset?,limit?})` and `webhelm_exec({code})`. The server replaces client-supplied tool schemas with its restricted schema and preserves OpenAI tool-call IDs across turns and normalizes model responses to Chat Completions/SSE. The model receives the setup task, approved Skill and recovery context reads, and JS results from the borrowed browser Session; the local prompt instructs it to exclude credentials and unrelated page data. No shell or filesystem tool is exposed. Local Action verification remains authoritative.

Pilot limits: 10 leases/day globally, 6 per IP/day, 8 inference calls/lease, 40 globally/day; 32 KiB request body, 768 generated tokens. One Durable Object atomically reserves every inference, including failed requests. This is bounded anonymous enrollment, not verified device identity; it can be exhausted by unauthenticated visitors. Scale-up requires a dedicated enrollment/abuse-control policy. No general model proxy or ToyAlive access is granted. Model inference is billed to the owner OpenRouter account; limits are intentionally small. The route can be disabled independently without touching the existing API.

Test: node --test setup-model/worker.test.mjs
Deploy: wrangler deploy --config setup-model/wrangler.json

Provision the existing owner key securely using Wrangler secret put OPENROUTER_API_KEY; never commit or print the key. The upstream model is fixed server-side; reasoning is disabled for the bounded setup loop.
