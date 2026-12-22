---
name: demo-capture
description: Capture a product demo as a verified Markcut video on the Mac desktop, in a browser, or in an iPhone app. Use when asked to record, capture or re-record demo footage, a walkthrough or a Capture for Markcut.
---

# Demo capture

Produce real footage of the real product, then a Markcut `video.md` that passes
verification. Drive the product only with the tools below; do not write private
click or typing helpers.

## Choose the surface

| What is on screen | Record with | Act with |
| --- | --- | --- |
| A page the agent owns | `webhelm demo SESSION_ID` | Session helpers |
| Mac apps, Chrome tabs, the owner's own tab | Neo `demo` tool | `demo` `click` and `type` |
| An iPhone app | iPhoneHelm capture | iPhoneHelm `agent.pilot` |

Load the matching `webhelm`, `iphone-helm` and `markcut` Skills for exact
arguments. Their `help` output wins over this file.

## Plan before recording

1. Write the one claim the footage must prove and the steps that prove it.
2. Use safe, public or synthetic data. Keep passwords, tokens, messages and
   account details off screen. Publishing needs separate owner approval.
3. Rehearse once without recording. Start from a clean, known state.

## Browser page: webhelm demo

```bash
webhelm session start --url URL          # returns session_id
webhelm demo ID start_recording --output-dir NEW_EMPTY_DIR --fps 15
webhelm demo ID step --title "..."
webhelm session exec ID --code-file FILE # normal helpers
webhelm demo ID stop_recording --output-dir SAME_DIR --markcut "$(command -v markcut)"
webhelm session stop ID
```

Use any normal Session helper while recording. `click`, `native_click`,
`fill_input`, `type_text` and `press_key` also add timed events to the timeline.
Typed text is not stored. `webhelm demo user_tab ...` only selects or
prepares the owner's tab; act on that tab with the Neo `demo` tool.

## Desktop: Neo demo

Call the Neo `demo` tool with `command` and `args`. A local script can POST a
MCP `tools/call` for `demo` to `http://127.0.0.1:6767/mcp`.

1. `check_unlock`; stop if `ready` is false. Trust it over the macOS
   frontmost process, which can still read `loginwindow` after unlock.
2. Put the content on screen. For a Chrome tab:
   `webhelm demo user_tab prepare --url URL` opens a Demo-owned tab and returns
   its `tab_id`; `webhelm demo user_tab verify --url URL` checks it is in front.
   Captures use the default Profile; add `--profile NAME` only when the owner
   named one. If prepare cannot focus Chrome, retry once, then report it.
3. `start_recording` with `{"mode":"separate"}` to keep overlays editable.
   `click` and `type` work only while recording; for setup before it, use
   `computer.click` with a `state_id`/`element_index` target.
4. `step`, then actions. Pass the app pid as `app`:
   - Tab group: `click {"app":PID,"target":{"label":"group NAME","role":"AXTabGroup"}}`.
   - Tab with a stable title: `click {"app":PID,"target":{"label":"TITLE","role":"AXRadioButton"}}`.
     The match must be unique; the error says when nothing or several match.
   - Tab whose title changes (progress counters): read
     `computer.get_app_state`, find the tab by a stable title prefix, and
     click `{"state_id":...,"element_index":...}` right away.
   - Group state: in that snapshot the `AXTabGroup` title ends in
     `- Collapsed` when closed, and grouped tab titles contain
     `Part of group NAME`. Confirm expand and collapse after each click.
   - Page field or button: `click {"app":PID,"target":{"page":true,"label":NAME,"role":"AXTextArea"}}`.
     NAME is the accessible name or placeholder, e.g. Google `Search`,
     ChatGPT `Ask ChatGPT`. The lookup takes up to 5 s.
   - Page state (split-view panes, a composer and its draft text, in-page
     buttons): `computer.get_app_state {"app":PID,"page":true}` reads web
     content too. Check a draft is empty before typing, and click its
     elements by `state_id`/`element_index` soon after the snapshot.
   - `type {"app":PID,"text":...,"interval_ms":120}` types into the focused
     field at a readable pace; `"\n"` presses Return. Each keystroke becomes
     one timeline event; the text is not stored.
5. `say`, `caption`, `highlight`, `cursor`, `wait` as the story needs.
6. `stop_recording`. It returns the timeline and the `.mov` reference; the file
   and its `.events.json` are in `~/Library/Application Support/NeoY/exports`.
   Build click and key sounds, highlights and cursors from its `operation`
   events. Note each call's start and end time and match events by operation
   inside that window; expect one event per click and per character, and
   reject the take when counts differ.
7. Close each prepared tab with `webhelm demo user_tab release --tab-id ID`.
   It refuses tabs it did not open. Delete rejected takes and their exports.

Worked examples in the Market repo, `templates/capture/webhelm/.shortcuts/`:
`non-intrusive-capture-01.v2.mjs` (tab group, page field),
`real-site-dual-compose-preview-capture-01.v2.mjs` (ChatGPT, changing tab
titles) and `xhs-trio/xhs-trio-capture.v2.mjs` (Design Mode split view, page
state, setup before recording).

Author `video.md` from that footage and timeline with the `markcut` Skill.

## iPhone app: iPhoneHelm

Start managed video capture before the Demo events, as described in the
`iphone-helm` Skill's `references/demo-markcut.md`. Native `start_recording`
alone records event metadata, not video. Act with `agent.pilot`, annotate with
`agent.demo`, and always close the Session.

## Accept or recapture

- `markcut verify video.md` passes and the render plays.
- Every planned step is inside the recording; inspect representative frames.
- The footage shows the real result, not only a tool receipt.
- Nothing private is visible or audible.

Recapture when a gate fails. Report paths, what was verified and what was not.
Stop only the Sessions and recordings this task started.
