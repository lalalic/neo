"""Bounded synthetic regression; no real user data or external downloads."""
import json
from pathlib import Path
import torch

torch.manual_seed(42)
if not torch.cuda.is_available():
    raise RuntimeError("GPU E2E requires actual CUDA; do not silently fall back")
device = torch.device("cuda")
x = torch.linspace(-1, 1, 128, device=device).reshape(-1, 1)
y = 2 * x + 0.5
model = torch.nn.Linear(1, 1).to(device)
optimizer = torch.optim.SGD(model.parameters(), lr=0.1)
for _ in range(150):
    optimizer.zero_grad()
    loss = torch.nn.functional.mse_loss(model(x), y)
    loss.backward()
    optimizer.step()
with torch.no_grad():
    mse = float(torch.nn.functional.mse_loss(model(x), y).item())
    weight = float(model.weight.item())
    bias = float(model.bias.item())
assert mse < 0.001 and abs(weight - 2) < 0.05 and abs(bias - 0.5) < 0.05
Path('/kaggle/working/result.json').write_text(json.dumps({
    'cuda': True, 'device': torch.cuda.get_device_name(0),
    'mse': mse, 'weight': weight, 'bias': bias,
}))
