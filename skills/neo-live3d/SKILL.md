---
name: neo-live3d
description: Turn a static 3D model (Rodin or any GLB, USDZ, FBX, OBJ) into a living character with skeleton, real facial morphs, thirteen clips and lip-sync shapes. Use to rig, animate or export characters for Studio Live, Sprite Studio or ToyAlive.
---

# Neo Live3D

One local engine gives every Neo product the same moving character. It starts
from a finished static model; generating that model stays with its product
(Sprite Studio's Rodin worker, ToyAlive's Builder). Nothing is uploaded.

## Run

```bash
LIVE3D="$SKILL_DIR/live3d.py"          # this Skill's folder
python3 "$LIVE3D" doctor               # {"ready": true} or run setup once
python3 "$LIVE3D" build model.glb --out /private/character
python3 "$LIVE3D" check /private/character
```

The model must stand or sit upright. Use `--yaw` when it does not face front.
Characters are often private likenesses: write them to a private folder, never
under `~/Workspace/.tmp`, which is a public mount.

## Make a toy look like its photos

```bash
python3 "$LIVE3D" build toy.usdz --out /private/toy --photos front.jpg back.jpg
```

This works for any toy, with one to four photos, front first. A small vision
model on this Mac (Qwen3.5-4B through `llama-server`, about a minute) names the
material and points at the eyes, nose, mouth or beak and attached parts. It only
suggests: each answer must match the picture and the 3D shape, or it is dropped.
Then the engine

- grows a coat only on plush, short beside eyes, bows and flowers;
- gives rubber and plastic their shine and leaves their paint alone;
- brightens white plush, and evens out sides nobody photographed;
- blinks bead eyes by squashing them, and never adds teeth;
- stores `view_from` and `view_to`, so ToyAlive opens at eye level.

`seen.png` shows what was recognised: blue is not fur, yellow is glossy, red dots
are the mouth. Look at it before accepting. Without the model files, or when the
pictures make no sense, the toy is built as generated and a note says so. The
model files are never downloaded silently.

The coat goes only into `avatar.usdz`. Every hair has one outward face and wears
the colour and normal of its root: a second face or brighter hair sparkles on a
phone. `--look look.json` replaces the automatic answer with a hand-written one
(format at the top of `engine/look.py`). Photos and `seen.png` stay private.

## Give each product its file

| Product | File | How it is used |
| --- | --- | --- |
| Studio Live | `head.glb` | Import on the Live page; camera tracking drives it |
| Sprite Studio, web, three.js | `avatar.glb` | Named clips plus morph targets |
| ToyAlive, RealityKit | `avatar.usdz` | One timeline; cut clips with `clips.*.usd` |

`manifest.json` (`neo-live3d/1`) lists hashes, bones, ARKit shape names, clips,
viseme recipes, measured quality and notes. Read it instead of guessing. Lip
sync is the player's job: add a viseme's weights on top of any clip.

## When the face is not found

The detector reads people and cartoon people. Animals and toys usually report
that no reliable face was found and get body motion only. To add the face:

1. Look at `face.png` in the output folder (1024 x 1024).
2. Write marks in its pixels. `L` is the character's own left, on the viewer's
   right. Each eye is centre x, centre y, radius x, radius y around the visible
   eye, not a surrounding fur patch. The mouth is 3 to 9 points along the line
   between the lips.

   ```json
   {"eyes": {"L": [620, 420, 20, 18], "R": [410, 419, 20, 18]},
    "mouth": [[439, 506], [467, 515], [506, 494], [544, 512], [576, 512]]}
   ```
3. Build again with `--marks marks.json --replace`.

Never invent a face on a toy that has none.

## Accept the result

The command fails when files, clips, shapes or motion limits are wrong. Passing
is not taste: watch `preview.mp4` and check the blink, open mouth, raised arms
and planted feet. Pass on every `notes` entry in plain words. Arms fused to the
body are moved less on purpose; the cure is a new model from a picture with the
arms held away from the body.

`--keep-work DIR` keeps the engine log and Blender scene for diagnosis.
