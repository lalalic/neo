# TENSORA Worknode verification (2026-12-29)

Internal evaluation only; no production deployment, payment, or personal photo upload. [TENSORA Community and commercial terms](https://github.com/DOGMA-Js/tensora-3d-studio/blob/main/COMMERCIAL.md) allow internal use and finished assets subject to their input/third-party rights, but customer-facing fitting/generation functionality requires a written commercial license. The example photos have separate terms; no public repost.

**Source:** DOGMA-Js/tensora-3d-studio commit 9c4baea6f0debc395ce33e52ec8270d22ff58ef5, pinned GNM 69a73d4e70c0daacdb2af9e71cc8e52260868781. Worknode Apple M3 Pro, 36 GiB RAM, macOS 27.3.1, ARM64 Python 3.12.13. Downloaded eight official model files, verified SHA256 and 17,821-index head/body mapping, isolated environment and offline test. UV did not accept extensionless codeload URL; used exact archive downloaded into temporary directory and verified its pinned SHA256 before installing the same pinned requirements. No changes to source or system/global packages.

**Real API E2E:** local Studio opened an authenticated browser-equivalent session, fetched Example C official synthetic archive, posted 8 body and 4 face views to normal /api/jobs, polled to success, got textured mesh, used rig preview and actual /api/rig/.../export with 'library' expression animation. No simulated output or reused prebuilt mesh.

| Evidence | Measured |
|---|---:|
| End-to-end fit wall time | 90.71 s |
| Rig materialization + export | 6.74 s |
| Base topology | 37,105 vertices / 74,000 triangles |
| Textured GLB | 9,736,408 bytes |
| Portable animated GLB | 119,062,848 bytes |
| GLB ZIP + source/license notices | 90,800,943 bytes |
| Skinning joints | 88 |
| Morph targets per mesh | 735 (including expression 383 + shape 352) |
| Skinned primitives | 6 of 6 |
| Embedded images / materials | 1 / 6 |
| Maximum normalized skin weight sum error | 1.79e-7 |
| Actual expression clips with changing weights | 18 |

Portable rig SHA256 b8486e6270bd71d13fe1cc07d7b718fe6aad1e11dd837a1c5ed67625d260e17a. Expanded GLB primitives duplicate topology vertices (231,564 vertex entries), not the original 37,105 distinct topology vertices.

**Actual visual check**: fresh isolated headless Chrome loaded the completed job on Worknode, dismissed the official photo guide, displayed real textured front and left views, opened rig controls (383 expression / 352 shape), selected expression-library motion and rendered mouth-open expression. Canvas 1333x1115, zero JS page errors. Both temporary Studio instances and test browser ended. No main browser tab or active services modified.

**Limit/decision:** geometry and texture fit are promising for a reusable body; bald head, underwear appearance, and no separate hair/clothes meshes match the built-in scan constraints. It does not prove high-fidelity reconstruction of a real clothed person, body-motion cloning from a video, or iPhone runtime. ~119MB rig needs LOD and reduced/mapped expression targets for mobile. Use worknode test only as a reference; no direct commercial integration before license review or independent GNM-based implementation.

Artifacts and notices retained privately on Worknode, including four rendered screenshots. No sample media or weights committed.
