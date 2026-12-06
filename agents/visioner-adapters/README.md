# Neo Visioner inference adapters

The shared executable `run-visioner.mjs` owns inference configuration and metadata
reuse; Markcut owns normalization, frame sampling, prompts, STT and segmentation.
The legacy product adapter invokes native `agents-relay infer` directly
with capability facts, hard `reasoning: low`, and verified eligible Codex profiles.
No source data or prompt goes to the routing decision engine. It runs exactly the
selected provider/model/profile through Codex with low reasoning and a read-only
sandbox. Semantic segmentation is text-only, with a validated JSON-object result.
No hidden provider fallback or resubmission.

Provision the dedicated `vision-low.config.toml` in CODEX_HOME (or ~/.codex)
using an authorized, image-capable model with low reasoning. On Neo Master the
verified profile is OpenAI `gpt-6-luna`, low. The operator may set
`NEO_VISION_PROFILES` to a comma-separated set of other authorized, verified
low-reasoning vision profiles; the canonical router decides among them.
An unavailable or ineligible route fails closed. Markcut uses its built-in
chronological VTT frame sampling via the ITT hook; an explicit custom adapter
can override both hooks. Projects must authorize external transfer.

The optional existing WebHelm DeepSeek adapter is retained for callers that
explicitly choose it; it is no longer the shared default.

## Markcut execution profiles

The shared Research Agent selects Markcut’s built-in `prototype` profile directly. It prioritizes timestamped speech evidence and uses sparse frame sampling (`--vtt-sample-interval 60`). Local STT runs on Worknode; any external inference requires source-specific authorization. This does not change the shared production Visioner default.

The Harness ships `profiles/prototype.json`, `profiles/product.json` and `profiles/product-bailian.json` with
its shared Visioner. Obtain the installed root using `neo workspace show`
(`harnessRoot`, not the configurable Projects root). For example:

```sh
harness=$(neo workspace show | node -p 'JSON.parse(require("node:fs").readFileSync(0,"utf8")).harnessRoot')
markcut vision ./media --profile "$harness/agents/visioner-adapters/profiles/product-bailian.json"
markcut render video.md --profile "$harness/agents/visioner-adapters/profiles/product.json"
```

The Neo prototype extends Markcut's built-in `prototype`; the Neo product
implicitly extends Markcut's built-in `default`. Each stores only its overrides.
Both profiles explicitly route ITT and text-only semantic segmentation through
`agents-relay infer`; VTT remains Markcut's frame sampling through ITT. No Pi/OpenRouter
free-model guess, browser fallback or large local VLM is introduced. The eligible
vision profile pool remains `NEO_VISION_PROFILES` (default `vision-low`) with hard
low reasoning and provider/model pinned to Relay's decision. Select only verified
image-capable routes. Product does not invent an unverified higher-reasoning route.

Prototype uses Edge TTS, multilingual Whisper tiny on CPU (two threads) and
FFmpeg color-bar image/video placeholders. Product uses Edge TTS, Whisper turbo,
FLUX image generation and Markcut's TTI-to-video fallback. Neither changes authored
resolution. Both retain the default interactive Edit CLI; it is a different RPC
interface, not semantic inference. Provider credentials and source transfer
permission remain prerequisites; product FLUX generation requires compatible
local resources. Direct CLI template flags override the selected file.

Visioner defaults to product-bailian for fresh inference; explicit product remains supported. Previously verified metadata is reused when no profile is explicitly selected, without submitting another cloud request. The specialized `product-elevenlabs.json` profile extends product and changes only STT to ElevenLabs Scribe v3. It is selected directly by authorized project callers (see the [Scribe Skill](../../skills/elevenlabs-stt/SKILL.md)); it must not be selected before source-specific cloud and cost authorization. Prototype
is for Editor/draft work, not Visioner. Project Shortcuts need not pass a profile;
explicit `profile: 'product'` is accepted. Visioner executes the selected profile without transfer-authorization flags. Projects own the selection of permitted inputs. Set `allowInference: false` to prevent fresh inference (local normalization and metadata reuse remain available).
A complete pair of explicit local adapter overrides selects the legacy product template base, not a fallback. Bailian never silently falls back to another provider. Valid metadata reuse and normalize-only do not invoke cloud inference.
Projects must check applicable source rights before passing material to a cloud profile.

Full Markcut Vision prepares authorized independent working copies in place,
including semantic orientation correction and refreshed proxies. There is no
project-level switch or second implementation. Legacy metadata without the
Markcut preparation result must pass through full Vision once; normalization
alone does not establish that result. Keep external capture archives separate.

Tests: `node --test agents/visioner-adapters/*.test.mjs`.

The [Bailian Vision Skill](../../skills/bailian-vision/SKILL.md) describes the default product-bailian profile, provider-specific upload limits and private ASR evidence. Markcut owns core task prompts; provider profiles configure transport. Optional business guidance uses the scoped `customInstructions` fields `itt`, `vtt`, and `segment` (maximum 500 characters each). Legacy `contextText` maps only to segmentation.
