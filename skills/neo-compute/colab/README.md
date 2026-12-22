# Google Colab — interactive batch provider

Colab is a third native CLI provider, **not** an unattended rental service.
[Google's FAQ](https://research.google.com/colaboratory/faq.html) restricts
remote control and distributed workers on free managed runtimes and prohibits
deepfake creation on all managed runtimes. Do not use this provider to bypass
those rules, create deepfakes, serve a web application, or buy credits. Google also
provides an [official Colab CLI](https://github.com/googlecolab/google-colab-cli)
and [MCP API](https://developers.google.com/colab/api/reference/mcp) for supported
programmatic access. This adapter deliberately uses the manual notebook exchange;
it does not configure OAuth or allocate a runtime through those APIs.

## CPU smoke test / usage

From the Neo checkout (or use the installed skill's colab/hello.py):

```sh
mkdir -p /tmp/neo-colab-demo
printf 'from notebook\n' > /tmp/neo-colab-demo/message.txt
neo compute run --provider colab \
  --colab-script skills/neo-compute/colab/hello.py \
  --colab-job /tmp/neo-colab-demo/job \
  --input message.txt=/tmp/neo-colab-demo/message.txt \
  --output result.txt=/tmp/neo-colab-demo/result.txt \
  --allow-upload
```

Add `--dry-run` to validate without creating files. The non-dry run only
creates local files; no runtime is created and nothing is uploaded by Neo.
The job directory must not exist. An optional registered batch service name
is a label, not a promise that its Docker image works in Colab.

1. Open [Colab](https://colab.research.google.com/) and upload **job.ipynb**.
2. Choose a free CPU runtime for this smoke test. Review the source printed
   by the first code cell and the worker code before running the final cell.
3. The final cell asks you to upload **request.json** and enter the separate
   **token.txt** contents in a hidden prompt. Never add the token to a cell,
   share it, or upload the job directory as a whole.
4. Run that cell once. Download **neo-result.json**. Disconnect and delete the
   runtime using Colab's UI; clear saved notebook output if sensitive.
5. On the host, import the result:

```sh
neo compute colab collect --job /tmp/neo-colab-demo/job \
  --result ~/Downloads/neo-result.json
cat /tmp/neo-colab-demo/result.txt
```

Expected: `Hello Neo: from notebook`. Keep job files private; delete the
job directory and downloaded envelope when no longer needed.

## Contract

Use a reviewed UTF-8 Python adapter (up to 256 KiB) which reads named files
from `NEO_GPU_INPUT_DIR` and writes named files to `NEO_GPU_OUTPUT_DIR`.
Dependency setup must be done visibly in the notebook with user approval;
Docker images and their dependencies are not automatically portable.
The adapter is executed once, with the usual 180–1800 second process timeout.
The job uses the v1 batch naming conventions, 64 MiB aggregate input/output
limits, and an offline file exchange instead of the HTTP wire protocol.
The notebook does not start a server, tunnel or polling loop.

Each job gets a new random 256-bit HMAC-SHA256 key. Request authentication
binds job ID, inputs, expected outputs, adapter digest and timeout; the result
binds job ID and named output bytes. Results from a different job, modified
envelopes, missing outputs and overwrite attempts are rejected. The key is
stored locally in a private file and entered separately; authentication
does not encrypt data or attest to Google's runtime identity. The user
must trust the notebook/adapter and explicitly approve transferring inputs.
The result is published create-if-absent, per file, as with other providers.
