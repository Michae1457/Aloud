import { createApiClient, type AloudApiClient } from './client';
import { createMockApiClient } from '@/mock/client';
import { isTauriShell, resolveCoreUrl } from './tauri';

const USE_MOCK = process.env.NEXT_PUBLIC_USE_MOCK !== 'false';

let apiClient: AloudApiClient | null = null;
let apiClientPromise: Promise<AloudApiClient> | null = null;

function defaultHttpBase(): string {
  return process.env.NEXT_PUBLIC_API_URL || 'http://127.0.0.1:19876/v1';
}

async function buildClient(): Promise<AloudApiClient> {
  if (USE_MOCK) {
    console.log('[Aloud] Using mock API client');
    return createMockApiClient();
  }

  let baseUrl = defaultHttpBase();
  if (isTauriShell()) {
    const core = await resolveCoreUrl();
    if (core) {
      baseUrl = `${core.replace(/\/$/, '')}/v1`;
      console.log(`[Aloud] Tauri shell → aloud-core at ${baseUrl}`);
    } else {
      console.warn('[Aloud] Tauri shell but core URL unavailable; falling back to', baseUrl);
    }
  } else {
    console.log(`[Aloud] Using HTTP API client at ${baseUrl}`);
  }

  return createApiClient(baseUrl);
}

/** Sync accessor — prefer getApiClientAsync in Tauri so core URL can resolve. */
export function getApiClient(): AloudApiClient {
  if (!apiClient) {
    if (USE_MOCK) {
      apiClient = createMockApiClient();
    } else {
      // Sync path: env / default. Tauri callers should warm via ensureApiClient().
      apiClient = createApiClient(defaultHttpBase());
      void ensureApiClient();
    }
  }
  return apiClient;
}

/** Resolve core URL inside the Tauri shell before first real API use. */
export async function ensureApiClient(): Promise<AloudApiClient> {
  if (apiClient && (USE_MOCK || !isTauriShell())) {
    return apiClient;
  }
  if (!apiClientPromise) {
    apiClientPromise = buildClient().then((client) => {
      apiClient = client;
      return client;
    });
  }
  return apiClientPromise;
}

export type { AloudApiClient };
export { createApiClient, createMockApiClient };
export {
  isTauriShell,
  resolveCoreUrl,
  invokePlaybackLayer,
  invokeHandoffToFile,
  invokeHandoffToOfficial,
  invokeOfficialPlayer,
} from './tauri';
