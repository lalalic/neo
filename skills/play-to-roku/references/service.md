# Roku Service (Rust)

The canonical service is one native Rust executable, supervised by Neo
service management under the name roku-service/server (PM2-backed Neo CLI).
Installed executables are versioned under `~/.local/lib/neo-roku-service/<version>/neo-roku-service`. Inspect the actual managed path before replacing a running version.

Do not run the persistent process from a development checkout.

## Responsibilities

- Preserve Roku Neo HTTP API at 10.0.0.111:8788: health, service/status,
  home, search, episodes, play, live, photos/albums, photos, photos/image,
  photos/select, register, catalog, demo, demo.mp4, simulator.
- IYF website access exclusively through WebHelm iyf Platform Actions with
  --auto-session. Browser sessions are recycled, never held by Roku.
- iPhone photos through Neo Phone MCP media.albums, media.search,
  media.thumbnail and phone.transaction.start/end. Keep cached JPEG photos
  available when phone is offline. No cloud photo uploads.
- Roku native app stays under <skill-root>/channel.
- Spotify playlist entry and backend are intentionally removed.

## Management

neo service status roku-service/server
neo service restart roku-service/server --apply
neo service stop roku-service/server --apply
neo service start roku-service/server --apply
npx pm2 logs roku-service/server --lines 100 --nostream

Neo CLI service commands currently use PM2. Do not claim native launchd
reboot persistence without verifying PM2 startup integration.

Health: http://10.0.0.111:8788/service/status must report engine=rust.
The photo endpoints allow only the Neo Master and Roku LAN addresses.

## Build and rollback

Source directory: <skill-root>/rust/
`scripts/stage-release.sh OUTPUT_DIR` builds the isolated Rust executable and channel ZIP. `cargo test --locked` runs Rust tests.

Deploy only after the staging checks pass and the TV is confirmed idle. Never restart while viewing or when device state is unknown. The backend and channel can be built independently; source relocation alone does not require sideloading the existing app.

Live channel configuration lives in `~/Library/Application Support/NeoRoku/live-tv.json` (override `NEO_ROKU_LIVE_CATALOG`); copy the existing live `/live` response into this private file before upgrade. Never commit signed stream URLs or real media/cache. The packaged `channel/images/circle-masks` are generated layout assets; install them to `~/.local/share/neo-roku-service/circle-masks` before activating the new backend. The existing registry and photo cache remain in place.

Channel install is separately authorized: run `NEO_ROKU_CHANNEL_ZIP=/path/to/iyf-roku.zip python3 scripts/install_roku.py --apply` only with confirmed idle TV. `NEO_ROKU_TV_IP` overrides the target. No automatic install or backend restart is performed by staging.

Run `scripts/install-staged.sh OUTPUT_DIR` to install the verified version beside the running executable without restarting it. With explicit idle-TV confirmation, the operator must change the PM2 managed executable to that version, restart, verify `/service/status` and `/live`, and roll back to the previous managed path if health fails. Preserve the old PM2 definition and data; do not sideload an unchanged channel.
