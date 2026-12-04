/**
 * Thin desktop bridge: discover aloud-core and optionally invoke Hayden's
 * `/v1` playback/layer commands via Tauri IPC.
 *
 * No secrets cross this boundary. Official streaming stays on
 * `/v1/official-player/*`; layer changes use `/v1/playback/hand-off/*`.
 */

type TauriInvoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

function getInvoke(): TauriInvoke | null {
  if (typeof window === 'undefined') return null;
  const tauri = (window as unknown as { __TAURI__?: { core?: { invoke?: TauriInvoke } } })
    .__TAURI__;
  return tauri?.core?.invoke ?? null;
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

export async function invokeOfficialPlayer(
  action: string,
  body?: Record<string, unknown>,
): Promise<unknown> {
  const invoke = getInvoke();
  if (!invoke) throw new Error('Not running inside the Tauri shell');
  return invoke('official_player', { action, body });
}
