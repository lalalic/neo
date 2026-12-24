# OpenSpline lip-sync batch workload

Generates a speaking portrait MP4 from `portrait.png` and `speech.wav` using the
OpenSpline low-quality, single-GPU pipeline and the existing Neo Compute batch
runtime. No separate GPU CLI or provider-specific HTTP server. The production
Docker CMD always selects GPU; the upstream test backend is for local transport
verification only and does not animate the lips.

## Agent workflow: one command, then Markcut

Run from the folder owning `video.md`; use authorized local media.

```sh
neo compute lip-sync assets/portrait.jpg assets/voice.mp3
neo compute lip-sync assets/person.mp4 assets/voice-video.mp4
neo compute lip-sync assets/person.mp4 assets/voice-video.mp4 --background assets/shot.mp4
# Optional explicit destination; otherwise assets/talking-<timestamp>.mp4
neo compute lip-sync assets/person.mp4 assets/voice-video.mp4 assets/talking.mp4
```

Without permission flags, or with `--dry-run`, the command prepares assets in a
private temporary workspace and returns a plan without renting/uploading.
After explicit spend and upload authorization use `--allow-spend --allow-upload`.
The audio stream (including from video) is normalized to mono 24 kHz WAV; voice
must be ≤120 seconds. Still visuals become RGB PNG. Video visuals ≤30 seconds
use local Apple Vision person segmentation and face detection on macOS 12+,
Python 3 with OpenCV/NumPy, Swift, and FFmpeg/FFprobe. Select a clear single-face
frame and neutral-matte head-and-shoulders portrait. If no explicit background
is supplied, remove segmented people from source frames, approximately inpaint
hidden pixels, and loop/truncate the muted background to the voice duration.
If too much of the shot is hidden, supply an explicit background instead.
This is not original-body motion or video-to-video mouth retiming. Inpainted
pixels, especially behind a large person, are not the true hidden scene.

Explicit background always overrides source-derived background, and must be a
local image or a video at least as long as the normalized voice. Backgrounds
never go to the GPU. Only the portrait PNG and speech WAV are uploaded.
Default HF L4, 1800 seconds, US$1 advisory budget. Reuse the existing image.
Dry-run validates inputs and returns a planned output and editable
`markcutScene`; the actual command atomically writes the verified H.264/AAC
speaker output and, when derived, a separate muted `*.background.mp4` sidecar.
Neither file overwrites existing media.

Paste the returned actual `markcutScene` into Markcut. With a background,
the scene is an editable picture-in-picture layout, not an alpha-keyed render.
The speaker clip already contains narration: do not add duplicate audio.
Verify actual rendering and playback and confirm GPU cleanup. Do not claim
success from a dry-run, provider acceptance, or container readiness.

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
