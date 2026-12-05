/**
 * Thin desktop bridge: discover aloud-core and optionally invoke Hayden's
 * `/v1` playback/layer commands via Tauri IPC (PR #7).
 *
 * No secrets cross this boundary. Official streaming stays on
 * `/v1/official-player/*`; layer changes use `/v1/playback/hand-off/*`.
 * Do not rewrite src-tauri from the frontend wiring PR.
 */

type TauriInvoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

function getInvoke(): TauriInvoke | null {
  if (typeof window === 'undefined') return null;
  // Tauri 2 may expose either __TAURI__.core.invoke or __TAURI_INTERNALS__.invoke
  const w = window as unknown as {
    __TAURI__?: { core?: { invoke?: TauriInvoke } };
    __TAURI_INTERNALS__?: { invoke?: TauriInvoke };
  };
  return w.__TAURI__?.core?.invoke ?? w.__TAURI_INTERNALS__?.invoke ?? null;
}

export function isTauriShell(): boolean {
  return getInvoke() !== null;
}

/** Resolve aloud-core base URL (e.g. http://127.0.0.1:19876). */
export async function resolveCoreUrl(): Promise<string | null> {
  const invoke = getInvoke();
  if (!invoke) return null;
  try {
    return await invoke<string>('get_core_url');
  } catch {
    return null;
  }
}

/**
 * Practice-desk base for the packaged webview (`http://localhost:port`).
 * Numeric loopback is mixed content from `tauri://localhost`.
 */
export async function resolveFileEngineUrl(): Promise<string | null> {
  const invoke = getInvoke();
  if (!invoke) return null;
  try {
    const url = await invoke<string>('get_file_engine_url');
    return typeof url === 'string' ? url.replace(/\/$/, '') : null;
  } catch {
    return null;
  }
}

export async function invokePlaybackLayer(): Promise<unknown> {
  const invoke = getInvoke();
  if (!invoke) throw new Error('Not running inside the Tauri shell');
  return invoke('playback_layer');
}

export async function invokeHandoffToFile(body: {
  assetId: string;
  resumePositionMs?: number;
}): Promise<unknown> {
  const invoke = getInvoke();
  if (!invoke) throw new Error('Not running inside the Tauri shell');
  return invoke('handoff_to_file', { body });
}

export async function invokeHandoffToOfficial(body: {
  trackId: string;
  resumePositionMs?: number;
}): Promise<unknown> {
  const invoke = getInvoke();
  if (!invoke) throw new Error('Not running inside the Tauri shell');
  return invoke('handoff_to_official', { body });
}

/**
 * Official Quiet Room player via Hayden IPC.
 * Confirmed live actions: play / pause / resume / stop / seek / volume / next /
 * previous / state / queue (+ add/clear/replace/remove).
 */
export async function invokeOfficialPlayer(
  action: string,
  body?: Record<string, unknown>
): Promise<unknown> {
  const invoke = getInvoke();
  if (!invoke) throw new Error('Not running inside the Tauri shell');
  return invoke('official_player', { action, body });
}

/**
 * Open an http(s) URL in the system browser via the existing shell plugin.
 * Used for the official authorization page. No secrets cross this boundary.
 */
export async function openExternalUrl(url: string): Promise<boolean> {
  const invoke = getInvoke();
  if (!invoke) return false;
  try {
    await invoke('plugin:shell|open', { path: url });
    return true;
  } catch {
    return false;
  }
}

/**
 * Opaque path tokens from the native picker (Hayden `pick_files`).
 * A missing shell returns [] (browser). A command failure rejects so the
 * deck can say the dialog did not open, instead of looking like a cancel.
 */
export async function invokePickFiles(): Promise<string[]> {
  const invoke = getInvoke();
  if (!invoke) return [];
  const picked = await invoke<string[]>('pick_files');
  return Array.isArray(picked) ? picked : [];
}
