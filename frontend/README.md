# Aloud Web UI

Personal listening and DJ practice app. This is the web UI that runs inside a Tauri webview and communicates with aloud-core via a local HTTP+WebSocket API.

## Overview

Aloud has three main surfaces:

- **Quiet Room** — Clean playback shell for streaming (currently NetEase). Now playing, queue, search, and structure teaching overlay.
- **Time Machine** — Date-based listening history with official records and local records tracked separately.
- **After Hours** — Dual-deck DJ workbench for practice sessions using local files.

Plus:

- **Parallel Lives** — Right-hand panel showing alternative versions of the current track (live recordings, remixes, covers).

## Running Locally

```bash
npm install
npm run dev
```

The app runs with a mock API client by default. Open http://localhost:3000 to see the UI.

## Architecture

```
src/
├── api/           # API client interface and HTTP implementation
├── mock/          # Mock data and mock API client for standalone development
├── components/    # Shared UI components (Button, Badge, Cover, etc.)
├── features/      # Feature modules
│   ├── quiet-room/
│   ├── time-machine/
│   ├── after-hours/
│   └── parallel-lives/
├── store/         # Zustand state stores
├── types/         # TypeScript type definitions
└── app/           # Next.js app router pages
```

## API Contract

The UI expects aloud-core to provide a `/v1` HTTP+WebSocket API. Key endpoints:

### Player API
- `GET /v1/player/state` — Current playback state
- `POST /v1/player/play` — Start playback
- `POST /v1/player/pause` — Pause playback
- `POST /v1/player/seek` — Seek to position
- `POST /v1/player/play-track` — Play specific track
- WebSocket subscription for state updates

### Queue API
- `GET /v1/queue` — Get current queue
- `POST /v1/queue/add` — Add track to queue
- `DELETE /v1/queue/{id}` — Remove from queue

### Time Machine API
- `GET /v1/time-machine/{year}/{month}` — Get month history
- `GET /v1/time-machine/day/{date}` — Get day detail
- `POST /v1/time-machine/play-taste` — Generate queue from day's taste

### File Engine API (for After Hours)
- `GET /v1/deck/{A|B}/state` — Get deck state
- `POST /v1/deck/{A|B}/load` — Load file to deck
- `POST /v1/deck/{A|B}/play` — Play deck
- Mixer controls at `/v1/mixer/*`
- WebSocket subscriptions for real-time deck state

See `src/api/client.ts` for the complete interface definition.

## Mock Mode

The mock client (`src/mock/client.ts`) simulates the full API for standalone UI development:

- Provides fixture tracks (《北窗》, 《旧自行车》, etc.) — these are placeholders, not real catalog entries
- Simulates playback position updates
- Generates waveform and beat grid data
- Maintains deck state for the DJ workbench

Set `NEXT_PUBLIC_USE_MOCK=false` to use the real API client against aloud-core.

## Themes

Three accent themes are available via `data-theme` attribute on `<html>`:

- `ivory` (default) — Warm cream accent
- `clay` — Terracotta accent  
- `sage` — Muted green accent

The near-black background stays constant; only accent tokens change.

## Integration Notes

**For Tauri integration (Hayden):**
- The UI is designed to run in a Tauri webview at desktop resolution (1440×900 baseline)
- `src-tauri` loads this app (`devUrl` port 3000; production `frontend/out` via `output: "export"`). Next 16 `cacheComponents` / `partialPrefetching` stay off because they conflict with static export.
- With `NEXT_PUBLIC_USE_MOCK=false`, Quiet Room controls hit Hayden `/v1/official-player/*`
- Layer hand-off uses Hayden `/v1/playback/hand-off/*` (via `api.playback` or Tauri IPC) — never stack engines
- Inside the shell, `ensureApiClient()` resolves aloud-core through `get_core_url`
- Official playback commands go through the API, not HTMLAudio
- The file engine bar is shown when `activeEngine === 'file'`

**For Time Machine / Parallel Lives backend (Nolan):**
- Record source is `official` (from streaming service) or `local` (tracked by this app)
- `play-taste` returns a queue; the frontend handles playback

**For file engine backend (Wesley):**
- Jog wheel and fader events are continuous (not pre-throttled)
- Waveforms are drawn from grid/peak data arrays
- Sync can be toggled per deck

## Fonts

- UI text: Instrument Sans + Noto Sans SC (for CJK)
- Numeric displays: IBM Plex Mono with tabular nums

Fonts are loaded via Fontsource packages.
