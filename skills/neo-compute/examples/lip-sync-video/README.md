# Video-to-video lip-sync (preserve the shot)

## Contract

A real video input is a reference shot, not a headshot and not a source for
inventing or inpainting a replacement room. The same command accepts a
local video of any positive finite duration as VISUAL and a local audio/video
(up to 120 seconds) as VOICE. Only the source frames needed for the narration
are prepared and uploaded; each normalized upload remains bounded to 64 MiB.
Unless an explicit runtime deadline is supplied, the HF deadline is capped by
the approved budget and current hardware rate (with the standard reserve):

    neo compute lip-sync room.mp4 narration.mp4

With no explicit background, the speaking result retains the original whole
frame, camera, room, clothing and recorded body motion. Only the face's
speech-driven pixels change. Trim the source timeline to the new voice when
longer; when shorter, reuse the existing forward/reverse motion continuously
to the narration duration. This is motion reuse, not new body animation.

An explicit --background IMAGE_OR_VIDEO is a separate local post-process:
segment the person from the already lip-synced video and composite over
the requested image/shot at the same resolution and duration. Do not extract
a still portrait, recover the unseen room or place an inset over it.
The replacement background remains local.

The existing still-image OpenSpline workload remains independent. Route video
inputs only to the registered lip-sync-video service, never silently fall back
to OpenSpline. If the service is unavailable, fail clearly before rental.

## Candidate engine and acceptance

MuseTalk 1.5 source revision 69963839c0cdb66f63a6530c98a329dc3015138b
(scripts/inference.py) cycles decoded input frames and blends generated
speech-driven facial patches into the original frame. Code and model
notices: https://github.com/TMElyralab/MuseTalk/blob/main/NOTICE
The upstream commercial FAQ asks users to confirm HDTF-related permissions;
do not claim unconditional commercial clearance or bundle restricted models.

No new GPU use, personal media upload, or production cutover before validation.
Use an authorized non-personal full-room fixture with distinct static room
details, an actual moving subject and speech; compare the output to the
original timeline, including outside-mouth pixel similarity, frame size,
duration and audio alignment. Reject missing/ambiguous face frames rather than
misalign face crops. Verify output contains video and audio, new mouth
movement, and there is no duplicate person or empty room. Then render the
returned single Markcut video scene. Confirm provider shutdown. Test optional
replacement background separately; do not claim lip-sync quality from a
static transport stub or a dry-run.
