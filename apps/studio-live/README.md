# Sprite Studio / Live camera head

`/apps/studio-live/` is a separate, signed-in camera effect; it is not the
Rodin Studio, Neos Responses API, screen recorder, or desktop Sprite loader.
The browser tracks video. The optional GNM scan flow captures silent local video and still frames; it sends selected frames only to the owner’s Neo Master on explicit generation. There is no third-party inference, microphone capture, identity matching or payment. A large opaque 3D cartoon head
covers the selected face when tracked. On lost tracking, the preview goes
blank. It is not an anonymization product and does not mask bystanders.

## Personal GNM Head scanner

Use the camera to capture neutral/front, left and right views, then a closed-eye,
open-mouth and smile calibration. Video recording is bounded to 2–20 seconds
without audio; at most three neutral frames are sampled. Photo and video
downloads stay on the browser device. Generation transfers at most eight
640-pixel JPEG frames to the signed-in owner service on Neo Master. The service
uses the already installed, digest-verified GNM v4 checkpoints and pinned local
Python runtime in `~/.neo/data/app/sprite-studio-gnm/runtime-gnm-v4`, without
third-party calls. The GMR per-frame identities are combined by median (not a
joint optimization or full-body reconstruction). Calibrated expression
deltas are evaluated on the shared identity; all three must be present for a
Live-compatible rig. The GLB is neutral, opaque and untextured; hair, clothing
and texture reconstruction are not implemented.

Generation is asynchronous and bounded; raw JPEGs are deleted on completion or
restart. A successful new model replaces the previous server model; failure
preserves the previous completed model. The private model and its GNM identity
parameters are stored under the mini app data directory, until deleted.
Download the GLB or use the calibrated result as a persistent browser avatar.
A static result is preview/download only. With the camera stopped, the model
preview offers a turn slider and, for calibrated models, jaw, smile and blink
sliders; these do not request camera access.

WebMCP uses the studio_live_ prefix (status, start_camera, stop_camera,
capture_photo, record_video, stop_video, save_photo, save_video, clear_captures,
generate_model, cancel_generation, download_model, apply_model, delete_model,
select_avatar). Camera/media capture and generation require the owner's visible
per-page Agent-control checkbox, and generating requires explicit local-transfer
confirmation. Status only returns metadata, never image bytes. The window
neoStudioLive API is the fallback for browsers without native WebMCP.

## GNM full-head live composition

For a generated GNM v4 GLB, Live aligns the anatomical mesh using the official
sparse-68 landmark correspondence and a browser-side perspective camera.
The tracked MediaPipe rotation and a camera-space translation fit drive the
existing full head, preserving the personal model's geometry. This avoids the
neck-inclusive bounding-box scale used for generic avatars. The GNM neck bib
is clipped below the anatomical chin during Live (not during standalone
preview), preserving the original clothes.

The same-origin MediaPipe Selfie Multiclass model estimates hair, facial skin
and accessories around the selected head. A conservative local edge expansion
and neighboring-background fill remove residual source head pixels outside the
projected mesh. The fill approximates occluded background; it is not true
background recovery, hair reconstruction, or anonymization. Complex backgrounds,
long hair beyond the tracked region, accessories, and extreme poses can leave
artifacts. A bounded mask refresh with tracked translation/scale keeps the
browser responsive; no webcam frames are transferred to a service for Live.
This is a real-time approximation to the official GNM camera-space overlay,
not the full per-frame GMR/JAX Fitter or 383-dimensional expression pipeline.
The original GLB and three calibrated expression channels remain compatible.

The GNM sparse-68 landmark data is from the upstream Apache-2.0 repository
(commit 786bc242b0c37c40009c585baf5de4a3ee1c4539); see GNM.LICENSE.
The pinned multiclass segmentation checkpoint is served with the app, not from
a third-party CDN at runtime.

## Upper-body avatars

Select a bust in **半身数字人**: hoodie, pilot or host. These original stylized
characters use the same face landmark, expression and pose rig as the existing
heads, with separate shoulders, neck and clothing geometry. The camera frame
is not shown in this mode: only the character and a rendered background.
The upper torso has a small face-pose-driven lean, not independent body or
hand tracking. Switching modes preserves the current camera track; losing
face tracking hides the entire output. No webcam frames are sent to a server.

## FaceFusion (experimental live face swap)

FaceFusion 3.5.4 (upstream commit a498f3d6182e318fdb0d9ec0f597f1a15b7a559d)
runs on the owner’s selected Neo Master or Worknode using its local CoreML/CPU runtime. It is a
separate face-swap mode: the camera subject’s hair, head profile, clothing,
and background remain, so this is not full-head replacement. HyperSwap 1a
256 uses ResearchRAIL weights; evaluate the applicable license before
commercial deployment. The original avatar and GNM modes remain browser-local.

The private runtime lives at ~/.neo/data/app/studio-live-facefusion/v3.5.4.
Install the pinned upstream tag in upstream/ and its exact requirements in
.venv/ using Python 3.12. Run server/facefusion_worker.py --prepare with
PYTHONPATH set to upstream/ and working directory upstream/. This uses the
official model prechecks and content analyser integrity check. Only after
successful model download write the pinned upstream commit to models-ready.
Only write ready after genuine fixture inference succeeds. The app blocks
startup when free storage is below 8 GiB, or models are unverified. No automatic runtime downloads occur in
the live session.

The user selects a local authorized source portrait and checks the explicit
consent field before starting the camera. A single owner-only worker receives
a bounded 640-pixel JPEG per request and returns the result. There is one
outstanding frame at a time, so stale frames do not queue. Source identity and
frames stay in worker memory; there is no media persistence, microphone or
third-party media transfer. The worker rejects multiple faces, preserves
upstream content checks, and is terminated on Stop or a 25-second idle
timeout. Frame rate reflects local inference plus the HTTPS round trip, not a
guaranteed 30 fps.

## Replaceable head

Choose **栗子少年** or **薄荷旅人**, or import a local **GLB 2.0**. The
thumbnail previews the current shape without requesting camera access. A
successful switch replaces only the geometry and materials; the camera track,
MediaPipe instance and pose smoothing are unchanged. The page keeps a single
optional imported model for this open page only. Import, decode and preview
are entirely local; refresh defaults to the first built-in.

A whole `neo-live3d` character works too: its head, eyelids, lips and mouth are
taken from the model with their real proportions, and the body is left out.
It is sized from its own chin and crown, so hair and ears stay covered.
Sprite Studio's **用到实时镜头** stores that character in same-origin IndexedDB, so
it is offered here as **我的角色** after a refresh until **移除我的角色**.
Ordinary imports still last for this open page only.

For other models, prepare a **head-only** neutral pose facing **+Z**, **Y up**; in Blender export
the object with Shape Keys enabled in binary GLTF (GLB). Use real POSITION
morph targets whose names are supplied in `mesh.extras.targetNames`, such as
`eyeBlinkLeft`, `eyeBlinkRight`, `jawOpen`, `mouthSmileLeft` and
`mouthSmileRight`. Combined `blink` and `smile` are supported, as are common
case/underscore variations, `blink_l/r`, `aa` and `happy`. Provide a real
nonzero displacement for each expression. The card stops at an explicit
error and leaves the previous model intact if the necessary rig is absent.

The loader only accepts self-contained, uncompressed triangle geometry
(12 MiB / 120k vertices maximum), opaque base-colour materials, optional
embedded PNG/JPEG base-colour textures and UV0. It does not load URLs, external
buffer or image files, sparse data or compression extensions, and it ignores
armatures and animation tracks except for `neo-live3d` characters. It does not reconstruct morphology in arbitrary
unrigged GLBs. Resize texture images to no more than 2048 px per side. A mesh
with gaps or transparency is not a privacy mask.

The live avatar WebHelm fixture `qa-studio-live-avatars.mjs` exercises the two
built-ins and a genuine generated GLB on one synthetic video track, and
checks that invalid, external-data and unrigged imports cannot replace it.
`make-studio-live-avatars.py OUTPUT/fixture-glbs` produces the local fixtures.
Use the existing authenticated fixture as below, with the avatar test script
and `.webm` camera clip. For a production smoke use the script argument
`live` in place of the local port; that path uses an existing owner-signed-in
leased WebHelm tab, not a generated sign-in code. The actual browser camera
is replaced with the synthetic stream before clicking Start.

## Design and deployment

Under [NeoY's architecture contract](../docs/design-principles.md), webcam
permission belongs to the browser. NeoY only reuses its existing owner-session
boundary: exact static resources, verified owner-private releases, GET/HEAD
only and a page-specific CSP/Permissions-Policy. The existing Studio routes
remain untouched. No new MCP tool, state machine, provider, user login or
native camera permission is required. Loading the page is not camera consent;
the browser is asked only after the owner's Start click. Stop and page
visibility transitions release video tracks. The live-effect pipeline keeps only the current frame, pose and expressions in memory; the scanner adds explicit, bounded browser-only capture as described above.

The existing Google GNM v4 still-image fitter was measured offline on Neo
Master using a fictional PNG: setup **3.27 s**; warm fits **3.24–3.96 s/frame**
(three, median **3.82 s**, **0.26 fps**). This is not a benchmark of other GNM
architecture variants. The prototype instead uses Google MediaPipe Face
Landmarker to derive a 3D model matrix and facial blendshapes, and renders a
procedurally modeled Three.js head with pose, eyelids, open mouth and smile.
The Live Lab 02 built-ins are original 3D characters. A continuous sculpted
head, articulated eyelids, rounded hair silhouettes, and curved lips replace
the old stacked primitives. The rig follows independent lid, eye direction,
brow and cheek signals plus left/right smile, jaw, pucker and funnel. Imported
GLBs can provide optional brow, cheek, pucker or funnel shapes; the original
required blink/smile/jaw contract is unchanged.
[Memoji](https://support.apple.com/en-us/111115) is an expressiveness reference,
not an implemented Apple feature or asset source. These are two generic
characters, not custom likenesses, and they use an ordinary browser camera
and MediaPipe rather than Apple's native pipeline. No GNM or Rodin weights are loaded by the live renderer; the owner-local service loads GNM for a requested scan.

The MediaPipe JavaScript and both SIMD variants of the accompanying WebAssembly
are pinned to [@mediapipe/tasks-vision 0.10.14](https://www.npmjs.com/package/@mediapipe/tasks-vision/v/0.10.14)
(Apache 2.0; source: [MediaPipe](https://github.com/google-ai-edge/mediapipe)).
The versioned [float16 v1 model](https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task)
is Google's developer-supplied Face Landmarker bundle. Three.js
[0.160.1](https://github.com/mrdoob/three.js/tree/r160) is MIT licensed. Assets
are staged and SHA-256 checked in a private immutable release. Production
browsers fetch only same-origin model/runtime bytes, never a CDN. The
publisher keeps source credits with the installed asset release; they are
not browser-accessible resources.

Deploy with `neo app install studio-live --apply` (or the absolute app directory). The mini-app host keeps the same owner authentication and starts the isolated loopback service; no Neo.app restart is required. Roll back with `neo app rollback studio-live --apply`.

## Verification

In the separate NeoX fixture, run the `NeoPersonalBrowserTests` cases
`testStudioLiveRouteIsSeparateAndReadOnly` and
`testStudioLiveWithAuthenticatedCamera`. The latter takes
`NEO_SPRITE_LIVE_QA` (absolute path to `Tests/Fixtures/qa-studio-live-camera.mjs`),
`NEO_SPRITE_LIVE_ASSETS` (this publisher's disposable release),
`NEO_SPRITE_LIVE_CAMERA` (synthetic Y4M) and `NEO_SPRITE_LIVE_QA_OUTPUT`
(existing disposable directory). Pass as `TEST_RUNNER_` environment variables
when using Xcode, and point the runner's `NEO_HOME` and `NEO_ROOT` at an
isolated instance rather than the live Neo Master folders.

Use `Tests/Fixtures/make-studio-live-camera.py` to derive moving test frames
from Google's official [MediaPipe testing portrait](https://storage.googleapis.com/mediapipe-assets/portrait.jpg).
Convert the frames using `ffmpeg -framerate 30 -i frames/%04d.jpg -pix_fmt yuv420p moving.y4m`.
For a WebHelm leased-tab check use `qa-studio-live-webhelm.mjs` and a small
`.webm` of that synthetic fixture instead; place the test runner shim
`webhelm-local-runner` (which invokes the authorised local WebHelm CLI)
in the disposable output directory. The WebHelm script substitutes a canvas/video
fixture **before** clicking Start; it never asks for a physical camera.

Neo Master's isolated, HTTPS Chrome run measured about **29–30 tracked frames/s**,
**11 ms median**, **16.5 ms p95** to process and render-submit a frame from the
synthetic 30 fps source. These are in-tab measurements on Apple M3, not
camera-to-screen latency, mobile performance or natural-expression accuracy.
The fixture's rendered head moved and changed orientation; the real model
returned changing mouth, smile and eyelid signals, and the extreme closed/open
rig states were checked separately. Stop ended every video track, lost
tracking hid the raw preview, and no media or third-party requests occurred.
The narrow layout was exercised at 390 px; no physical phone, portrait or
owner webcam was used.

For paired expression and timing captures, use
`qa-studio-live-character.mjs native-port|live clip.webm OUTPUT [before|candidate|after]`.
It checks opaque head coverage, asymmetric changes in the rendered mesh, the
lost-tracking shutter and actual track release with the same public fixture.
The paired figures measure the same browser test, not camera-to-screen
latency or Apple hardware. The script creates redacted three-pose evidence
boards without a camera image, and it never uses the physical camera.

### Worknode inference

The default selection is Worknode (M3 Pro); Neo Master remains manually
selectable. Changing nodes clears photo/camera-transfer consent. Requests
stay on the selected node for the session, with no automatic fallback.
The Mini App uses the same owner authorization as before. A dedicated
Worknode bridge listens only on 127.0.0.1:18790, connected through the
owner's authenticated SSH reverse tunnel to Master 127.0.0.1:28790.
It requires a randomly generated 32-byte hex token stored in each node's
private runtime as work-token (mode 0600), rejects browser Origin requests,
and never writes media files. Do not expose either endpoint publicly.
Use the already paired Worknode SSH identity and strict known-host checking
to provision the token and engine/bridge/worker files; do not log the token.
The two Worknode user LaunchAgents com.neo.studio-live.facefusion.bridge
and com.neo.studio-live.facefusion.tunnel supervise the processes separately
from Neo Cluster. To disable, bootout both from the Worknode GUI user domain
and remove their plist files. The app reports an offline node and lets the
owner explicitly select Master. Only the selected node handles media.

### Optional source hairstyle (experimental)

Select **叠加源照片发型（实验）** before starting FaceFusion. The browser
uses the existing local MediaPipe Face Landmarker and Selfie Multiclass
checkpoints to extract hair from the source photo. A single 2D layer is
aligned to the exact submitted camera frame's eye anchors, including
translation, scale and roll. Large yaw differences disable the overlay.
The source portrait should show the entire hairstyle and a frontal face.
The overlay is feathered at cropped photo edges; it does not reconstruct
the back of the head or reliably erase hair outside the source silhouette.
Original hair may still show; this is not a 3D full-head replacement.

Hair extraction is performed in the browser; there are no new remote
services, downloaded checkpoints, or media uploads beyond the already
authorized FaceFusion requests. Landmark processing overlaps the request,
and the fixed 30 ms wait between frames was removed. The one-in-flight
frame limit and original FaceFusion safety checks remain unchanged.

### Native CoreML portrait animation (experimental)

Select the CoreML portrait engine and a node with `portraitAvailable: true`.
The 512×512 output animates the source portrait (including hair and its
cropped background) with the camera's expressions and head orientation.
It is **not** a full-head composite onto the camera body/background.
FaceFusion remains the default. When switching to CoreML, the UI selects a
ready node if needed, visibly identifies it, and resets authorization before
any source image or camera frame is sent. No active session changes nodes.
The separate optional FaceFusion 2D hair overlay does not run in this mode.

Runtime: `~/.neo/data/app/studio-live-liveportrait-coreml/v1`. FP16 compiled
models from `rooster-cam/liveportrait-coreml` revision
`313d70b7273f5227cf08b00909e9577d786c66c5` (MIT, LivePortrait by Kuaishou).
Python 3.12 environment: coremltools 9.0, numpy 1.26.4, torch 2.7.1,
opencv-python-headless 4.11.0.86. CPU_AND_NE CoreML with CPU grid sampling;
the local FaceFusion runtime supplies existing content analysis and single-face
detection. Verify downloaded LFS SHA256 and Git blob SHA1 against the pinned
manifest before use; write the revision to `ready` only after real source and
multi-frame inference passes. No image is sent to the model host. The same
owner consent, one-session and one-in-flight-frame limits apply.
