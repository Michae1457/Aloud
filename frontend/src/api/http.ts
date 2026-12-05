import type { ApiError } from '@/types';
import type { AuthStatusDto, AuthUserDto } from './contracts';

export const STREAM_NOT_ALLOWED_IN_FILE_ENGINE = 'STREAM_NOT_ALLOWED_IN_FILE_ENGINE';

/** On-canvas next step when the file engine rejects a stream payload. */
export const STREAM_REJECTED_NEXT_STEP =
  '文件引擎只接受你自己的本地或已挂载文件，不接收流媒体。请添加用户拥有的文件后再上盘。';

/** Hayden: catalog search still depends on a user console check — typed gap. */
export const CATALOG_SEARCH_PENDING = 'CATALOG_SEARCH_PENDING';
export const CATALOG_SEARCH_NEXT_STEP =
  '官方曲库搜索仍待控制台核对，前端不硬接 /v1/catalog/search。本地文件库仍可从 After Hours 添加。';

/** Nolan: official-import waits on catalog confirmation — typed gap, do not call. */
export const OFFICIAL_IMPORT_PENDING = 'OFFICIAL_IMPORT_PENDING';
export const OFFICIAL_IMPORT_NEXT_STEP =
  '官方听歌记录导入仍待目录确认。前端不硬接 POST /v1/listen/official-import；本机账本与 Time Machine 仍可用。';

/** Official play refused while the file layer is active. Two layers must not stack. */
export const LAYER_CONFLICT = 'LAYER_CONFLICT';
export const LAYER_CONFLICT_NEXT_STEP =
  '文件层正在播放。先停掉 After Hours，再在干净壳里听。';

/**
 * Official target not ready (login, credentials, keychain, or the official player).
 * One on-canvas line plus the next step — no dialog, no process names.
 */
export const OFFICIAL_PLAYBACK_NOT_READY = 'PLAYBACK_HANDOFF_TARGET_NOT_READY';
export const OFFICIAL_PLAYBACK_NOT_READY_NEXT_STEP = '干净壳还没准备好。请再试一次。';

/** Auth is missing or no longer valid. The bar offers 「重新登录」, not a dialog. */
export const LOGIN_EXPIRED_NOTICE = '登录已失效，重新登录后再用干净壳。';

/**
 * Official-catalog track is visible but not playable.
 * Never show `unavailableReason` or the English backend sentence.
 */
export const OFFICIAL_TRACK_UNPLAYABLE_NOTICE = '这首在官方曲库里暂时不能播放。';

/** Exact quota sentence from the engineering plan. Further official requests stop. */
export const QUOTA_EXCEEDED_NOTICE = '额度用完，稍后再试，或改听已导入的文件。';

export const OFFICIAL_ORIGINAL_ID_NEXT_STEP =
  '这首还没有官方曲目编号，暂时不能在干净壳播放。';

const NOT_READY_CODES = new Set([
  'PLAYBACK_HANDOFF_TARGET_NOT_READY',
  'PLAYBACK_SERVICE_UNAVAILABLE',
  'PLAYBACK_MPV_FAILED',
  'LAYER_OFFICIAL_ENGINE_UNAVAILABLE',
]);

const REL_LOGIN_CODES = new Set([
  'UNAUTHENTICATED',
  'AUTH_SESSION_EXPIRED',
  'AUTH_NOT_LOGGED_IN',
  'AUTH_CREDENTIALS_MISSING',
  'AUTH_CREDENTIALS_INVALID',
  'AUTH_KEYCHAIN_UNAVAILABLE',
  'AUTH_REFRESH_FAILED',
]);

/** Map aloud-core error codes onto the HTTP status the API actually uses. */
export function statusForErrorCode(code: string | undefined): number | undefined {
  switch (code) {
    case 'LAYER_CONFLICT':
    case 'PLAYBACK_HANDOFF_IN_PROGRESS':
      return 409;
    case 'PLAYBACK_HANDOFF_TARGET_NOT_READY':
    case 'PLAYBACK_SERVICE_UNAVAILABLE':
    case 'PLAYBACK_MPV_FAILED':
    case 'LAYER_OFFICIAL_ENGINE_UNAVAILABLE':
    case 'LAYER_FILE_ENGINE_UNAVAILABLE':
    case 'PLAYBACK_HANDOFF_NO_LOCAL_FILE':
      return 503;
    case 'PLAYBACK_NO_SESSION':
      return 404;
    case 'PLAYBACK_SEEK_UNSUPPORTED':
      return 501;
    case 'QUOTA_EXCEEDED':
      return 403;
    case 'UNAUTHENTICATED':
    case 'AUTH_NOT_LOGGED_IN':
    case 'AUTH_CREDENTIALS_MISSING':
    case 'AUTH_CREDENTIALS_INVALID':
    case 'AUTH_KEYCHAIN_UNAVAILABLE':
    case 'AUTH_SESSION_EXPIRED':
    case 'AUTH_REFRESH_FAILED':
      return 401;
    default:
      return undefined;
  }
}

/**
 * Status for a core envelope when the transport dropped the HTTP code
 * (desktop IPC returns the JSON body either way).
 */
export function coreEnvelopeStatus(body: unknown, fallback = 200): number {
  if (!body || typeof body !== 'object') return fallback;
  const envelope = body as {
    success?: boolean;
    error?: { code?: string };
  };
  if (envelope.success === false || envelope.error) {
    return (
      statusForErrorCode(envelope.error?.code) ??
      (fallback >= 400 ? fallback : 409)
    );
  }
  return fallback;
}

export type OfficialShellFeedback = {
  message: string;
  /** Opens Settings official login. Not a dialog. */
  action?: 'relogin';
};

function isQuotaFailure(code: string, message: string): boolean {
  const blob = `${code}\n${message}`;
  const lower = blob.toLowerCase();
  return (
    code === 'QUOTA_EXCEEDED' ||
    blob.includes('QUOTA_EXCEEDED') ||
    message.includes('请求总量超限') ||
    message.includes(QUOTA_EXCEEDED_NOTICE) ||
    lower.includes('quota exceeded')
  );
}

function needsRelogin(code: string, message: string): boolean {
  if (REL_LOGIN_CODES.has(code)) return true;
  const blob = `${code}\n${message}`;
  for (const authCode of REL_LOGIN_CODES) {
    if (blob.includes(authCode)) return true;
  }
  return /session expired/i.test(message) || message.includes(LOGIN_EXPIRED_NOTICE);
}

/**
 * One-line player-bar copy for official shell failures.
 * Returns null when the error is not one of the official-playback cases.
 */
export function officialShellFeedback(error: unknown): OfficialShellFeedback | null {
  if (!(error instanceof ApiRequestError)) return null;
  const blob = `${error.code}\n${error.message}`;
  if (error.code === LAYER_CONFLICT || blob.includes('LAYER_CONFLICT')) {
    return { message: LAYER_CONFLICT_NEXT_STEP };
  }
  if (isQuotaFailure(error.code, error.message)) {
    return { message: QUOTA_EXCEEDED_NOTICE };
  }
  if (blob.includes('originalId is required')) {
    return { message: OFFICIAL_ORIGINAL_ID_NEXT_STEP };
  }
  if (needsRelogin(error.code, error.message)) {
    return { message: LOGIN_EXPIRED_NOTICE, action: 'relogin' };
  }
  if (
    error.code === 'PLAYBACK_TRACK_UNAVAILABLE' ||
    /track is not (?:visible\/)?playable on the official catalog/i.test(error.message)
  ) {
    return { message: OFFICIAL_TRACK_UNPLAYABLE_NOTICE };
  }
  if (
    error.status === 503 ||
    NOT_READY_CODES.has(error.code) ||
    [...NOT_READY_CODES].some((code) => blob.includes(code))
  ) {
    return { message: OFFICIAL_PLAYBACK_NOT_READY_NEXT_STEP };
  }
  return null;
}

export function officialShellNotice(error: unknown): string | null {
  return officialShellFeedback(error)?.message ?? null;
}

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

export const AUTH_STATUS_UNAVAILABLE = '无法读取官方登录状态';
export const AUTH_LOGIN_UNAVAILABLE = '无法开始官方登录，请再试一次。';
export const AUTH_CREDENTIALS_MISSING_NOTICE = '官方凭证未配置，无法开始登录。';
/** Keychain denied / timed out — distinct from empty slots. */
export const AUTH_KEYCHAIN_UNAVAILABLE_NOTICE =
  '本机钥匙串不可用（可能未授权或超时）。请在系统提示中允许 Aloud 访问钥匙串，然后点「重新检测」。';
export const AUTH_CREDENTIALS_SAVED_NOTICE = '官方凭证已写入本机钥匙串。';
export const AUTH_CREDENTIALS_SAVE_FAILED = '无法写入本机钥匙串，请再试一次。';
export const AUTH_QR_LOAD_FAILED = '二维码没有加载出来，请再试一次。';
/** Packaged shell could not reach the in-process aloud-core listener. */
export const AUTH_CORE_NOT_RUNNING = '本机核心未启动';

/** WebKit's message when it refuses the request. Not an official-login result. */
const BROWSER_TRANSPORT =
  /^(load failed|failed to fetch|networkerror when attempting to fetch resource|networkerror|network error)$/i;

export function friendlyTransportMessage(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed || BROWSER_TRANSPORT.test(trimmed)) {
    return '模块不可达。确认本机服务已启动。';
  }
  return trimmed;
}

/**
 * Settings copy for the scan-login entry.
 * A transport failure uses `fallback`. A real `/v1` error message is kept.
 */
export function officialAuthErrorMessage(error: unknown, fallback: string): string {
  if (!(error instanceof ApiRequestError)) {
    if (error instanceof Error) {
      const friendly = friendlyTransportMessage(error.message);
      if (friendly !== error.message.trim()) return fallback;
      return error.message || fallback;
    }
    return fallback;
  }
  if (error.code === 'AUTH_KEYCHAIN_UNAVAILABLE') {
    return AUTH_KEYCHAIN_UNAVAILABLE_NOTICE;
  }
  if (
    error.code === 'AUTH_CREDENTIALS_MISSING' ||
    error.code === 'AUTH_CREDENTIALS_INVALID'
  ) {
    return AUTH_CREDENTIALS_MISSING_NOTICE;
  }
  if (
    error.code === 'UNREACHABLE' ||
    error.code === 'AUTH_STATUS_UNMAPPED' ||
    error.status === 0
  ) {
    return fallback;
  }
  const friendly = friendlyTransportMessage(error.message);
  if (friendly !== error.message.trim()) return fallback;
  return error.message || fallback;
}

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

function asRecord(value: unknown): Record<string, unknown> | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  return value as Record<string, unknown>;
}

function boolField(value: unknown): boolean | undefined {
  return typeof value === 'boolean' ? value : undefined;
}

/**
 * Map GET /v1/auth/status `data`.
 * A body that is not that status throws, so the settings row does not stay on 「状态未知」.
 */
export function mapAuthStatus(data: unknown): AuthStatusDto {
  const row = asRecord(data);
  if (!row) {
    throw new ApiRequestError(502, {
      code: 'AUTH_STATUS_UNMAPPED',
      message: AUTH_STATUS_UNAVAILABLE,
    });
  }
  const nested = asRecord(row.data);
  const source =
    row.loggedIn !== undefined ||
    row.logged_in !== undefined ||
    row.credentialsConfigured !== undefined ||
    row.credentials_configured !== undefined ||
    row.user !== undefined
      ? row
      : (nested ?? row);

  const loggedIn = boolField(
    source.loggedIn ?? source.logged_in ?? source.authenticated
  );
  const credentialsConfigured = boolField(
    source.credentialsConfigured ?? source.credentials_configured
  );
  const keychainRaw =
    source.keychainState ?? source.keychain_state ?? source.keychainProbe;
  const keychainState =
    keychainRaw === 'ready' ||
    keychainRaw === 'empty' ||
    keychainRaw === 'unavailable'
      ? keychainRaw
      : credentialsConfigured === true
        ? ('ready' as const)
        : credentialsConfigured === false
          ? ('empty' as const)
          : undefined;
  const userRecord = asRecord(source.user);
  if (
    loggedIn === undefined &&
    credentialsConfigured === undefined &&
    keychainState === undefined &&
    !userRecord
  ) {
    throw new ApiRequestError(502, {
      code: 'AUTH_STATUS_UNMAPPED',
      message: AUTH_STATUS_UNAVAILABLE,
    });
  }

  const user: AuthUserDto | null = userRecord
    ? {
        userId: Number(userRecord.userId ?? userRecord.user_id ?? 0) || 0,
        nickname:
          typeof userRecord.nickname === 'string' ? userRecord.nickname : '',
        avatarUrl:
          typeof userRecord.avatarUrl === 'string'
            ? userRecord.avatarUrl
            : typeof userRecord.avatar_url === 'string'
              ? userRecord.avatar_url
              : null,
        vipType: Number(userRecord.vipType ?? userRecord.vip_type ?? 0) || 0,
      }
    : null;

  return {
    loggedIn: loggedIn ?? Boolean(user),
    credentialsConfigured:
      credentialsConfigured ??
      (keychainState === 'ready'
        ? true
        : keychainState
          ? false
          : undefined),
    keychainState,
    user,
    expiresAt:
      typeof source.expiresAt === 'string'
        ? source.expiresAt
        : typeof source.expires_at === 'string'
          ? source.expires_at
          : null,
    nickname: typeof source.nickname === 'string' ? source.nickname : undefined,
    displayName:
      typeof source.displayName === 'string' ? source.displayName : undefined,
  };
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
    const code = envelope.error?.code || 'CORE_ERROR';
    const mapped = statusForErrorCode(code);
    throw new ApiRequestError(status >= 400 ? status : mapped ?? status, {
      code,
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
      message: friendlyTransportMessage(
        error instanceof Error ? error.message : ''
      ),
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
