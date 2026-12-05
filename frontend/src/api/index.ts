import {
  createApiClient,
  type AloudApiClient,
} from './client';
import { createMockApiClient } from '@/mock/client';
import {
  loopbackHostnameForWebview,
  resolveApiBases,
  type ApiBases,
} from './config';
import { isTauriShell, resolveCoreUrl } from './tauri';

/**
 * Live modules are the default. Mock is opt-in for isolated UI work only:
 * NEXT_PUBLIC_USE_MOCK=true
 */
const USE_MOCK = process.env.NEXT_PUBLIC_USE_MOCK === 'true';

let apiClient: AloudApiClient | null = null;
let initPromise: Promise<AloudApiClient> | null = null;

export async function initApiClient(bases?: ApiBases): Promise<AloudApiClient> {
  if (apiClient) return apiClient;
  if (initPromise) return initPromise;

  initPromise = (async () => {
    if (USE_MOCK) {
      console.log('[Aloud] Using mock API client (NEXT_PUBLIC_USE_MOCK=true)');
      apiClient = createMockApiClient();
      return apiClient;
    }
    const resolved = bases ?? (await resolveApiBases());
    // Prefer Hayden Tauri get_core_url when the desktop shell is present (PR #7).
    if (isTauriShell()) {
      const core = await resolveCoreUrl();
      if (core) {
        // Shell reports the numeric bind. The page must use localhost or the
        // webview drops auth (and every other /v1 call) before a response.
        resolved.core = loopbackHostnameForWebview(core);
        try {
          const url = new URL(resolved.core);
          url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
          url.pathname = '/ws';
          url.search = '';
          url.hash = '';
          resolved.coreWs = url.toString();
        } catch {
          // keep existing coreWs
        }
      }
    }
    console.log(
      `[Aloud] Live API — core=${resolved.core} listen=${resolved.listen} fileEngine=${resolved.fileEngine} coreWs=${resolved.coreWs} engineWs=${resolved.fileEngineWs}`
    );
    apiClient = await createApiClient(resolved);
    return apiClient;
  })();

  return initPromise;
}

/**
 * Hayden PR #7 name: warm the client (resolves Tauri `get_core_url`) before
 * first Quiet Room control. Alias of initApiClient.
 */
export async function ensureApiClient(
  bases?: ApiBases
): Promise<AloudApiClient> {
  return initApiClient(bases);
}

/** Returns the live client. Call initApiClient() / ensureApiClient() once at app start. */
export function getApiClient(): AloudApiClient {
  if (!apiClient) {
    if (USE_MOCK) {
      apiClient = createMockApiClient();
      return apiClient;
    }
    // Synchronous fallback with proxy defaults so hooks can call immediately.
    // initApiClient() upgrades Tauri core URL when available.
    throw new Error(
      'API client not initialized. Call await initApiClient() before rendering.'
    );
  }
  return apiClient;
}

export function tryGetApiClient(): AloudApiClient | null {
  return apiClient;
}

export type { AloudApiClient };
export { createApiClient, createMockApiClient };
export type { ApiBases } from './config';
export {
  ApiRequestError,
  CATALOG_SEARCH_NEXT_STEP,
  CATALOG_SEARCH_PENDING,
  NO_OFFICIAL_PLAYABLE,
  NO_OFFICIAL_PLAYABLE_NEXT_STEP,
  LAYER_CONFLICT,
  LAYER_CONFLICT_NEXT_STEP,
  OFFICIAL_IMPORT_NEXT_STEP,
  OFFICIAL_IMPORT_PENDING,
  OFFICIAL_ORIGINAL_ID_NEXT_STEP,
  LOGIN_EXPIRED_NOTICE,
  OFFICIAL_TRACK_UNPLAYABLE_NOTICE,
  OFFICIAL_PLAYBACK_NOT_READY,
  OFFICIAL_PLAYBACK_NOT_READY_NEXT_STEP,
  QUOTA_EXCEEDED_NOTICE,
  AUTH_CORE_NOT_RUNNING,
  AUTH_CREDENTIALS_MISSING_NOTICE,
  AUTH_CREDENTIALS_SAVE_FAILED,
  AUTH_CREDENTIALS_SAVED_NOTICE,
  AUTH_KEYCHAIN_UNAVAILABLE_NOTICE,
  AUTH_LOGIN_UNAVAILABLE,
  AUTH_QR_LOAD_FAILED,
  AUTH_STATUS_UNAVAILABLE,
  officialAuthErrorMessage,
  officialShellFeedback,
  officialShellNotice,
  PRACTICE_DESK_NOT_READY_NEXT_STEP,
  PRACTICE_DESK_RETRY_LABEL,
  STREAM_NOT_ALLOWED_IN_FILE_ENGINE,
  STREAM_REJECTED_NEXT_STEP,
} from './http';
export {
  isTauriShell,
  resolveCoreUrl,
  invokePlaybackLayer,
  invokeHandoffToFile,
  invokeHandoffToOfficial,
  invokeOfficialPlayer,
  invokePickFiles,
  openExternalUrl,
} from './tauri';
