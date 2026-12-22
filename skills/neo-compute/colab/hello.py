"""Harmless CPU fixture for interactive notebook verification."""
import os
from pathlib import Path

source = Path(os.environ["NEO_GPU_INPUT_DIR"]) / "message.txt"
target = Path(os.environ["NEO_GPU_OUTPUT_DIR"]) / "result.txt"
target.write_text("Hello Neo: " + source.read_text(), encoding="utf-8")
