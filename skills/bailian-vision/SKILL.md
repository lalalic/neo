---
name: bailian-vision
description: Use authorized Bailian CLI image/video understanding and Fun-ASR with the shared Markcut product-bailian profile or source-bound STT adapter.
---

# Bailian Vision and ASR

Use Markcut Vision for media perception. The shared Visioner defaults to this profile for fresh inference without transfer-authorization flags. Use allowInference: false when fresh inference must be disabled. Ordinary owner-authorized Vlog inputs need no repeated approval; restricted sources remain subject to their project rights and transfer rules. It extends product:
Qwen VL for images, Qwen Omni for audio/video, Fun-ASR for timestamped speech,
and the existing Relay text-only semantic segmentation Agent. No hidden
provider fallback. The profile explicitly selects direct ITT, VTT, Fun-ASR
and Relay semantic inference; Markcut retains bounded two-video concurrency
and its local media queue. Provider failures are reported. For owner-authorized VTT only, allow one bounded retry on a confirmed request/transport timeout per adapter invocation (240s provider timeout); the owner accepts possible duplicate inference charges for this retry. Cache successful source/prompt/model-bound chunks, never automatically retry other failures or a pending submission left by a previous invocation. Fun-ASR retains its strict no-uncertain-retry policy. Select only when the owner has approved this source,
cloud transfer to DashScope China (Beijing), and paid processing. Public
availability or another provider's permission is not authorization.

Require the installed official `bl` CLI, FFmpeg/ffprobe, and authorized
DashScope API key supplied by environment or the CLI's private credentials.
Never print secrets or raw vendor storage URLs. Resolve installed resources:

```sh
harness=$(neo workspace show | node -p 'JSON.parse(require("node:fs").readFileSync(0,"utf8")).harnessRoot')
markcut vision ./media --profile "$harness/agents/visioner-adapters/profiles/product-bailian.json"
```

For a separately authorized STT-only call on a full, verified source's
extracted audio:

```sh
node "$harness/agents/visioner-adapters/bailian.mjs" stt --input ./audio.mp3 --output-dir ./speech --confirm-cloud-upload
```

Verify the audio SHA-256 against the `.fun-asr-source.json` manifest and the
raw `.fun-asr.json` and normalized `.transcript.json` hashes; retain all three
privately with WebVTT. ASR output is not Scribe JSON. Unknown speaker IDs
remain unknown; non-speech audio events are unavailable in this ASR output,
not zero. In Markcut metadata distinguish supplied, transcribed, no-audio,
skipped, disabled, and failed speech. A partial result after failed STT is
not successful speech-aware analysis. No repeat charges after a verified
cache hit. Do not blindly retry an uncertain cloud submission.

Omni sends only metadata-stripped 2fps, time-preserving pieces (220000 bytes maximum per piece) with audio when present. Default low is max 360px and 25s per piece. Markcut --input-quality medium/high/original selects 720px/1080px/source dimensions respectively, with a higher bitrate and shorter pieces. Original retains source resolution, not original encoded bytes. Quality participates in the private chunk cache. Higher presets may incur more calls; never exceed the established byte cap.
Observe the piece-relative timestamps and original interval mapping.
Do not expose originals or change canonical source resolution. Use explicit
source authorization for image uploads too. The model's times and inferred
emotions are approximate; ASR times are the separate speech evidence.
Visioner reports observations; Director owns story, hooks and selection.
