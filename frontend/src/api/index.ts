import {
  createApiClient,
  type AloudApiClient,
} from './client';
import { createMockApiClient } from '@/mock/client';
import { resolveApiBases, type ApiBases } from './config';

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
    console.log(
      `[Aloud] Live API — core=${resolved.core} listen=${resolved.listen} fileEngine=${resolved.fileEngine}`
    );
    apiClient = await createApiClient(resolved);
    return apiClient;
  })();

  return initPromise;
}

/** Returns the live client. Call initApiClient() once at app start. */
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
  STREAM_NOT_ALLOWED_IN_FILE_ENGINE,
  STREAM_REJECTED_NEXT_STEP,
} from './http';
