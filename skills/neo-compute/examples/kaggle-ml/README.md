# Kaggle ML experiment provider

Kaggle is a notebook-native **bounded ML/data-science experiment** option, not a Docker provider. Use the [official CLI](https://github.com/Kaggle/kaggle-cli/blob/main/docs/kernels.md) 2.2.6 or newer, an eligible free-quota account, and owner-approved private source upload. Do not use it for [compute farming, web services, LLM endpoints, or image-generation services](https://www.kaggle.com/discussions/product-feedback/766456). Existing HF/Vast Docker and Markcut production providers are unchanged. No automatic Kaggle-to-paid-provider fallback.

```sh
uv tool install 'kaggle>=2.2.6'
kaggle auth login                  # Owner signs in interactively; never expose the token
kaggle quota --format json        # Confirm available quota, no paid plan required
neo compute doctor
# use your verified Kaggle username; the output path must not already exist
neo compute run --provider kaggle --notebook experiment.py --owner USERNAME \
  --accelerator t4 --output result.json=./result.json --max-seconds 1200 --dry-run
# only after approval for consuming free quota and uploading this notebook
neo compute run --provider kaggle --notebook experiment.py --owner USERNAME \
  --accelerator t4 --output result.json=./result.json --max-seconds 1200 \
  --allow-run --allow-upload
```

Source `.py` or Jupyter `.ipynb` (4MiB maximum) is staged privately, without internet or data-source mounts. Old code-cell outputs and Kaggle-specific notebook metadata are removed; this is not a secret scrubber. Inspect all source/metadata/attachments before authorizing upload. The configured CLI username must match --owner; the provider enforces actual account authorization. Write declared flat output names under `/kaggle/working/`. The runner creates a unique private notebook/version, verifies the push receipt, checks pinned version status, preflights and downloads only named outputs up to 256MiB combined and refuses local overwrites. The GPU quota read is advisory; capacity may queue, and requested accelerator may differ from allocated device. The experiment asserts actual CUDA and measures regression error; inspect `result.json` (`cuda=true`, actual `device`, MSE <0.001, weight≈2, bias≈0.5). Fixture tests do not prove actual GPU use.

The local deadline and provider-side run timeout are independent; a queued job may still exist after the caller stops. If interrupted or uncertain, inspect the exact private receipt: `neo compute kaggle-status --lease ABSOLUTE_PATH`; `neo compute cleanup --lease ABSOLUTE_PATH` confirms release only when the pinned version is terminal. Official CLI has no verified cancel endpoint; stop a still-running job in the Kaggle UI if needed. The private notebook is retained to prevent deleting any newer owner-created version (Kaggle delete removes the entire notebook). The owner can delete an unwanted notebook via normal Kaggle controls. Never retry an ambiguous push or claim that a lease timeout proves release.
