# Digital-human playground (数字人 Playground)

A Neo 小程序 for choosing a talking-head (数字人) method on evidence: the
same few-second selfie and the same voice go through several methods, and the
results sit side by side with wall time, GPU time, cost, cost per output
minute and the owner's ratings.

- Page: `web/owner/`, opened at `/apps/digital-human/` (Neo.app menu **数字人
  Playground…** opens it in WebHelm Design Mode beside the focused tab). WebMCP
  tools are `digital_human_*`; `window.neoDigitalHuman` serves WebHelm `js(...)`.
- Service: `server/`. `lab.mjs` keeps the record, `runs.mjs` starts, watches and
  recovers runs, `receipts.mjs` reads what is known about a job, `node.mjs` uses
  the paired node, `media.mjs` checks files with ffprobe, `desk.mjs` is what the
  page can see and do. `methods.json` lists the methods, `runners/` runs them.
- Neo.app gives only `paired-node`, the private link to the Worknode.
- Data: `$NEO_HOME/data/app/digital-human/lab.json` (0600) and `runs/<id>/`.

A run's supervisor is not a child of the service, so updating or restarting the
app never ends a paid job; the service reads its receipt and carries on.

## Methods

| id | family | where | price (USD) |
| --- | --- | --- | --- |
| `musetalk-hf` | lip_sync | HF Jobs A10G via `neo compute run lip-sync-video` | ~$0.0034/s output (measured $0.11 for 33 s) |
| `infinitetalk-kaggle` | regenerate | Kaggle T4 (free quota, 30 GPU h/week) | free |
| `videoretalk-bailian` | lip_sync | `bl video retalk` (loops a short video) | 0.08 CNY/s |
| `happywan-r2v` | regenerate | `bl video ref --model happywan` 720P | 0.6 CNY/s, reference video counted up to 5 s |
| `gnm-v4-worknode` | lip_sync | paired Worknode CPU; original-video GNM geometry and photographic texture retarget | local, no cloud charge |
| `gnm-maya-worknode` | lip_sync | GNM-Maya headless baked rig + Rhubarb phonetic cues, paired Worknode | local, no cloud charge |
| `heygen-avatar`, `kling-lipsync`, `seedance`, `meta-muse` | external | import the finished mp4 | reference price only |

`lip_sync` keeps the original frames and redraws the mouth; `regenerate`
redraws the picture from the reference. No method runs a model on the Mac:
Neo Master only schedules (see the local-model rule in the owner's notes).

The runner prepares inputs with ffmpeg (16 kHz mono WAV; short side 720,
25 fps H.264 video) and then calls the remote service. The Kaggle method keeps
one private dataset `<user>/neo-dh-input` (a new version per run) and one
private kernel `<user>/neo-dh-infinitetalk`, runs one at a time (lock file),
waits for the GPU queue and pulls the result back. It needs a phone-verified
Kaggle account (without it Kaggle gives neither GPU nor internet).

## Spending and approvals

`start_run` of a paid method needs `confirm_cost_usd` at least the estimate;
the page asks the owner with the estimate before it sends that, and the WebMCP
tool is marked `consequentialHint` so an agent asks the owner first. Uploading
the selfie to a service is part of starting a run on it. `delete_run` moves
the run folder to the Trash and never deletes an imported file.

## Commands (`POST api/command`)

`add_source {path, kind?, label?, note?}`, `remove_source {source_id}`,
`start_run {method, video, voice, prompt?, confirm_cost_usd?}`,
`cancel_run {run_id}`, `resume_run {run_id}` (VideoRetalk only: query/download an
already accepted task without paying for another generation), `import_result {path, method?, label?, video?, voice?,
cost_usd?, wall_s?, notes?}`, `rate_run {run_id, lip_sync?, realism?,
identity?, background?, overall?, notes?}`, `delete_run {run_id}`,
`read_log {run_id}`, `reveal {run_id | source_id}`.

Best quality is the highest rating (overall, else the mean of the four
dimensions); best value is the lowest cost per output minute among runs rated
at least 3.5.

## GNM original-video method

The GNM Worknode engine uses the same video and voice IDs as other methods and
returns one full H.264/AAC MP4. GNM is an intermediate personalized head
geometry model, not a synthetic gray head video. The engine tracks the original
video, drives the lower-face mesh from target audio, and warps real mouth
textures into the source frames. It preserves the original room, body, clothing,
pose, and non-mouth image regions before final encoding. Longer speech loops
the source motion. The English-trained callable-lipsync model has not been
validated for Chinese lip accuracy. Clear single-person video <=60 seconds,
voice <=120 seconds, each <=128 MiB.

Only Neo Master orchestrates the paired Worknode via the existing node service.
Install the pinned GNM prediction runtime, head/GLR/GMR weights and
callable-lipsync 0.9.0 + onnxruntime 1.32.0 in the Worknode private
`~/.neo/data/app/digital-human/gnm-runtime-v1` layout (venv, upstream, weights,
audio-deps, ready). Worknode code and selected inputs transfer privately with
bounded chunks and SHA-256 verification; the supervisor has a 900-second
deadline, per-run cancellation and atomic exit status. The output is verified
and fetched back into the existing result folder. No external upload or API
charge. All per-run artifacts remain private on the paired node.

Prototype evidence: 286/286 tracked source frames, 818 rendered frames,
720×1280, 32.69 s speech, approximately 46 s CPU compute; actual end-to-end
duration includes transfer. Mouth quality is subject to visual review.
GNM attribution: Google GNM (https://github.com/google/GNM); callable-lipsync
(https://github.com/callabledev/callable-lipsync), Apache-2.0; its FLAME-derived
mapping requires relevant CC BY 4.0 attribution. No weights are bundled.

Live acceptance: select the same authorized video and voice in the
Playground, start each method separately, observe running then done, open
each MP4 through the authenticated media route, and inspect actual audio
duration, scene preservation, and side-by-side playback. Do not start an
XCTest host against the live node while Neo.app is serving the same ports.

GNM-Maya uses upstream MIT code at b9b143f76f697c1a1c18d234303c86dbd869d5d0
(https://github.com/enriquevelmai/gnm-maya). Its actual semantic rig baker
produces seven viseme meshes with mouth/jaw masks; linear keyframe timing
follows its Maya animation code. Rhubarb Lip Sync v1.14.0 (MIT,
https://github.com/DanielSWolf/rhubarb-lip-sync) runs locally on Neo Master
(16 kHz PCM mono, phonetic mode, one thread), with cue JSON sent privately to
the Worknode. Install the verified v1.14.0 macOS executable under
`$NEO_HOME/data/app/digital-human/gnm-maya-tools/Rhubarb-Lip-Sync-1.14.0-macOS/`;
currently the first-party binary is Intel and needs existing Rosetta.
Worknode's runtime includes the pinned GNM-Maya external Python modules in
`maya-core/`, with links to the existing GNM repo and weights. No Autodesk Maya
install or license is required by this headless variant. Provide proper MIT
notices; retain upstream LICENSE and NOTICE next to installed core.

## Owner-local Worknode methods (optional)

An individually installed, licensed engine can be registered in the owner's
private `digital-human/owner-methods.json` (0600). The same catalog schema
accepts an ID `personal-<lowercase-name>`, provider `worknode-personal`,
family `lip_sync`, free=true, needs=[video,voice], max_voice_s<=120, and no
argv. The ID maps only to a preinstalled private Worknode entry
`gnm-runtime-v1/owner-engines/<id>/run.py`. The owner installs that engine
and obtains any required licenses separately; Neo never bundles it,
downloads it, or automatically enables it for other users. It receives
(runtime directory, selected video name, selected voice name), uses its
private run directory, and writes result.mp4 and result.json. The normal
private transfer, single-node lock, supervisor timeout, cancellation,
checksum, audio/video verification and authenticated media routes apply.
Optionally the bundled compositing engine accepts a verified neutral GNM
mesh array of the matching shape/topology via --neutral-head; the original
photographic frames outside the mouth remain unchanged.

### Model assets

The Sources tab accepts verified compact GLB 2.0 models (up to 24 MiB)
through the existing private source API. They remain separate from video and
voice inputs, and are viewable as rotatable 3D geometry using the shared local
WebGL viewer. A GNM geometry-only fit is an untextured neutral head, not a
photorealistic avatar or a complete animation rig.


### VideoRetalk recovery

The Playground submits once with Bailian's async API, persists the task ID in
the owner-only run folder, then polls/downloads that exact task. A lost
submission response is ambiguous: the same run will not submit again.
Provider status queries and downloads may retry without creating a generation.
A failed, restarted or locally stopped run with a saved nonterminal or successful provider task
offers **恢复取回（不重新生成）**. The action accepts only that run ID and does
not upload input media, alter provider credentials, or create a second charge.
After provider task retention expires, a new explicitly approved generation
is required. No task ID is shown for an unconfirmed submission. Check the
Bailian task history before paying again. The signed-in Neo Personal gateway
and existing Playground route stay unchanged; only the local runner and
owner-intent resume command implement this lifecycle.

### FaceFusion Lip Sync (owner-local)

The optional `personal-facefusion-lipsync` method uses the official
FaceFusion 3.5.4 headless `lip_syncer` processor with `edtalk_256` (model
metadata: Apache-2.0; verify model/upstream licensing independently for
commercial use). It is not Face Swapper and does not replace the scene or
body. EDTalk redraws a face crop, so identity, fine details and mouth quality
need visual comparison. Original reference frames are trimmed or looped to
match the narration. FaceFusion itself handles model downloads and integrity
checks, face selection, content validation and processing.

Install the existing pinned Studio Live FaceFusion runtime on Worknode,
then copy `server/runners/neo-dh-facefusion-lipsync.py` to the private
`gnm-runtime-v1/owner-engines/personal-facefusion-lipsync/run.py` and register
that ID as a free `worknode-personal` lip_sync method in the owner catalog.
Do not bundle models or enable it on other owners' nodes. The adapter invokes
the dedicated FaceFusion Python environment, uses per-run temp/jobs
directories, validates both output streams and their duration, fully decodes
the resulting MP4 and emits the existing result receipt. Existing Worknode
transfer, normalization, cancellation, lock, and result verification remain
unchanged. No paid service or external media upload is needed.
