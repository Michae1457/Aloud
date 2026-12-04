# Aloud Web UI

Personal listening and DJ practice app. This is the web UI that runs inside a Tauri webview (or Next.js locally) and talks to the three `/v1` modules in this repo over HTTP + WebSocket.

## Overview

- **Quiet Room** — Official single-path clean shell (Hayden / `aloud-core`).
- **Time Machine** / **Parallel Lives** — Listen ledger and version panel (Nolan / `aloud-listen`).
- **After Hours** — Dual-deck practice on user-owned files only (Wesley / `aloud-file-engine`).

Nav labels stay **Quiet Room / Time Machine / After Hours** (two English words). Parallel Lives is not top-level nav.

## Running Locally

```bash
npm install
npm run dev
```

Open http://localhost:3000. The UI uses the **live** typed client by default and proxies:

| Proxy | Default backend |
| --- | --- |
| `/api/core/*` | `http://127.0.0.1:19876` (`aloud-core`) |
| `/api/listen/*` | `http://127.0.0.1:8787` (`aloud-listen`) |
| `/api/engine/*` | `http://127.0.0.1:8742` (`aloud-file-engine`) |

Override with `NEXT_PUBLIC_CORE_URL`, `NEXT_PUBLIC_LISTEN_URL`, `NEXT_PUBLIC_FILE_ENGINE_URL`, or the matching `ALOUD_*_PROXY` rewrite targets. In Tauri, `get_core_url` is preferred for core.

Mock mode is **opt-in only**: `NEXT_PUBLIC_USE_MOCK=true`. It is not the live path.

## Hard constraints (wired in the client)

- Official NetEase streams stay on `/v1/official-player/*` — never HTMLAudio / Web Audio against unofficial URLs, never sent into the file engine.
- Full dual-deck only via `/v1/engine/decks/:deck/load` with `fileId` (user-owned local / mounted-cloud assets).
- `PlaybackRouter` mounts either `OfficialPlayerBar` or `FileEngineBar`, never both.
- Commands are request-response; progress/state is subscribed (core `/ws`, file-engine `/v1/ws`).
- Catalog search that needs real NetEase credentials stays typed; when auth/credentials are missing the UI shows on-canvas empty/next-step copy — no fake-precise catalog data.

## Key `/v1` surfaces used

### Hayden (`aloud-core`)
- Auth, catalog search/track, official-player play/pause/resume/stop/seek/volume/state/queue
- Library import/assets/resolve/matches
- Playback layer + hand-off
- WebSocket: `official-player.state`, `playback.layer`, `playback.engineSwitching`, …

### Nolan (`aloud-listen`)
- `/v1/listen/time-machine/*`, `play-taste`, relationship
- `/v1/listen/parallel-lives`, recordings, link-file

### Wesley (`aloud-file-engine`)
- `/v1/engine/state`, decks load/eject, control, analysis
- `/v1/practice/sessions`, partners, hand-off mirrors
- WebSocket `engine.state`

## Fonts

- UI text: Instrument Sans + Noto Sans SC
- Numeric displays: IBM Plex Mono with tabular nums
