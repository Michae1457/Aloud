import type { ApiError } from '@/types';

export const STREAM_NOT_ALLOWED_IN_FILE_ENGINE = 'STREAM_NOT_ALLOWED_IN_FILE_ENGINE';

/** On-canvas next step when the file engine rejects a stream payload. */
export const STREAM_REJECTED_NEXT_STEP =
  '文件引擎只接受你自己的本地或已挂载文件，不接收流媒体。请添加用户拥有的文件后再上盘。';

/** Hayden: seek still depends on a user console check — typed gap, do not call. */
export const OFFICIAL_SEEK_PENDING = 'OFFICIAL_SEEK_PENDING';
export const OFFICIAL_SEEK_NEXT_STEP =
  '干净壳精确跳转仍待官方控制台核对。先按讲解听，不调用 /v1/official-player/seek。';

/** Hayden: catalog search still depends on a user console check — typed gap. */
export const CATALOG_SEARCH_PENDING = 'CATALOG_SEARCH_PENDING';
export const CATALOG_SEARCH_NEXT_STEP =
  '官方曲库搜索仍待控制台核对，前端不硬接 /v1/catalog/search。本地文件库仍可从 After Hours 添加。';

/** Nolan: official-import waits on catalog confirmation — typed gap, do not call. */
export const OFFICIAL_IMPORT_PENDING = 'OFFICIAL_IMPORT_PENDING';
export const OFFICIAL_IMPORT_NEXT_STEP =
  '官方听歌记录导入仍待目录确认。前端不硬接 POST /v1/listen/official-import；本机账本与 Time Machine 仍可用。';

/** Nolan play-taste: no track that can enter the official shell. */
export const NO_OFFICIAL_PLAYABLE = 'NO_OFFICIAL_PLAYABLE';
export const NO_OFFICIAL_PLAYABLE_NEXT_STEP =
  '这一天记下的歌，还没有能在干净壳里播放的。可以先看记录，或把已有文件放到 After Hours。';

/**
 * After Hours practice desk not ready (cold start / unreachable).
 * Iris: plain on-canvas copy beside the entry — no process or engine jargon.
 */
export const PRACTICE_DESK_NOT_READY_NEXT_STEP =
  '练习台还没准备好，请再试一次。';
export const PRACTICE_DESK_RETRY_LABEL = '重试';

export class ApiRequestError extends Error {
  code: string;
  status: number;
  recoveryAction?: string;

  constructor(status: number, error: Partial<ApiError> & { message: string }) {
    super(error.message);
    this.name = 'ApiRequestError';
    this.status = status;
    this.code = error.code || 'REQUEST_FAILED';
    this.recoveryAction = error.recoveryAction;
  }

  isStreamRejected(): boolean {
    return this.code === STREAM_NOT_ALLOWED_IN_FILE_ENGINE;
  }
}

export type HttpMethod = 'GET' | 'POST' | 'DELETE';

async function parseJson(response: Response): Promise<unknown> {
  const text = await response.text();
  if (!text) return null;
  try {
    return JSON.parse(text);
  } catch {
    throw new ApiRequestError(response.status, {
      code: 'INVALID_JSON',
      message: '模块返回了无法解析的响应',
    });
  }
}

/** Unwrap aloud-core `{ success, data, error }` envelopes. */
export function unwrapCore<T>(body: unknown, status: number): T {
  if (!body || typeof body !== 'object') {
    throw new ApiRequestError(status, { code: 'EMPTY', message: 'aloud-core 无响应' });
  }
  const envelope = body as {
    success?: boolean;
    data?: T;
    error?: { code?: string; message?: string; recoveryHint?: string };
  };
  if (envelope.success === false || envelope.error) {
    throw new ApiRequestError(status, {
      code: envelope.error?.code || 'CORE_ERROR',
      message: envelope.error?.message || 'aloud-core 请求失败',
      recoveryAction: envelope.error?.recoveryHint,
    });
  }
  return envelope.data as T;
}

/** Unwrap file-engine / listen `{ ok, data?, ... }` envelopes. */
export function unwrapOk<T extends Record<string, unknown>>(
  body: unknown,
  status: number,
  moduleName: string
): T {
  if (!body || typeof body !== 'object') {
    throw new ApiRequestError(status, {
      code: 'EMPTY',
      message: `${moduleName} 无响应`,
    });
  }
  const envelope = body as {
    ok?: boolean;
    data?: unknown;
    error?: string | { code?: string; message?: string };
    code?: string;
    reason?: string;
  };
  if (envelope.ok === false) {
    const err = envelope.error;
    const message =
      typeof err === 'string'
        ? err
        : err?.message || envelope.reason || `${moduleName} 请求失败`;
    throw new ApiRequestError(status, {
      code:
        (typeof err === 'object' && err?.code) ||
        envelope.code ||
        'MODULE_ERROR',
      message,
    });
  }
  if ('data' in envelope && envelope.data !== undefined) {
    return envelope.data as T;
  }
  const rest = { ...envelope };
  delete rest.ok;
  return rest as T;
}

export async function requestJson(
  base: string,
  path: string,
  init?: {
    method?: HttpMethod;
    body?: unknown;
    signal?: AbortSignal;
  }
): Promise<{ status: number; body: unknown }> {
  const method = init?.method || 'GET';
  const headers: Record<string, string> = { Accept: 'application/json' };
  let body: string | undefined;
  if (init?.body !== undefined) {
    headers['Content-Type'] = 'application/json';
    body = JSON.stringify(init.body);
  }

  let response: Response;
  try {
    response = await fetch(`${base}${path}`, {
      method,
      headers,
      body,
      signal: init?.signal,
    });
  } catch (error) {
    throw new ApiRequestError(0, {
      code: 'UNREACHABLE',
      message:
        error instanceof Error
          ? error.message
          : '模块不可达。确认本机服务已启动。',
      recoveryAction: 'start-module',
    });
  }

  const parsed = await parseJson(response);
  if (!response.ok) {
    if (parsed && typeof parsed === 'object') {
      const envelope = parsed as {
        success?: boolean;
        ok?: boolean;
        error?: string | { code?: string; message?: string };
        code?: string;
        reason?: string;
        message?: string;
      };
      const err = envelope.error;
      const message =
        typeof err === 'string'
          ? err
          : err?.message ||
            envelope.reason ||
            envelope.message ||
            `HTTP ${response.status}`;
      throw new ApiRequestError(response.status, {
        code:
          (typeof err === 'object' && err?.code) ||
          envelope.code ||
          `HTTP_${response.status}`,
        message,
      });
    }
    throw new ApiRequestError(response.status, {
      code: `HTTP_${response.status}`,
      message: `HTTP ${response.status}`,
    });
  }

  return { status: response.status, body: parsed };
}

export async function coreGet<T>(base: string, path: string): Promise<T> {
  const { status, body } = await requestJson(base, path);
  return unwrapCore<T>(body, status);
}

export async function corePost<T>(
  base: string,
  path: string,
  payload?: unknown
): Promise<T> {
  const { status, body } = await requestJson(base, path, {
    method: 'POST',
    body: payload ?? {},
  });
  return unwrapCore<T>(body, status);
}

export async function coreDelete<T = unknown>(
  base: string,
  path: string
): Promise<T> {
  const { status, body } = await requestJson(base, path, { method: 'DELETE' });
  return unwrapCore<T>(body, status);
}

export async function moduleGet<T extends Record<string, unknown>>(
  base: string,
  path: string,
  moduleName: string
): Promise<T> {
  const { status, body } = await requestJson(base, path);
  return unwrapOk<T>(body, status, moduleName);
}

export async function modulePost<T extends Record<string, unknown>>(
  base: string,
  path: string,
  moduleName: string,
  payload?: unknown
): Promise<T> {
  const { status, body } = await requestJson(base, path, {
    method: 'POST',
    body: payload ?? {},
  });
  return unwrapOk<T>(body, status, moduleName);
}
