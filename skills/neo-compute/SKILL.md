---
name: neo-compute
description: Generate speaking-portrait clips for Markcut or package GitHub repositories as Docker compute services and run managed jobs or web workloads on Hugging Face or Vast.ai. Use for lip-sync, container packaging, provisioning, cost/provider selection, testing, and cleanup.
---

# Neo Compute

Use `neo compute` when a GitHub repository needs a reusable Docker image, one-shot cloud Job, or authenticated Web application. This is a **native Rust Neo CLI module**, not a separate package or a Relay Job runner. The project owns its Dockerfile and computation; this Skill owns the native CLI implementation (`cli/`), shared container wrapper (`runtime/`), image registry, transport, provider adapters, examples and tests.

## Natural-language onboarding

When the user says “make this GitHub repo a Job/Web service,” inspect its README, build requirements, Dockerfiles, model dependencies, and actual execution command. Create or adjust the **project-owned** Dockerfile and thin adapter when needed. Reuse upstream container images rather than installing dependencies on every rental. Determine whether the workload is a one-shot Job or a long-running Web service from the request, not from provider names. Build once, publish a versioned GHCR image, register a named service, and perform output/HTTPS E2E verification with provider cleanup. Never equate a successful build or health check with actual model output. Use no-spend dry-run before explicit authorization for paid execution and private uploads. Do not create another GPU orchestration package.

Use `neo compute` exclusively; the retired command only returns a migration error. Host paths and host configuration use `compute/` and `NEO_COMPUTE_*`. Existing container images retain their original container-side protocol, including `NEO_GPU_INPUT_DIR` and `NEO_GPU_OUTPUT_DIR`.

## Choose the action

- **Build or reuse an image:** `neo compute build` produces a versioned GHCR image from the project Dockerfile; `neo compute services` lists saved service names and images. Build once and reuse across runs and providers.
- **Interactive web UI:** `neo compute build --mode web --port 7860`, then `neo compute web add SERVICE` provisions a token-gated stable URL. `neo compute web serve` runs the persistent gateway; `neo compute web status|token|rotate|start|stop` manages it. The 3600-second default is a **hard** session limit (not an idle timeout) and cannot be lengthened via web CLI. Opening the URL does not start a GPU; the authenticated Start button or explicit CLI `--allow-spend` does.
- **Lip-sync speaking portrait:** run `neo compute lip-sync VISUAL VOICE` from the Markcut video directory (safe dry-run by default). VISUAL is a still or ≤30s single-person video; VOICE is audio or a video with speech. Output is auto-named or an optional third path. For video, local macOS Vision/OpenCV extracts a portrait and removes the person from a derived moving background; `--background IMAGE_OR_VIDEO` overrides that background only. On explicit spend/upload approval run with `--allow-spend --allow-upload`. The GPU receives only normalized portrait PNG and voice WAV. Reuse the existing service, and follow the [speaking portrait workflow](examples/lip-sync/README.md) for preview, limitations, and cleanup. The original video motion is not retimed; occluded background pixels are approximated.
- **Execute GPU work:** `neo compute run SERVICE --provider hf|vast` uploads explicitly named inputs and fetches explicitly named outputs. Use `--image ghcr.io/OWNER/NAME:TAG` to run a known image directly.
- **Automated E2E:** `node skills/neo-compute/e2e/container-smoke.mjs` runs the single Dockerfile as real batch and web containers in local Docker Buildx without cloud rental (also CI on GPU commits). `node skills/neo-compute/e2e/run.mjs` dry-runs the same tiny Dockerfile in batch and web modes; `--live --allow-spend --build` opts into actual short HF Jobs, real input/output and token-guarded public-web verification with automatic cleanup. The fixture uses `cpu-basic`, **not** CUDA inference.
- **Verify real NVIDIA GPU:** Prefer the default [Hello Neo CUDA fixture](examples/hello-neo/README.md): `node skills/neo-compute/examples/hello-neo/e2e.mjs` is a no-spend dry run; add `--live --allow-spend --build` to publish and verify real HF T4 Batch and HTTPS Web, or reuse images with `--vast` for Vast.ai. It launches a PTX kernel and checks the device result; CPU-only E2E cannot substitute for this.
- **Remove test web registrations:** `neo compute web remove SERVICE` only works after a verified stopped/failed session; never remove a running paid session.
- **Diagnose or clean up:** `neo compute doctor` checks required local tools. `neo compute cleanup --lease PATH` removes a previously leased remote resource; use the actual lease path, not a guessed identifier.

For project-independent Docker construction and provider details, read [Compute service contract](README.md) on demand; do not reproduce its protocol in an agent prompt.

## Normal workflow

1. Verify the project's Git root, Dockerfile and permissions. For **batch** mode its process must read `/neo/input/`, write `/neo/output/`, and exit 0 only when results are ready. For **web** mode its process must serve HTTP on the configured `--port`, with a base path such as `/SERVICE/`. The shared wrapper supplies the HTTP service; do not build a separate project HTTP API.
2. Check `neo compute doctor`. Review a build with `neo compute build --dry-run --project PROJECT_ROOT`.
3. Build with `neo compute build --project PROJECT_ROOT` (hosted GitHub Actions, public pushed matching-owner source) or `--builder local` for private/local-only source with configured Docker/Buildx. Verify with `neo compute services`.
4. Plan a run with `neo compute run SERVICE --provider hf --input image.png=LOCAL --output result.mp4=LOCAL --budget 2 --max-seconds 1200 --dry-run`. Choose `vast` only when its GPU, SSH, disk and rental requirements suit the job.
5. **Only after authorization** to spend and upload, repeat without `--dry-run`, adding `--allow-spend` and `--allow-upload` as required. Verify the downloaded output and provider cleanup; an accepted rental/submission is not proof of success.

For Vast Web, confirm the persistent gateway LaunchAgent can execute `vastai` from `~/.local/bin` through its explicit PATH; working interactive-shell credentials alone do not validate its SSH tunnel. For web mode, always keep the random 256-bit access token outside repositories/logs and use the HTTPS Cloudflare tunnel. The persistent gateway needs its own HF private proxy credential (0600 `~/.cache/huggingface/token` or gateway environment); merely having `HF_TOKEN` in an interactive shell is insufficient. Never attempt to rent a paid web Job when the gateway cannot authenticate. Browser cookies are HttpOnly and Start/Stop is origin checked. Provider-side HF `--timeout` and the detached per-session watchdog enforce one-hour shutdown; Vast watchdog depends on a running Neo Master and may be delayed by host sleep/offline. Do not claim a video/UI is publicly live unless DNS, tunnel, gateway, and application are actually tested.

`--budget` is an advisory check, **not** a hard billing cap; provider charges can differ. Provider deadlines and cleanup differ: HF Jobs has a server-side timeout and Vast uses a separate rental-destruction watchdog. Never commit model credentials, private media, output artifacts or lease details into the source Git repository. Do not silently fall back to another provider or rebuild on every invocation.

## Agent decision checks

- *Reuse an already built image on another provider:* use `services` and `run`; do not recreate the Dockerfile or rebuild unnecessarily.
- *A private Git repository cannot be read by public hosted Actions:* choose the local builder; do not make source public without authorization.
- *An exploratory run has not been approved for paid service or private upload:* use `--dry-run` and report the needed approvals; do not assume `--budget` enforces a charge ceiling.
- *A run failed, stalled or leaked resources:* inspect provider status and real lease evidence, then invoke the supported cleanup path. Report actual output/cleanup evidence, not only transport acknowledgement.
