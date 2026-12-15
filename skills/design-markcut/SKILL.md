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
3. Locate an existing valid readonly Markcut Design Preview for this video.md,
   or publish via the **Neo Master shell/CLI** `neo mcp call markcut.preview`
   with the verified absolute source path and `readonly:true` in an args file.
   Do not use the model's direct `markcut.preview` iframe as a substitute for
   the WebHelm Session. Reconcile existing operations before retrying, wait for
   the **ready** receipt, verify the returned `previewUrl` and compiled source
   identity, and confirm that the page loads. A `compiling` receipt is NOT a ready Preview.
   The single hosted Markcut Preview page supports a stable source identity
   for mounted and already published unmounted Markdown. **Never** expose a
   private source directory through a new file mount just to enable Split View.
   If no hosted preview is available, use the native Preview on the selected
   Node only when a real local file exists there; never invent a URL.
4. Start or reuse **one owned WebHelm Session** on that same Node/Profile
   with the verified `previewUrl` (not an MCP iframe or legacy design.html
   URL). Discover current Sessions before creating another. When the working Node is `work` or another remote Neo peer, use
   `neo cluster invoke <node> exec -- run -- <webhelm CLI>` on that node,
   rather than running WebHelm on Neo Master. Make the **Preview** the leased
   managed Tab. Keep the user's existing ordinary Chat Tab untouched.
   Verify the same Chrome profile has a focused, eligible *ordinary user*
   Tab before Split View. No ChatGPT tab may be guessed or moved by the agent.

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
