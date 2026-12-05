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

Open http://localhost:3000. The UI uses the **live** typed client by default and talks to the module hosts directly (Hayden PR #7 uses Next `output: "export"` for Tauri `frontendDist`, so there is no `/api/*` rewrite proxy):

| Module | Default |
| --- | --- |
| `aloud-core` | `http://127.0.0.1:19876` |
| `aloud-listen` | `http://127.0.0.1:8787` |
| `aloud-file-engine` | `http://127.0.0.1:8742` |

Override with `NEXT_PUBLIC_CORE_URL`, `NEXT_PUBLIC_LISTEN_URL`, `NEXT_PUBLIC_FILE_ENGINE_URL`. In the Tauri shell, Hayden’s `get_core_url` IPC is preferred for core.

Mock mode is **opt-in only**: `NEXT_PUBLIC_USE_MOCK=true`. It is not the live path.

## Hard constraints (wired in the client)

- Official NetEase streams stay on `/v1/official-player/*` — never HTMLAudio / Web Audio against unofficial URLs, never sent into the file engine.
- Full dual-deck only via `/v1/engine/decks/:deck/load` with `fileId` (user-owned local / mounted-cloud assets).
- `PlaybackRouter` mounts either `OfficialPlayerBar` or `FileEngineBar`, never both.
- Commands are request-response. Official progress is `GET /v1/official-player/state` (polled while a session is playing or paused). Core root `/ws` still applies `official-player.state` when a frame arrives. File-engine progress stays on its own `/v1/ws` (+ `/v1/engine/state`). Do not collapse the two sockets.
- `POST /v1/official-player/play` sends `originalId` when the client already has it. Desktop IPC is preferred; otherwise HTTP.
- 503 not-ready and `LAYER_CONFLICT` stay on the canvas (one line and the next step). Official play is not started while the file layer is active.
- The official player bar calls `seek`, `previous`, `next`, and the volume fader on `/v1/official-player`. Quiet Room search, 歌单, 每日推荐, and lyrics call `/v1/catalog/*` only while logged in. Catalog list `playable=false` is advisory (still shown); official play/queue may still be attempted — final entitlement is `ncm-cli play`. Quota stops further official requests. `POST /v1/listen/official-import` stays unwired.

## Key `/v1` surfaces used

### Hayden (`aloud-core`) — clean shell
- Official player: `play` / `pause` / `resume` / `stop` / `seek` / `volume` / `next` / `previous` + `state` (progress poll) / `queue` (GET|POST|DELETE, add/clear/replace)
- Catalog, used by Quiet Room when logged in: `GET /v1/catalog/search?q=`, `GET /v1/catalog/tracks/:officialId` (+ `/lyrics`), `GET /v1/catalog/playlists`, `GET /v1/catalog/playlists/:id`, `GET /v1/catalog/daily-recommend`
- Library import/assets/resolve/matches; playback layer + hand-off
- Official-shell events: **root** `WS /ws` (not Wesley’s `/v1/ws` — different socket)
- Desktop IPC (Hayden PR #7): `get_core_url`, `playback_layer`, `handoff_to_*`, `official_player` — frontend prefers these when Tauri is present; does not rewrite `src-tauri`

### Nolan (`aloud-listen`) — exact `/v1/listen` routes only
- Time Machine: `years` / `months` / `days` / `days/{date}` / `works/{workId}/relationship`
- Play-taste: `POST .../days/{date}/play-taste` → 409 `NO_OFFICIAL_PLAYABLE` on-canvas (no modal)
- Parallel Lives: `GET /v1/listen/parallel-lives?recordingId=` or `?workId=` (+ optional `layer` / `deckA` / `deckB`)
- Stats: `GET /v1/listen/stats?workId=` or `?fileId=`
- Scrobble: `POST /v1/listen/events/scrobble` (failure must not interrupt playback)
- **Not hard-wired**: `POST /v1/listen/official-import` — typed gap until catalog confirmation

### Wesley (`aloud-file-engine`) — exact paths
- Sessions: `/v1/practice/sessions` (+ `current`, `preserve`, `resume`)
- Load: `/v1/engine/decks/:deck/load` (`fileId` only)
- Control: `/v1/engine/control`
- State / waveforms: file-engine `/v1/ws` + `/v1/engine/state` (not Hayden’s `/ws`)
- Handoff: `/v1/playback/hand-off/to-file`, `/v1/playback/hand-off/to-official`
- Stream payloads → `STREAM_NOT_ALLOWED_IN_FILE_ENGINE` (on-canvas next step: add a user-owned file)

## Fonts

- UI text: Instrument Sans + Noto Sans SC
- Numeric displays: IBM Plex Mono with tabular nums
