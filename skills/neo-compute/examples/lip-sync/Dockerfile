# Reuse the anonymously pullable, immutable linux/amd64 OpenSpline CUDA 12.6
# environment. Neo Compute supplies its own Rust runtime; no old HTTP entrypoint.
FROM --platform=linux/amd64 ghcr.io/lalalic/neo-openspline@sha256:2c6f3d779302f6cc435a775408b95fa0100412921e06bfdcb783715e26e4970e
WORKDIR /opt/openspline
COPY skills/neo-compute/examples/lip-sync/inference.py /opt/neo-lip-sync/inference.py
RUN /opt/openspline/.venv/bin/python -m py_compile /opt/neo-lip-sync/inference.py
ENV PYTHONUNBUFFERED=1 HF_HUB_DISABLE_XET=1
CMD ["/opt/openspline/.venv/bin/python", "/opt/neo-lip-sync/inference.py"]
