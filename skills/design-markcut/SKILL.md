---
name: design-markcut
description: Open or resume interactive Markcut video design in WebHelm Design Mode. Trigger on "design-markcut", "Design Markcut", or explicit requests to enter Markcut video Design Mode for a named video.md, capture, or latest WebHelm Demo.
---

# Design Markcut — interactive preview mission

**Intent:** design-markcut <video.md | capture directory | latest WebHelm demo>.
Equivalent explicit natural language: "Design Markcut ...", "/design-markcut ...",
"#design-markcut ...", "进入 Markcut 设计模式...". A user's explicit
"neo bootstrap again, then /design-markcut" is also a request to execute
this Skill after bootstrap; do not treat it as an inline-preview-only request.
This is a **live browser collaboration**, not a software hotfix, Relay Job,
new ChatGPT thread, Review approval, generic design inspiration search, or
a request for a new long prompt. An inquiry about how it works is not a trigger.

## Start: verify target and runtime

1. Resolve the named project from the user's request and verified existing
   context. For "latest WebHelm Demo", inspect the capture artifacts using
   timestamps, mission identity and actual files. Pick the most recent
   *verified, complete* Capture; don't guess or overwrite any source media.
   Use a preexisting video.md if it is the actual project target. Otherwise
   arrange authorized draft creation through the Markcut Editor workflow;
   the Orchestrator itself does not become an implementation worker. Do not
   open a Preview until a real draft exists. Keep the original capture.
2. Select the **Neo Node and existing WebHelm Profile** from verified owner
   Footprint (neo status, WebHelm status); never silently choose a different
   machine/profile, create or rename a Chrome Profile, or move the user's Tab.
   Check the installed webhelm and markcut Skills. Read WebHelm's
   references/design-mode.md and Markcut's
   references/preview-webmcp.md when available.
3. Locate or invoke the existing Markcut Player using the standard
   markcut preview video.md or markcut.preview MCP workflow. File Server
   mounts and /files/<mount>/<relative> paths are unchanged. Do not
   manufacture or require a design.html or preview.html URL namespace.
   The existing publisher supplies browserUrl: use the original
   /files/<mount>/video.md when mounted (HTML browser navigation is negotiated
   by File Server), or the single /files/markcut/player/browser.html?source=
   bootstrap for an unmounted source. It is one shared Markcut Player with
   no per-video HTML files. Wait for compilation to reach ready before
   navigating; the File Server never triggers compilation on read.
   A Markdown file URL is a file, not proof of a running Player. The MCP
   App iframe is also not proof of a WebHelm-managed browser tab.
4. Verify the actual Player URL/tab (browserUrl if published) on the selected WebHelm Node and
   user-aware Chrome Profile. A Native Preview requires the source to
   exist on that node; Neo Master's private path is not automatically
   available on Worknode. If no browser-reachable Player exists through
   existing mechanisms, report the exact limitation; do not add an HTTP
   entrypoint as a workaround. Never navigate an ordinary Chat Tab.
5. Start or reuse one owned WebHelm Session for the existing Player URL.
   For remote Neo peers, run WebHelm CLI on the selected peer with
   neo cluster invoke <node> exec -- run -- <command>. Reuse an existing
   user-owned Profile, never create/rename Profiles or steal focus.

## Open the actual Design Mode

With the selected WebHelm Session, call via
webhelm --profile PROFILE session exec SESSION_ID:

    await helpers.design_mode.enter();
    const state=await helpers.design_mode.status();
    console.log(state);

The helper chooses the currently focused **ordinary user Tab at invocation**,
not a caller-supplied Tab ID. It requires an eligible focused user Tab;
**never** guess, steal focus or override its safety checks. If it fails
for focus, request only the concrete user action to focus the Chat Tab and
retry once after that action. If the Chrome version cannot split, report
this capability limitation and keep the Preview accessible in the managed
Tab; the old-Chrome player context bridge still works.

Persist the Session ID in the orchestrator's task context (not a shared
hardcoded config). On repeated design-markcut for the same valid Session,
reuse it and call status instead of duplicating tabs or sessions.
A Markcut MCP iframe opened inside ChatGPT is **not** WebHelm Design Mode.
Continue after preview publication to run the WebHelm helper; if it cannot
enter, state the exact verified blocker rather than saying “opened”.
Only claim "Design Mode open" after positive status. Do **not** stop a
successfully opened Session at the end of the orchestrator turn: Session
Stop would unsplit the user Tabs. On a failed setup, stop only the Session
created for this attempt. "exit design-markcut" invokes design_mode.exit
and stops the task-owned Session; never stop other Sessions.

## Design loop: context → edit → preview → verify

Prefer the Preview's native WebMCP
markcut_get_context, markcut_get_tracks, markcut_seek,
markcut_play, markcut_pause, markcut_select_variant. When native
discovery is empty on an older Chrome, use the **same page's** limited
window.markcutPreview API through WebHelm Session js(), never a fake
document.modelContext. Verify revision, current frame, Scene and active
track/clip IDs; missing trackId remains unassigned rather than guessed.

An authorized Editor Agent, **not** the Preview API, edits only the project's
canonical video.md. Run Markcut inspect --tracks, --picture, --audio
and Verify as applicable, publish a new readonly Revision, then reread
context and seek to the changed time for comparison. Do not auto-approve
Reviews or treat measurements as creative judgments. Preserve baseline
artifacts. Never assume edits are committed merely because playback moved.

## Result and safe stopping points

Return the verified node, profile, source video.md, Preview URL,
Design Mode status, Session ID when appropriate, and what the user may do
next ("pause and say what to change"). If no eligible user Tab, no supported
Split View, a missing source, or failed Preview prevents completion, report
the specific blocker and the functioning fallback, without claiming success.
