//! High-level speaking-portrait capability, built on the existing Compute batch.
use super::{absolute, capture, execute_batch, options, plan_run};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

fn checked_file(raw: &str, upload: bool) -> Result<PathBuf, String> {
    let path = absolute(raw)?;
    let meta = fs::symlink_metadata(&path).map_err(|_| "Lip-sync asset not found")?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || meta.len() == 0
        || (upload && meta.len() > 64 * 1024 * 1024)
    {
        return Err(
            "Lip-sync needs nonempty regular local files; uploaded inputs must be ≤64 MiB".into(),
        );
    }
    path.canonicalize()
        .map_err(|_| "Cannot resolve lip-sync asset".into())
}

fn text_path(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| "Lip-sync path must be UTF-8".into())
}

fn probe(path: &Path) -> Result<Value, String> {
    let raw = capture(
        "ffprobe",
        &[
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
            text_path(path)?,
        ],
        None,
        Duration::from_secs(30),
    )?;
    serde_json::from_str(&raw).map_err(|_| "Invalid local media probe".into())
}

fn stream(info: &Value, kind: &str) -> bool {
    info["streams"]
        .as_array()
        .is_some_and(|s| s.iter().any(|v| v["codec_type"] == kind))
}

fn seconds(info: &Value) -> Option<f64> {
    info["format"]["duration"]
        .as_str()?
        .parse::<f64>()
        .ok()
        .filter(|d| d.is_finite() && *d > 0.)
}

// Keep the entire locally normalized narration. MuseTalk rounds the number
// of generated frames down, and its AAC mux may truncate the final packet.
// Round up to the next frame using the last generated frame, so a renderer
// never fills the short narration tail with black. No new motion is invented.
fn restore_video_voice(video: &Path, wav: &Path, output: &Path) -> Result<(), String> {
    let info = probe(video)?;
    let duration = seconds(&probe(wav)?).ok_or("Missing normalized voice duration")?;
    let vd = info["streams"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["codec_type"] == "video"))
        .and_then(|v| v["duration"].as_str())
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or("Missing generated video duration")?;
    if (vd - duration).abs() > 0.15 {
        return Err("Generated video duration does not match narration".into());
    }
    // Video input and the GPU adapter are normalized to 25fps. Pad/trim
    // only the tiny frame-rounding gap, and keep the full original narration.
    let target_frames = (duration * 25.0 - 1e-6).ceil() as u32;
    let target_duration = format!("{:.8}", target_frames as f64 / 25.0);
    let pad_frames = ((target_frames as f64 / 25.0 - vd) * 25.0 - 1e-6)
        .ceil()
        .max(0.0) as u32;
    let filter = format!("tpad=stop_mode=clone:stop={pad_frames}");
    let mut args = vec![
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-i",
        text_path(video)?,
        "-i",
        text_path(wav)?,
        "-map",
        "0:v:0",
        "-map",
        "1:a:0",
    ];
    if (vd - target_frames as f64 / 25.0).abs() < 0.001 {
        args.extend(["-c:v", "copy"]);
    } else {
        args.extend([
            "-vf", &filter, "-c:v", "libx264", "-crf", "17", "-pix_fmt", "yuv420p",
        ]);
    }
    args.extend([
        "-t",
        &target_duration,
        "-c:a",
        "aac",
        "-movflags",
        "+faststart",
        text_path(output)?,
    ]);
    capture("ffmpeg", &args, None, Duration::from_secs(90))?;
    let final_info = probe(output)?;
    let ad = final_info["streams"]
        .as_array()
        .and_then(|a| a.iter().find(|v| v["codec_type"] == "audio"))
        .and_then(|a| a["duration"].as_str())
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .ok_or("Missing final voice duration")?;
    if (ad - duration).abs() > 0.05 {
        return Err("Final audio duration does not match full narration".into());
    }
    Ok(())
}

fn still(path: &Path) -> bool {
    path.extension().and_then(|v| v.to_str()).is_some_and(|v| {
        matches!(
            v.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "webp"
        )
    })
}

fn relative(root: &Path, p: &Path) -> Result<String, String> {
    let rel = p.strip_prefix(root).map_err(|_| "Run from the Markcut video.md directory; put output and optional background under its assets/ directory")?;
    Ok(serde_json::to_string(text_path(rel)?).map_err(|_| "Cannot quote Markcut path")?)
}

// Background is a Markcut-only layer. It is never an inference input.
fn scene(root: &Path, output: &Path, background: Option<&Path>) -> Result<String, String> {
    let clip = relative(root, output)?;
    Ok(match background {
        None => format!("## SpeakingPortrait\n- video src:{clip} trackId:picture.speaker\n"),
        Some(path) => {
            let bg = relative(root, path)?;
            let kind = if still(path) { "image" } else { "video" };
            let mute = if kind == "video" { " volume:0" } else { "" };
            format!("## SpeakingPortrait\nlayout:parallel\n- {kind} src:{bg} isBackground:true fit:cover trackId:picture.background{mute}\n- video src:{clip} trackId:picture.speaker fit:contain style:\"position:absolute;inset:auto 2.5% 2.5% auto;width:60%;height:60%;\"\n")
        }
    })
}

pub(super) fn run(args: &[String]) -> Result<Value, String> {
    let opt = options(
        args,
        &[
            "--background",
            "--provider",
            "--flavor",
            "--budget",
            "--max-seconds",
            "--gpu",
            "--disk",
            "--max-hourly",
            "--countries",
            "--ssh-key",
        ],
        &[],
        &["--dry-run", "--allow-spend", "--allow-upload"],
    )?;
    if !(2..=3).contains(&opt.pos.len()) {
        return Err("Usage: neo compute lip-sync VISUAL VOICE [OUTPUT.mp4] [--background IMAGE_OR_VIDEO] [--dry-run | --allow-spend --allow-upload]".into());
    }
    let dry = opt.flag("--dry-run") || (!opt.flag("--allow-spend") && !opt.flag("--allow-upload"));
    if !dry && !(opt.flag("--allow-spend") && opt.flag("--allow-upload")) {
        return Err(
            "Lip-sync requires explicit --allow-spend and --allow-upload; use --dry-run first"
                .into(),
        );
    }
    let portrait = checked_file(&opt.pos[0], false)?;
    let audio = checked_file(&opt.pos[1], false)?;
    let visual_probe = probe(&portrait)?;
    if !stream(&visual_probe, "video") {
        return Err("Visual must be a local still image or short video".into());
    }
    let visual_video = !still(&portrait);
    if visual_video && seconds(&visual_probe).is_none_or(|d| d > 30.) {
        return Err("Visual video must be 0–30 seconds".into());
    }
    let audio_probe = probe(&audio)?;
    if !stream(&audio_probe, "audio") {
        return Err("Voice must contain an audio stream".into());
    }
    // Bound the local decode as well as the normalized upload.
    if seconds(&audio_probe).is_none_or(|v| v > 120.) {
        return Err("Voice must be 0–120 seconds".into());
    }
    let dest = if let Some(out) = opt.pos.get(2) {
        absolute(out)?
    } else {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "Invalid system time")?
            .as_millis();
        let name = format!("talking-{stamp}.mp4");
        let dir = if Path::new("assets").is_dir() {
            "assets"
        } else {
            "."
        };
        absolute(&format!("{dir}/{name}"))?
    };
    if dest.extension().and_then(|v| v.to_str()) != Some("mp4") {
        return Err("Lip-sync output must end in .mp4".into());
    }
    let parent = dest
        .parent()
        .ok_or("Missing output parent")?
        .canonicalize()
        .map_err(|_| "Output directory missing")?;
    let dest = parent.join(dest.file_name().ok_or("Missing output filename")?);
    if fs::symlink_metadata(&dest).is_ok() {
        return Err("Refusing to overwrite output".into());
    }
    let explicit_background = opt
        .values
        .get("--background")
        .map(|v| checked_file(v, false))
        .transpose()?;
    let background = explicit_background;
    if let Some(bg) = &background {
        if !stream(&probe(bg)?, "video") {
            return Err("Background must be a local still image or shot video".into());
        }
    }
    let root = std::env::current_dir()
        .map_err(|_| "Cannot resolve Markcut directory")?
        .canonicalize()
        .map_err(|_| "Cannot resolve Markcut directory")?;
    let markdown = match scene(
        &root,
        &dest,
        if visual_video {
            None
        } else {
            background.as_deref()
        },
    ) {
        Ok(s) => Some(s),
        Err(e) if background.is_some() => return Err(e),
        Err(_) => None,
    };

    // Never put normalized private inputs under project assets or a public
    // file-server mount. Temporary files remain in the host's private temp dir.
    let temp = tempfile::Builder::new()
        .prefix(".neo-lipsync-")
        .tempdir()
        .map_err(|_| "Cannot create private lip-sync workspace")?;
    let visual_name = if visual_video {
        "visual.mp4"
    } else {
        "portrait.png"
    };
    let prepared = temp.path().join(visual_name);
    let wav = temp.path().join("speech.wav");
    let clip = temp.path().join("result.mp4");
    let ff = |args: &[&str]| capture("ffmpeg", args, None, Duration::from_secs(90)).map(|_| ());
    // The second input may be a video; only its first audio stream is normalized.
    ff(&[
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-i",
        text_path(&audio)?,
        "-map",
        "0:a:0",
        "-ac",
        "1",
        "-ar",
        "24000",
        "-c:a",
        "pcm_s16le",
        text_path(&wav)?,
    ])?;
    let normalized_duration = seconds(&probe(&wav)?)
        .filter(|v| *v <= 120.)
        .ok_or("Normalized speech exceeds 120 seconds")?;
    if let Some(bg) = &background {
        if !visual_video
            && !still(bg)
            && seconds(&probe(bg)?).is_none_or(|d| d + 0.04 < normalized_duration)
        {
            return Err("Background shot is shorter than speech; use a longer shot or prepare an intentional loop locally".into());
        }
    }
    let mut preparation =
        json!({"speech":"PCM WAV mono 24kHz", "durationSeconds":normalized_duration});
    if visual_video {
        ff(&[
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
            text_path(&portrait)?,
            "-map",
            "0:v:0",
            "-an",
            "-vf",
            "fps=25,scale=trunc(iw/2)*2:trunc(ih/2)*2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "18",
            text_path(&prepared)?,
        ])?;
        preparation["visualVideo"] = json!({"preserveShot":true,"sourceMotion":"forward/reverse reuse","backgroundReplacement":background.is_some()});
        if background.is_some() {
            capture(
                "python3",
                &["-c", "import cv2,numpy"],
                None,
                Duration::from_secs(15),
            )?;
            capture("swift", &["--version"], None, Duration::from_secs(15))?;
        }
    } else {
        ff(&[
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
            text_path(&portrait)?,
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-vf",
            "scale='min(2048,iw)':'min(2048,ih)':force_original_aspect_ratio=decrease",
            "-c:v",
            "png",
            "-pix_fmt",
            "rgb24",
            "-f",
            "image2",
            text_path(&prepared)?,
        ])?;
        preparation["portrait"] = json!("PNG RGB, max 2048px");
    }
    for p in [&prepared, &wav] {
        let n = fs::metadata(p)
            .map_err(|_| "Normalized input missing")?
            .len();
        if n == 0 || n > 64 * 1024 * 1024 {
            return Err("Normalized inputs must be nonempty and ≤64 MiB".into());
        }
    }
    let mut argv = vec![
        if visual_video {
            "lip-sync-video".into()
        } else {
            "lip-sync".into()
        },
        "--input".into(),
        format!("{visual_name}={}", text_path(&prepared)?),
        "--input".into(),
        format!("speech.wav={}", text_path(&wav)?),
        "--output".into(),
        format!("result.mp4={}", text_path(&clip)?),
    ];
    for (key, value) in [("--budget", "1"), ("--max-seconds", "1800")] {
        argv.extend([key.into(), opt.get(key, value).into()]);
    }
    for key in [
        "--provider",
        "--flavor",
        "--gpu",
        "--disk",
        "--max-hourly",
        "--countries",
        "--ssh-key",
    ] {
        if let Some(value) = opt.values.get(key) {
            argv.extend([key.into(), value.clone()]);
        }
    }
    if dry {
        argv.push("--dry-run".into());
    } else {
        argv.extend(["--allow-spend".into(), "--allow-upload".into()]);
    }
    let mut plan = plan_run(&argv)?;
    if dry {
        plan["mode"] = json!("dry_run");
        plan["inputs"][0]["file"] = json!(portrait);
        plan["inputs"][1]["file"] = json!(audio);
        plan["outputs"][0]["file"] = json!(dest);
        plan["localPreparation"] = preparation;
        plan["backgroundDerived"] = json!(false);
        plan["preserveShot"] = json!(visual_video);
        plan["markcutScene"] = json!(markdown);
        plan["backgroundLocalOnly"] = json!(background);
        return Ok(plan);
    }
    let mut receipt = execute_batch(&plan)?;
    let result = probe(&clip)?;
    let mut final_clip = clip.clone();
    if visual_video {
        let dims = |value: &Value| -> Option<(u64, u64)> {
            let v = value["streams"]
                .as_array()?
                .iter()
                .find(|v| v["codec_type"] == "video")?;
            Some((v["width"].as_u64()?, v["height"].as_u64()?))
        };
        let expected = dims(&probe(&prepared)?).ok_or("Cannot determine source frame size")?;
        if dims(&result) != Some(expected) {
            return Err("Video lip-sync output did not preserve source frame dimensions".into());
        }
        if let Some(bg) = &background {
            let helper = temp.path().join("replace_background.py");
            let mask = temp.path().join("person_mask.swift");
            let composed = temp.path().join("composed.mp4");
            fs::write(
                &helper,
                include_str!("../examples/lip-sync-video/replace_background.py"),
            )
            .map_err(|_| "Cannot stage background compositor")?;
            fs::write(
                &mask,
                include_str!("../examples/lip-sync/person_mask.swift"),
            )
            .map_err(|_| "Cannot stage person segmentation")?;
            capture(
                "python3",
                &[
                    text_path(&helper)?,
                    text_path(&clip)?,
                    text_path(bg)?,
                    text_path(&composed)?,
                    text_path(&mask)?,
                ],
                None,
                Duration::from_secs(900),
            )?;
            if dims(&probe(&composed)?) != Some(expected) {
                return Err("Replacement background changed the output frame size".into());
            }
            final_clip = composed;
        }
    }
    if visual_video {
        let restored = temp.path().join("complete-voice.mp4");
        restore_video_voice(&final_clip, &wav, &restored)?;
        final_clip = restored;
    }
    let result = probe(&final_clip)?;
    let actual = seconds(&result).ok_or("Lip-sync output has no duration")?;
    let streams = result["streams"]
        .as_array()
        .ok_or("Lip-sync output lacks streams")?;
    let codec = |kind: &str, name: &str| {
        streams
            .iter()
            .any(|s| s["codec_type"] == kind && s["codec_name"] == name)
    };
    if !codec("video", "h264")
        || !codec("audio", "aac")
        || (actual - normalized_duration).abs() > 0.25
    {
        return Err(
            "Lip-sync result lacks expected H.264/AAC streams or matching speech duration".into(),
        );
    }
    // Only the verified output crosses to the requested destination filesystem.
    let mut publish =
        tempfile::NamedTempFile::new_in(&parent).map_err(|_| "Cannot stage output")?;
    let mut input = fs::File::open(&final_clip).map_err(|_| "Cannot read verified output")?;
    std::io::copy(&mut input, publish.as_file_mut()).map_err(|_| "Cannot stage output")?;
    publish
        .as_file()
        .sync_all()
        .map_err(|_| "Cannot sync output")?;
    publish
        .persist_noclobber(&dest)
        .map_err(|_| "Output already exists or cannot be published")?;
    receipt["outputs"][0]["path"] = json!(dest);
    receipt["durationSeconds"] = json!(actual);
    receipt["markcutScene"] = json!(markdown);
    receipt["backgroundLocalOnly"] = json!(background);
    receipt["backgroundDerived"] = json!(false);
    receipt["preserveShot"] = json!(visual_video);
    receipt["localPreparation"] = preparation;
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Actual returned GPU media can be supplied locally without uploading
    // inputs or renting another GPU. No fixture media is checked into Git.
    #[test]
    #[ignore = "requires local GPU result and original normalized narration"]
    fn restore_full_narration_from_real_clip() {
        let video = PathBuf::from(std::env::var_os("NEO_LIP_TEST_VIDEO").unwrap());
        let wav = PathBuf::from(std::env::var_os("NEO_LIP_TEST_VOICE").unwrap());
        let output = PathBuf::from(std::env::var_os("NEO_LIP_TEST_OUTPUT").unwrap());
        restore_video_voice(&video, &wav, &output).unwrap();
    }
}
