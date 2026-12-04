# Aloud

Team repository: [github.com/Michae1457/Aloud](https://github.com/Michae1457/Aloud).

Personal music practice companion. The app UI lives in `frontend/` (Next.js). Hayden's playback and library backend lives in the Rust workspace below and speaks HTTP + WebSocket on `127.0.0.1:19876`.

**Rust 1.85+** is required (`rust-toolchain.toml` pins channel `1.85`). The previous recovery run stopped on Rust 1.83 before this code was pushed.

## Layout

```
├── frontend/                 # App UI (already on main). Do not replace this with a second UI.
├── Cargo.toml                # Rust workspace. src-tauri is not a default member.
├── rust-toolchain.toml       # channel = "1.85"
├── crates/
│   ├── aloud-types/          # Shared types, error codes, API structs
│   ├── aloud-library/        # Local asset index (SQLite), import, metadata, match
│   ├── aloud-official/       # NetEase official path: keychain, Open Platform, mpv
│   ├── aloud-playback/       # Playback layer + hand-off. Stubs for file engine and listen
│   └── aloud-core/           # HTTP + WebSocket server (`aloud-core` binary)
└── src-tauri/                # Desktop shell. Not in the default workspace (needs webkit2gtk).
```

Reserved for other teammates and intentionally absent from this tree:

- `crates/aloud-file-engine` — Wesley. Dual-deck playback of user-owned local files and OS-mounted cloud folders. `aloud-playback` only defines a `FileEngineClient` stub.
- `aloud-listen/` — Nolan. Listen / scrobble service. `aloud-playback` only defines a `ListenServiceClient` stub.

The recovered debug Vite app (`ui/`) is **not** in this repo. It was a developer UI for Hayden's APIs and would sit beside `frontend/` as a second app. `src-tauri/tauri.conf.json` still points `frontendDist` / `beforeDevCommand` at that omitted `ui/` (`http://localhost:5173`). It is not wired to `frontend/` (Next.js, port 3000). Bundle icons listed in that config are also not in the recovered tree.

## Hard constraints

1. **Dual-deck practice is only for user-owned local files** or OS-mounted cloud folders. NetEase streaming audio never enters the self-built file engine.
2. **NetEase streaming stays on the official path:** Open Platform API → official playback service → mpv, in-process. No orpheus, and do not launch the official NetEase GUI.
3. **No unofficial APIs.** No reverse-engineered clients, no unauthorized third-party NetEase APIs (including NeteaseCloudMusicApi), no browser/HTMLAudio direct stream URLs.
4. **The two playback layers never stack on the same output.** Hand-off goes through `/v1/playback/hand-off/*`. Streaming never enters the file engine.
5. **Credentials stay in the OS keychain.** AppID, PrivateKey, and user tokens are never committed, logged, sent to the UI, or stored as plaintext in SQLite. This repo must not contain `.env` files or secrets.

Official catalog and playback features boot without credentials and return documented errors until AppID / PrivateKey are supplied at runtime. Do not hardcode them.

## Requirements

- Rust 1.85+ (`rust-toolchain.toml` requests channel `1.85`). Rust 1.83 cannot build this tree.
- mpv 0.34+ (0.40+ recommended) for official in-shell playback
- Linux Tauri builds also need `webkit2gtk-4.1` and `libappindicator3`. `src-tauri` stays out of `[workspace].members` for that reason and was not compiled in the import.

The recovered manifest pinned Tokio 1.35 and Axum 0.6 so an older toolchain might resolve. The server source calls Axum 0.7 `axum::serve`, and metadata uses Lofty 0.21 (`lofty::prelude` / `Probe`). The workspace now depends on Tokio 1.43+, Axum 0.7.9, and Lofty 0.21.1. `Cargo.lock` also holds older transitive crates (`encoding_rs` 0.8.35, ICU 2.1) because current crates.io releases of those crates require Rust 1.88.

## Development

```bash
# Default workspace only (no Tauri)
cargo run -p aloud-core

ALOUD_BIND_ADDR=127.0.0.1:19876 \
ALOUD_LOG_LEVEL=debug \
cargo run -p aloud-core
```

HTTP: `http://127.0.0.1:19876`. WebSocket: `ws://127.0.0.1:19876/ws`.

Other env vars read by `aloud-core`: `ALOUD_DB_PATH`, `ALOUD_MPV_PATH`, `ALOUD_CORS_ENABLED`.

`frontend/` runs on its own (`cd frontend && npm install && npm run dev`) and uses a mock API client unless `NEXT_PUBLIC_USE_MOCK=false`. See `frontend/README.md`. Its documented routes (`/v1/player/*`, `/v1/deck/*`, time machine) are the UI contract; Hayden's server currently exposes the `/v1` surface listed below. Wiring those two contracts together is follow-up work.

```bash
cargo test --workspace
```

On Rust 1.85.1 that command compiled the five default members and passed 60 unit tests (3 `aloud-core`, 13 `aloud-library`, 11 `aloud-official`, 16 `aloud-playback`, 17 `aloud-types`). It does not build `src-tauri`. Official NetEase playback is still a stub until AppID / PrivateKey are supplied at runtime; those tests cover the degraded path, not a live Open Platform session.

`src-tauri` is built separately, and only where webkit2gtk is available:

```bash
cd src-tauri && cargo build
```

That command still expects the omitted debug `ui/` until the shell is pointed at `frontend/`.

## Hayden API surface

All of these are under `/v1`.

| Area | Endpoints |
|------|-----------|
| Auth | `GET /auth/status`, `POST /auth/login/start`, `GET /auth/login/wait`, `POST /auth/logout` |
| Library | `POST /library/import-files`, `POST /library/import-folder`, `GET /library/assets`, `GET/DELETE /library/assets/:id`, `GET /library/matches`, `POST /library/matches/resolve`, `POST /library/resolve` |
| Official player | `POST /official-player/play`, `pause`, `resume`, `stop`, `seek`, `volume`; `GET /official-player/state`, `GET /official-player/queue` |
| Layer / hand-off | `GET /playback/layer`, `POST /playback/hand-off/to-file`, `POST /playback/hand-off/to-official` |
| Catalog | `GET /catalog/search`, `GET /catalog/track/:id` |

WebSocket events include `official-player.state`, `playback.layer`, `playback.engineSwitching`, `auth.status`, `quota.status`, `library.importProgress`, and `library.changed`.

Errors use `DOMAIN_CATEGORY_SPECIFIC` (`AUTH_CREDENTIALS_MISSING`, `PLAYBACK_HANDOFF_IN_PROGRESS`, `LAYER_CONFLICT`, and so on). Details live in `crates/aloud-types`.

## Blockers that are not code

- No AppID / PrivateKey in the repo. Official search, playback, and token refresh stay degraded until those are provided through the keychain.
- History, rankings, song detail, aliases, numeric quota, seek stability, and 云盘 list/download are implemented only where public official docs support them.
- Official reference client: `@music163/ncm-cli` 0.1.7 with `player=mpv` (not orpheus).

## License

MIT
