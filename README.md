# Aloud

Team repository: [github.com/Michae1457/Aloud](https://github.com/Michae1457/Aloud).

Personal music practice companion. The app UI lives in `frontend/` (Next.js). Hayden's playback and library backend lives in the Rust workspace below and speaks HTTP + WebSocket on `127.0.0.1:19876`.

**Rust 1.85+** is required (`rust-toolchain.toml` pins channel `1.85`).

## Layout

```
├── frontend/                 # App UI (Miles). Do not replace this with a second UI.
├── Cargo.toml                # Rust workspace. src-tauri is a member but not a default-member.
├── rust-toolchain.toml       # channel = "1.85"
├── crates/
│   ├── aloud-types/          # Shared types, error codes, API structs
│   ├── aloud-library/        # Local asset index (SQLite), import, metadata, match
│   ├── aloud-official/       # NetEase official path: keychain, Open Platform, mpv
│   ├── aloud-playback/       # Playback layer + hand-off. Stubs for file engine and listen
│   ├── aloud-file-engine/    # Wesley. Dual-deck local-file practice engine
│   └── aloud-core/           # HTTP + WebSocket server (`aloud-core` binary)
├── aloud-listen/             # Nolan. Time Machine / Parallel Lives (Python)
└── src-tauri/                # Desktop shell. Not in the default workspace (needs webkit2gtk).
```

## Desktop shell ↔ frontend (wired)

`src-tauri/tauri.conf.json` targets Miles's Next.js app:

| Setting | Value |
|---------|--------|
| `devUrl` | `http://localhost:3000` (`frontend` `npm run dev` → `next dev`) |
| `beforeDevCommand` | `cd frontend && npm run dev` |
| `beforeBuildCommand` | `cd frontend && npm run build` |
| `frontendDist` | `../frontend/out` (Next `output: "export"`) |

Placeholder bundle icons live under `src-tauri/icons/` (replace with branded assets later).

Tauri IPC bridge (no secrets):

- `get_core_url` — discover in-process aloud-core
- `playback_layer` / `handoff_to_file` / `handoff_to_official` — Hayden `/v1/playback/*`
- `official_player` — Hayden `/v1/official-player/*`
- `pick_files` / `pick_folder` — native pickers (opaque tokens only)

The frontend HTTP client (when `NEXT_PUBLIC_USE_MOCK=false`) maps Quiet Room controls to those same Hayden routes. Layer hand-off is exclusive: official (SDK + mpv) and Wesley's file engine never stack. After Hours deck/mixer traffic stays on Miles's UI contract for Wesley; Time Machine / Parallel Lives stay on Nolan's `aloud-listen/`.

**Compile note (this VM):** Rust **1.85.1** is installed. `Cargo.lock` pins a few Tauri transitive crates (`time` 0.3.36, `serde_with` 3.12, `plist` 1.7, `darling` 0.20.10) so resolution stays on the 1.85 toolchain. `cd src-tauri && cargo build` still **cannot succeed here**: Linux GTK/WebKit packages are missing (`gdk-3.0` / `webkit2gtk-4.1`). Default members (no Tauri) build and test: `cargo test`. Skip the shell with `cargo test --workspace --exclude aloud`.

## Hard constraints

1. **Dual-deck practice is only for user-owned local files** or OS-mounted cloud folders. NetEase streaming audio never enters the self-built file engine.
2. **NetEase streaming stays on the official path:** `@music163/ncm-cli` (Open Platform) → mpv (ncm-cli-owned, headless). Aloud owns play/pause/resume/stop/volume/state via `/v1/official-player/*`. No orpheus, no NetEase GUI, no Aloud mpv wrapper, no window embedding.
3. **No unofficial APIs.** No reverse-engineered clients, no unauthorized third-party NetEase APIs (including NeteaseCloudMusicApi), no browser/HTMLAudio direct stream URLs.
4. **The two playback layers never stack on the same output.** Hand-off goes through `/v1/playback/hand-off/*`. Streaming never enters the file engine.
5. **Credentials stay in the OS keychain.** AppID, PrivateKey, and user tokens are never committed, logged, sent to the UI, or stored as plaintext in SQLite. This repo must not contain `.env` files or secrets.

Official catalog and playback features boot without credentials and return documented errors until AppID / PrivateKey are supplied at runtime. Do not hardcode them. QR login, official play controls, catalog search/playlists/daily-recommend/lyrics, queue, previous/next, and seek (`ncm-cli seek`) are wired through ncm-cli once credentials and login are present. Official-import stays unconnected.

### Official credentials (keychain only)

AppID / PrivateKey live in the OS keychain. **Never commit values.** Documented slots (names only):

| Item | Name |
|------|------|
| Keychain service | `com.aloud.app` |
| App ID account | `netease_app_id` |
| Private key account | `netease_private_key` |

Provision paths (localhost / local machine only):

1. **Settings → 网易云音乐** paste-once form → `POST /v1/auth/credentials` (loopback clients only). Drafts are cleared after save; responses never echo secrets.
2. **One-shot CLI** (reads env at runtime, never logs values):

```bash
ALOUD_NETEASE_APP_ID=… ALOUD_NETEASE_PRIVATE_KEY=… \
  cargo run -p aloud-core -- provision-credentials
```

Health and auth status expose `keychainState`: `ready` | `empty` | `unavailable`. Missing slots (`empty`) keep the copy 「官方凭证未配置」; ACL / Allow / timeout (`unavailable`) uses a distinct message and Settings offers **重新检测** (`POST /v1/auth/credentials/probe`).

## Requirements

- Rust 1.85+ (`rust-toolchain.toml` requests channel `1.85`).
- Node.js 20+ for `frontend/`
- mpv 0.34+ (0.40+ recommended) for official in-shell playback
- Linux Tauri builds also need `webkit2gtk-4.1` and `libappindicator3`. `src-tauri` is a workspace member but omitted from `default-members` so plain `cargo test` skips it.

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

```bash
cd frontend && npm install && npm run dev
# http://localhost:3000 — mock client unless NEXT_PUBLIC_USE_MOCK=false
NEXT_PUBLIC_USE_MOCK=false NEXT_PUBLIC_API_URL=http://127.0.0.1:19876/v1 npm run dev
```

```bash
cargo test --workspace
```

Where webkit2gtk is installed:

```bash
cd frontend && npm install && npm run build   # writes frontend/out
cd ../src-tauri && cargo build
# or: cargo tauri dev  (if tauri-cli is installed)
```

## Hayden API surface

All of these are under `/v1`.

| Area | Endpoints |
|------|-----------|
| Auth | `GET /auth/status`, `POST /auth/login/start`, `GET /auth/login/wait`, `POST /auth/logout`, `POST /auth/credentials` (loopback), `POST /auth/credentials/probe` (loopback) |
| Library | `POST /library/import-files`, `POST /library/import-folder`, `GET /library/assets`, `GET/DELETE /library/assets/:id`, `GET /library/matches`, `POST /library/matches/resolve`, `POST /library/resolve` |
| Official player | `POST /official-player/play`, `pause`, `resume`, `stop`, `seek`, `next`, `previous`, `volume`; `GET|POST|DELETE /official-player/queue` (+ `/queue/add`, `/queue/clear`); `GET /official-player/state` |
| Layer / hand-off | `GET /playback/layer`, `POST /playback/hand-off/to-file`, `POST /playback/hand-off/to-official` |
| Catalog | `GET /catalog/search?q=`, `GET /catalog/tracks/:officialId` (+ `/lyrics`), `GET /catalog/playlists`, `GET /catalog/playlists/:id`, `GET /catalog/daily-recommend` |

WebSocket events include `official-player.state`, `playback.layer`, `playback.engineSwitching`, `auth.status`, `quota.status`, `library.importProgress`, and `library.changed`.

Errors use `DOMAIN_CATEGORY_SPECIFIC` (`AUTH_CREDENTIALS_MISSING`, `PLAYBACK_HANDOFF_IN_PROGRESS`, `LAYER_CONFLICT`, and so on). Details live in `crates/aloud-types`.

## Left for teammates

- **Miles:** richer Quiet Room UX against live core (queue metadata, teach-structure), and any further Next/Tauri polish beyond this shell wire-up.
- **Wesley:** After Hours deck/mixer HTTP alignment with `crates/aloud-file-engine` (`/v1/engine/*`); hand-off target readiness when a local asset is loaded.
- **Nolan:** Time Machine / Parallel Lives HTTP behind `aloud-listen/` (frontend still uses Miles's `/time-machine/*` and `/parallel-lives/*` UI paths).

## Blockers that are not code

- No AppID / PrivateKey in the repo. Official search, playback, and token refresh stay degraded until those are provided through the keychain (`com.aloud.app` / `netease_app_id` / `netease_private_key`) via Settings or `provision-credentials`.
- History, rankings, song detail, aliases, numeric quota, seek stability, and 云盘 list/download are implemented only where public official docs support them.
- Official reference client: `@music163/ncm-cli` 0.1.7 with `player=mpv` (not orpheus).

## License

MIT
