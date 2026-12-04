import { createApiClient, type AloudApiClient } from './client';
import { createMockApiClient } from '@/mock/client';

const USE_MOCK = process.env.NEXT_PUBLIC_USE_MOCK !== 'false';

let apiClient: AloudApiClient | null = null;

export function getApiClient(): AloudApiClient {
  if (!apiClient) {
    if (USE_MOCK) {
      console.log('[Aloud] Using mock API client');
      apiClient = createMockApiClient();
    } else {
      const baseUrl = process.env.NEXT_PUBLIC_API_URL || '/v1';
      console.log(`[Aloud] Using HTTP API client at ${baseUrl}`);
      apiClient = createApiClient(baseUrl);
    }
  }
  return apiClient;
}

export type { AloudApiClient };
export { createApiClient, createMockApiClient };
