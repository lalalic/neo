FROM python:3.12-slim-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends git ffmpeg libgl1 libglib2.0-0 libgomp1 && rm -rf /var/lib/apt/lists/*
COPY skills/neo-compute/examples/gnm-lip-sync/constraints.txt /tmp/gnm-constraints.txt
RUN git init -q /opt/gnm/upstream && git -C /opt/gnm/upstream fetch --depth=1 https://github.com/google/GNM.git 786bc242b0c37c40009c585baf5de4a3ee1c4539 && git -C /opt/gnm/upstream checkout --detach FETCH_HEAD && pip install --no-cache-dir -c /tmp/gnm-constraints.txt '/opt/gnm/upstream[predict]' pocketsphinx==5.0.4
WORKDIR /opt/gnm
COPY skills/neo-compute/examples/gnm-lip-sync/ /opt/gnm/
ENV PYTHONUNBUFFERED=1 OMP_NUM_THREADS=4 OPENBLAS_NUM_THREADS=4
CMD ["python","/opt/gnm/inference.py"]
