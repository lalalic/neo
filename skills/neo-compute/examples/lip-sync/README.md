# OpenSpline lip-sync batch workload

Generates a speaking portrait MP4 from `portrait.png` and `speech.wav` using the
OpenSpline low-quality, single-GPU pipeline and the existing Neo Compute batch
runtime. No separate GPU CLI or provider-specific HTTP server. The production
Docker CMD always selects GPU; the upstream test backend is for local transport
verification only and does not animate the lips.

## Agent workflow: one command, then Markcut

Run from the folder owning `video.md`. Put authorized portrait and voice assets
under its `assets/` directory, and pick a new output name.

```sh
neo compute lip-sync assets/portrait.jpg assets/voice.mp3 assets/talking.mp4 --dry-run
# If a background image or moving shot is desired:
neo compute lip-sync assets/portrait.jpg assets/voice.mp3 assets/talking.mp4 \
  --background assets/shot.mp4 --dry-run
```

The command normalizes PNG/JPEG/WebP to RGB PNG and speech to mono 24 kHz PCM WAV
locally; supports audio up to 120 seconds. Requires ffmpeg/ffprobe. Default:
HF L4, 1800 seconds, US$1 advisory budget. Optional provider/flavor/budget/deadline
overrides use the existing Compute contract. Dry-run validates and prepares
inputs temporarily without renting or uploading; it returns source paths and
a ready-to-use `markcutScene`. After explicit spend/upload authorization, repeat
the same command with `--allow-spend --allow-upload` in place of `--dry-run`.
On success the output is checked for H.264/AAC and comparable duration, written
atomically without overwriting, and the returned JSON includes the scene.

Paste `markcutScene` into the active Markdown; keep the MP4 with the project
assets. Example (video supplies its existing voice track):

```md
## SpeakingPortrait
- video src:assets/talking.mp4
```

Optional `--background` uses a separate local background image or shot video
with a bottom-right speaking-portrait inset. The background is never uploaded;
a video background is muted and must be at least the speech duration (prepare an
intentional loop first if shorter).
Editable layering stays in Markcut, not baked into the generated MP4. This is
picture-in-picture, **not** background removal or video-to-video lip retiming.
Do not add a second copy of the same narration/audio to the scene. Verify and
render the actual Markdown, inspect real playback and speech, and verify the
GPU lease ended. Use material you own or have permission to animate. Do not
claim success from dry-run, job acceptance or container readiness.

## Advanced: build or direct batch API

Usually no rebuild is needed. When changing the model adapter, run from the
Neo Git root:

```sh
neo compute build --dockerfile skills/neo-compute/examples/lip-sync/Dockerfile --name lip-sync --dry-run
neo compute build --dockerfile skills/neo-compute/examples/lip-sync/Dockerfile --name lip-sync --push
neo compute run lip-sync --provider hf --flavor l4x1 \
  --input portrait.png=/absolute/path/portrait.png \
  --input speech.wav=/absolute/path/speech.wav \
  --output result.mp4=/absolute/path/result.mp4 \
  --max-seconds 1800 --budget 1 --dry-run
```

Only after authorization repeat the run with `--allow-upload --allow-spend`.
The same image can run via `--provider vast --gpu 'RTX 4090'`. No second model
service or GPU CLI is required.

## Runtime and models

The base is an immutable, publicly pullable amd64 OpenSpline CUDA 12.6 image.
Its dependencies and upstream OpenSpline source are already installed, so this
Dockerfile adds only the model invocation/MP4 adapter. The upstream source
revision used in the recovered environment is
`1e5f2b06e6c3dfc68e59ab9bfb3b30997d51caf9`. The upstream `models --quality low`
command downloads its pinned public low-profile avatar and audio model
revisions at run time. Model weights are not published with the Neo source or
baked into a new image; network access, first-use model transfer, GPU RAM and
provider deadlines must be verified in the paid E2E. No private HF API key is
needed for public model downloads. The model and worker use loopback only.

## No-spend local verification

Use the pinned public upstream checkout with Python 3.11, ffmpeg and ffprobe:

```sh
# Set OPENSPLINE_ROOT to the locally cloned public upstream checkout.
git -C "$OPENSPLINE_ROOT" checkout 1e5f2b06e6c3dfc68e59ab9bfb3b30997d51caf9
uv venv --python 3.11 /tmp/neo-openspline-test
uv pip install --python /tmp/neo-openspline-test/bin/python \
  "$OPENSPLINE_ROOT/packages/server" "$OPENSPLINE_ROOT/packages/python[media]"
cargo build --locked --manifest-path skills/neo-compute/runtime/Cargo.toml --target-dir target
/tmp/neo-openspline-test/bin/python skills/neo-compute/examples/lip-sync/test_runtime.py \
  --upstream "$OPENSPLINE_ROOT" --runtime target/debug/neo-compute-runtime
```

The test posts public sample portrait and generated audio to the compiled
Rust Compute wrapper, starts one job, rejects duplicate start, downloads the
MP4, and validates codec and duration. The CPU backend emits a static image;
this verifies the integration, not lip-sync quality. A real GPU acceptance
must confirm moving mouth frames with speech, positive-duration A/V output,
provider cleanup, and costs. No paid resources are created by this test.

Upstream: https://github.com/openspline/openspline (MIT code license; model
usage remains governed by the corresponding upstream model licenses).
