# Neo setup-only model API

A small pilot endpoint at `https://api.qili2.com/neo-setup/v1`, independent of the owner-only model proxy and of WebChat. The Worker uses Cloudflare Workers AI Llama 3.3 70B. No upstream credential is distributed or reused.

POST /session issues a five-minute high-entropy bearer lease; issuance is rate-limited by IP but inference does not depend on a fixed client IP. POST /chat/completions accepts only model neo-setup, text messages, and the single neo_setup_browser tool. The server replaces client-supplied tool schemas with its restricted schema and normalizes model responses to OpenAI Chat Completions/SSE. The model does not receive browser credentials or arbitrary local tools. Local Action verification remains authoritative.

Pilot limits: 10 leases/day globally, 6 per IP/day, 8 inference calls/lease, 40 globally/day; 32 KiB request body, 768 generated tokens. One Durable Object atomically reserves every inference, including failed requests. This is bounded anonymous enrollment, not verified device identity; it can be exhausted by unauthenticated visitors. Scale-up requires a dedicated enrollment/abuse-control policy. No general model proxy or ToyAlive access is granted. Model inference may incur Workers AI charges; limits are intentionally small. The route can be disabled independently without touching the existing API.

Test: node --test setup-model/worker.test.mjs
Deploy: wrangler deploy --config setup-model/wrangler.json
