FROM --platform=linux/amd64 nvidia/cuda:11.8.0-cudnn8-runtime-ubuntu22.04
ENV DEBIAN_FRONTEND=noninteractive PYTHONUNBUFFERED=1 HF_HUB_DISABLE_XET=1
RUN apt-get update && apt-get install -y --no-install-recommends python3 python3-pip python3-venv git ffmpeg curl libgl1 libglib2.0-0 ca-certificates && rm -rf /var/lib/apt/lists/*
RUN python3 -m venv /opt/muse-venv
ENV PATH=/opt/muse-venv/bin:$PATH
RUN pip install --no-cache-dir 'pip<24.2' 'setuptools<70' wheel && \
    pip install --no-cache-dir torch==2.0.1 torchvision==0.15.2 torchaudio==2.0.2 --index-url https://download.pytorch.org/whl/cu118
RUN git clone https://github.com/TMElyralab/MuseTalk.git /opt/musetalk && \
    cd /opt/musetalk && git checkout 69963839c0cdb66f63a6530c98a329dc3015138b
WORKDIR /opt/musetalk
# Pinned inference dependencies. Do not install Gradio or training-only TensorFlow.
RUN pip install --no-cache-dir numpy==1.23.5 diffusers==0.30.2 accelerate==0.28.0 \
    opencv-python==4.9.0.80 opencv-python-headless==4.9.0.80 soundfile==0.12.1 transformers==4.39.2 huggingface_hub==0.30.2 \
    librosa==0.11.0 numba==0.60.0 einops==0.8.1 omegaconf gdown==7.0.1 requests imageio ffmpeg-python \
    mmengine==0.10.7 albumentations==1.3.1 && \
    pip install --no-cache-dir --no-build-isolation chumpy==0.70 && \
    pip install --no-cache-dir 'mmcv==2.0.1' -f https://download.openmmlab.com/mmcv/dist/cu118/torch2.0/index.html && \
    pip install --no-cache-dir 'mmdet==3.1.0' 'mmpose==1.1.0'
ENV PYTHONPATH=/opt/musetalk:/opt/musetalk/musetalk/utils
COPY skills/neo-compute/examples/lip-sync-video/inference.py skills/neo-compute/examples/lip-sync-video/patch_upstream.py skills/neo-compute/examples/lip-sync-video/weights.py /opt/neo-video-lip/
RUN python /opt/neo-video-lip/patch_upstream.py /opt/musetalk && python -m py_compile /opt/neo-video-lip/*.py
CMD ["/bin/sh","-c","python /opt/neo-video-lip/weights.py && python /opt/neo-video-lip/inference.py"]
