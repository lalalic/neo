"""Retrieve official model files for private runtime inference, not redistribution."""
import subprocess
from pathlib import Path
from huggingface_hub import snapshot_download

root = Path("/opt/musetalk/models")
# Retain the exact file revisions tested against upstream. No alternate mirror.
for repo, revision, dirname, patterns in [
    ("TMElyralab/MuseTalk","b32b9e5e6dcb70f4c9206ca35d094a6e9eec5975","",["musetalkV15/musetalk.json","musetalkV15/unet.pth"]),
    ("stabilityai/sd-vae-ft-mse","31f26fdeee1355a5c34592e401dd41e45d25a493","sd-vae",["config.json","diffusion_pytorch_model.safetensors"]),
    ("openai/whisper-tiny","169d4a4341b33bc18d8881c4b69c2e104e1cc0af","whisper",["config.json","preprocessor_config.json","model.safetensors"]),
    ("yzd-v/DWPose","1a7144101628d69ee7a3768d1ee3a094070dc388","dwpose",["dw-ll_ucoco_384.pth"]),
]:
    snapshot_download(repo_id=repo, revision=revision, local_dir=str(root/dirname),
                      allow_patterns=patterns)
parsing=root/"face-parse-bisent"
parsing.mkdir(parents=True,exist_ok=True)
if not (parsing/"79999_iter.pth").is_file():
    subprocess.run(["gdown","--id","154JgKpzCPW82qINcVieuPH3fZ2e0P812","-O",str(parsing/"79999_iter.pth")],check=True,timeout=120)
if not (parsing/"resnet18-5c106cde.pth").is_file():
    subprocess.run(["curl","--fail","--location","--max-time","120","https://download.pytorch.org/models/resnet18-5c106cde.pth","-o",str(parsing/"resnet18-5c106cde.pth")],check=True)
