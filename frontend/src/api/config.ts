import { resolveFileEngineUrl } from './tauri';

/**
 * Local module base URLs. Defaults match the backends on main:
 * - aloud-core:        127.0.0.1:19876
 * - aloud-listen:      127.0.0.1:8787
 * - aloud-file-engine: 127.0.0.1:8742
 *
 * Hayden PR #7 ships Next as a static export for Tauri (`output: "export"`),
 * so there is no `/api/*` rewrite proxy. Talk to the module hosts directly
 * (or via NEXT_PUBLIC_*). In the Tauri shell, `get_core_url` wins for core.
 */

export type ApiBases = {
  core: string;
  listen: string;
  fileEngine: string;
  coreWs: string;
  fileEngineWs: string;
};

const DEFAULT_CORE = 'http://127.0.0.1:19876';
const DEFAULT_LISTEN = 'http://127.0.0.1:8787';
const DEFAULT_FILE_ENGINE = 'http://127.0.0.1:8742';

export function websocketUrl(httpBase: string, path: string): string {
  return wsFromHttp(httpBase, path);
}

/**
 * Packaged WKWebView (origin `tauri://localhost`) drops `http://127.0.0.1`
 * as mixed content. `localhost` is the hostname it still allows.
 */
export function loopbackHostnameForWebview(httpBase: string): string {
  try {
    const url = new URL(httpBase);
    if (url.hostname === '127.0.0.1' || url.hostname === '::1') {
      url.hostname = 'localhost';
    }
    return url.toString().replace(/\/$/, '');
  } catch {
    return httpBase.replace(/\/$/, '');
  }
}

function wsFromHttp(httpBase: string, path: string): string {
  try {
    const url = new URL(httpBase);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    url.pathname = path;
    url.search = '';
    url.hash = '';
    return url.toString();
  } catch {
    return `ws://127.0.0.1${path}`;
  }
}

function isBrowser(): boolean {
  return typeof window !== 'undefined';
}

function hasTauri(): boolean {
  return isBrowser() && ('__TAURI_INTERNALS__' in window || '__TAURI__' in window);
}

async function invokeGetCoreUrl(): Promise<string | null> {
  if (!hasTauri()) return null;
  const w = window as unknown as {
    __TAURI__?: { core?: { invoke?: (cmd: string) => Promise<unknown> } };
    __TAURI_INTERNALS__?: { invoke?: (cmd: string) => Promise<unknown> };
  };
  const invoke = w.__TAURI__?.core?.invoke ?? w.__TAURI_INTERNALS__?.invoke;
  if (!invoke) return null;
  try {
    const url = await invoke('get_core_url');
    return typeof url === 'string' ? url.replace(/\/$/, '') : null;
  } catch {
    return null;
  }
}

async function resolveCoreHttp(): Promise<string> {
  if (process.env.NEXT_PUBLIC_CORE_URL) {
    const core = process.env.NEXT_PUBLIC_CORE_URL.replace(/\/$/, '');
    return hasTauri() ? loopbackHostnameForWebview(core) : core;
  }
  if (hasTauri()) {
    // Packaged shell must use the bind-first address from get_core_url.
    // Do not assume 19876 is free or that an unrelated listener is aloud-core.
    const tauriUrl = await invokeGetCoreUrl();
    if (tauriUrl) {
      return loopbackHostnameForWebview(tauriUrl.replace(/\/$/, ''));
    }
    // Unreachable sentinel so readiness fails closed, instead of talking to
    // whatever unrelated process may already hold the default port.
    return loopbackHostnameForWebview('http://127.0.0.1:1');
  }
  return DEFAULT_CORE;
}

export async function resolveApiBases(): Promise<ApiBases> {
  const core = await resolveCoreHttp();
  const listen = (
    process.env.NEXT_PUBLIC_LISTEN_URL || DEFAULT_LISTEN
  ).replace(/\/$/, '');
  let fileEngine = (
    process.env.NEXT_PUBLIC_FILE_ENGINE_URL || DEFAULT_FILE_ENGINE
  ).replace(/\/$/, '');
  if (hasTauri()) {
    fileEngine = loopbackHostnameForWebview(fileEngine);
    const fromShell = await resolveFileEngineUrl();
    if (fromShell) fileEngine = fromShell.replace(/\/$/, '');
  }

  const coreHttpForWs =
    process.env.NEXT_PUBLIC_CORE_URL?.replace(/\/$/, '') ||
    (core.startsWith('http') ? core : DEFAULT_CORE);
  const engineHttpForWs = fileEngine.startsWith('http')
    ? fileEngine
    : DEFAULT_FILE_ENGINE;

  return {
    core,
    listen,
    fileEngine,
    // Two sockets on two processes — Wesley confirmed do not collapse:
    // Hayden aloud-core official-shell events → root WS /ws
    // Wesley aloud-file-engine state/waveforms → /v1/ws
    // (+ HTTP GET /v1/engine/state for file-engine snapshots)
    coreWs: process.env.NEXT_PUBLIC_CORE_WS_URL || websocketUrl(coreHttpForWs, '/ws'),
    fileEngineWs:
      process.env.NEXT_PUBLIC_FILE_ENGINE_WS_URL ||
      websocketUrl(engineHttpForWs, '/v1/ws'),
  };
}

export const STATIC_TEACH_SECTIONS = [
  { id: 'intro', label: '前奏', type: 'intro' as const },
  { id: 'verse', label: '主歌', type: 'verse' as const },
  { id: 'chorus', label: '副歌', type: 'chorus' as const },
  { id: 'bridge', label: '桥段', type: 'bridge' as const },
  { id: 'outro', label: '尾奏', type: 'outro' as const },
];
