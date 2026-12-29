# GNM speaking head (experimental)
Input: portrait.png (or video first frame via local CLI) and speech.wav. Output:
result.mp4 (512×512, 25 fps H.264 with the input audio). The current renderer is
a frontal, untextured 3D head, not a replacement of lips in the source video.
Hair, clothing, lighting and source background are not reconstructed.

Pipeline: pinned Google GNM v4 GLR/GMR CPU prediction → fixed identity →
PocketSphinx ARPABET phone timings → hand-mapped OpenXR controls → official
OpenXR-to-PCA converter → GNM mesh deformation → software rasterization and
FFmpeg. English acoustic model only; other languages/dialects need independent
validation and a multilingual expression driver. No neural audio-to-face
quality is claimed. The reconstruction and geometry are actual GNM.

Local Apple Silicon or Linux Python 3.12 setup (only on a permitted compute
machine, not Neo Master):
```sh
git clone https://github.com/google/GNM.git upstream
git -C upstream checkout 786bc242b0c37c40009c585baf5de4a3ee1c4539
uv venv --python 3.12 .venv
uv pip install --python .venv/bin/python -c constraints.txt './upstream[predict]' pocketsphinx==5.0.4
.venv/bin/python weights.py weights
.venv/bin/python inference.py --portrait portrait.jpg --speech speech.wav --output result.mp4 --weights weights
.venv/bin/python -m unittest test_motion
```

Weights are pinned by source, revision, byte size and SHA-256, downloaded from
public Google HF repositories; no private materials are transmitted by inference.
The Dockerfile uses the shared Neo Compute batch protocol. Review before build:
```sh
neo compute build --dockerfile skills/neo-compute/examples/gnm-lip-sync/Dockerfile --name gnm-lip-sync --dry-run
neo compute run gnm-lip-sync --provider hf --input portrait.png=portrait.png --input speech.wav=speech.wav --output result.mp4=result.mp4 --dry-run
```
Publish the image only through the supported build route and use real cloud
compute only after provider spend and upload authorization. The CPU prototype
does not use CUDA even when scheduled on a GPU host; GPU optimization is future
work. Do not advertise this as a photorealistic model.

To reuse the same fitted identity, first pass `--avatar-out avatar.npy`; later
pass `--avatar-in avatar.npy` alongside the new speech and output. The optional
artifact contains fitted identity coefficients (not a self-contained textured
GLB); keep it private and use the same pinned GNM version.

Worknode acceptance (Apple Silicon, 36 GB RAM, public synthetic GNM sample):
3.9437 s voice, 99 frames, 33 phone segments, 15 active controls, 22.63 s
initial generation; warm fit and export 12.06 s. New 2.307 s voice driven by
reused .npy identity: 58 frames, 24 phone segments, 5.29 s. H.264 and AAC
streams checked with ffprobe; frame hashes differ. Two motion tests passed.
