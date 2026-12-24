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
neo compute lip-sync assets/portrait.jpg assets/voice.mp3 --background assets/shot.mp4
neo compute lip-sync assets/portrait.jpg assets/voice.mp3 assets/talking.mp4
```

For a **video** visual, the command instead uses the frame-preserving
[video-to-video workload](../lip-sync-video/README.md), retaining the original
room and motion. It no longer extracts an inset portrait from a video.

The still-portrait shortcut defaults to dry-run, normalizes voice to mono
24 kHz WAV and visual to RGB PNG, and auto-names the output. On explicit
spend/upload consent add `--allow-spend --allow-upload`. Optional background
for the still-portrait workflow is a separate editable Markcut layer; only
portrait and speech go to the GPU. Paste the actual returned `markcutScene`
into Markcut, verify output and provider cleanup, and avoid duplicate narration.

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
