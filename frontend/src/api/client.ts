import type {
  TrackVersion,
  QueueItem,
  PlaybackState,
  TrackStructure,
  DayHistory,
  DeckState,
  MixerState,
  PartnerTrack,
  SearchResult,
  WaveformData,
  BeatGridData,
  EngineState,
  Track,
} from '@/types';
import type { ApiBases } from './config';
import {
  STATIC_TEACH_SECTIONS,
  loopbackHostnameForWebview,
  resolveApiBases,
  websocketUrl,
} from './config';
import {
  ApiRequestError,
  LAYER_CONFLICT,
  LAYER_CONFLICT_NEXT_STEP,
  NO_OFFICIAL_PLAYABLE,
  NO_OFFICIAL_PLAYABLE_NEXT_STEP,
  OFFICIAL_IMPORT_NEXT_STEP,
  OFFICIAL_IMPORT_PENDING,
  OFFICIAL_PLAYBACK_NOT_READY,
  OFFICIAL_PLAYBACK_NOT_READY_NEXT_STEP,
  QUOTA_EXCEEDED_NOTICE,
  STREAM_NOT_ALLOWED_IN_FILE_ENGINE,
  STREAM_REJECTED_NEXT_STEP,
  coreDelete,
  coreEnvelopeStatus,
  coreGet,
  corePost,
  mapAuthStatus,
  moduleGet,
  modulePost,
  officialShellNotice,
  requestJson,
  unwrapCore,
  unwrapOk,
} from './http';
import {
  invokeHandoffToFile,
  invokeHandoffToOfficial,
  invokeOfficialPlayer,
  invokePlaybackLayer,
  invokePickFiles,
  isTauriShell,
  resolveFileEngineUrl,
} from './tauri';
import {
  assetToTrack,
  emptyDeck,
  emptyMixer,
  emptyPlaybackState,
  mapCatalogSearch,
  mapDayDetail,
  mapFileDeck,
  mapFileEngineState,
  mapFileMixer,
  mapFilePartner,
  mapListenVersion,
  mapMonthDays,
  mapOfficialPlayerState,
  mapQueueState,
  msToSeconds,
  secondsToMs,
} from './mappers';
import type {
  AssetListDto,
  AuthStatusDto,
  CredentialsConfigResponseDto,
  CatalogSearchResponseDto,
  DailyRecommendResponseDto,
  FileEngineStateDto,
  FilePartnerDto,
  ListenDayDetailDto,
  ListenMonthDaysDto,
  ListenMonthsDto,
  ListenPlayTasteDto,
  ListenRecordingDto,
  ListenRelationshipDto,
  ListenScrobbleEvent,
  ListenStatsDto,
  ListenYearsDto,
  LoginStartResponseDto,
  LoginStateDto,
  LoginWaitResponseDto,
  OfficialPlayerStateDto,
  OfficialTrackDto,
  ParallelLivesDto,
  PlaybackLayerStateDto,
  PlaylistListResponseDto,
  PlaylistTracksResponseDto,
  QueueStateDto,
  ResolvedSourceDto,
  TrackLyricsResponseDto,
} from './contracts';
import { MultiplexWs } from './ws';

export interface AloudApiClient {
  player: PlayerApi;
  queue: QueueApi;
  search: SearchApi;
  library: LibraryApi;
  auth: AuthApi;
  playback: PlaybackLayerApi;
  timeMachine: TimeMachineApi;
  parallelLives: ParallelLivesApi;
  listen: ListenLedgerApi;
  fileEngine: FileEngineApi;
  structure: StructureApi;
  readiness: ReadinessApi;
}

export interface PlayerApi {
  getState(): Promise<PlaybackState>;
  play(): Promise<void>;
  pause(): Promise<void>;
  stop(): Promise<void>;
  seek(position: number): Promise<void>;
  next(): Promise<void>;
  previous(): Promise<void>;
  setVolume(volume: number): Promise<void>;
  /**
   * POST /v1/official-player/play.
   * Pass originalId when the caller already has it (queue, state, play-taste).
   */
  playTrack(trackId: string, originalId?: number | string | null): Promise<void>;
  subscribeState(callback: (state: PlaybackState) => void): () => void;
}

export interface QueueApi {
  getQueue(): Promise<QueueItem[]>;
  addToQueue(trackId: string): Promise<void>;
  removeFromQueue(queueItemId: string): Promise<void>;
  clearQueue(): Promise<void>;
  reorderQueue(itemIds: string[]): Promise<void>;
  replaceQueue(trackIds: string[]): Promise<void>;
  subscribeQueue(callback: (queue: QueueItem[]) => void): () => void;
}

export interface SearchApi {
  search(query: string, limit?: number): Promise<SearchResult>;
  /** GET /v1/catalog/playlists — created + collected (auth required). */
  listPlaylists(): Promise<PlaylistListResponseDto>;
  /** GET /v1/catalog/playlists/:id */
  getPlaylistTracks(playlistId: string): Promise<PlaylistTracksResponseDto>;
  /** GET /v1/catalog/daily-recommend */
  dailyRecommend(): Promise<DailyRecommendResponseDto>;
  /** GET /v1/catalog/tracks/:officialId/lyrics */
  getLyrics(officialId: string): Promise<TrackLyricsResponseDto>;
}

export interface LibraryApi {
  listAssets(): Promise<Track[]>;
  resolveSource(trackId: string): Promise<ResolvedSourceDto>;
  importFiles(pathTokens: string[]): Promise<void>;
  importFolder(pathToken: string): Promise<void>;
  confirmMatch(matchId: string, confirm: boolean): Promise<void>;
  pickAndImportFiles(): Promise<string[]>;
}

export interface AuthApi {
  /** GET /v1/auth/status. Throws when the status cannot be read or mapped. */
  getStatus(): Promise<AuthStatusDto>;
  /** POST /v1/auth/login/start — returns QR / link from official login. */
  startLogin(): Promise<LoginStateDto>;
  /** GET /v1/auth/login/wait — poll until success / expiry / cancel. */
  waitLogin(): Promise<LoginStateDto>;
  /** POST /v1/auth/logout */
  logout(): Promise<void>;
  /**
   * POST /v1/auth/credentials — localhost-only paste-once into OS keychain.
   * Values are not returned and must not be logged by callers.
   */
  configureCredentials(
    appId: string,
    privateKey: string
  ): Promise<import('./contracts').CredentialsConfigResponseDto>;
  /** POST /v1/auth/credentials/probe — re-probe keychain after Allow. */
  probeCredentials(): Promise<
    import('./contracts').CredentialsConfigResponseDto
  >;
  /** Subscribe to core WS `auth.status` (optional live refresh). */
  subscribeStatus(callback: (status: AuthStatusDto) => void): () => void;
}

export interface PlaybackLayerApi {
  getLayer(): Promise<PlaybackLayerStateDto>;
  handoffToFile(assetId: string, resumePositionMs?: number): Promise<void>;
  handoffToOfficial(trackId: string, resumePositionMs?: number): Promise<void>;
  subscribeLayer(
    callback: (layer: PlaybackLayerStateDto) => void
  ): () => void;
  subscribeEngineSwitching(
    callback: (hint: string | null, switching: boolean) => void
  ): () => void;
}

export interface TimeMachineApi {
  /** GET /v1/listen/time-machine/years */
  getYears(): Promise<number[]>;
  /** GET /v1/listen/time-machine/months?year= */
  getMonths(
    year: number
  ): Promise<Array<{ month: number; hasRecords: boolean }>>;
  /** GET /v1/listen/time-machine/days?year=&month= */
  getHistory(year: number, month: number): Promise<DayHistory[]>;
  /** GET /v1/listen/time-machine/days/{date} */
  getDayDetail(date: string): Promise<DayHistory>;
  /**
   * POST /v1/listen/time-machine/days/{date}/play-taste
   * 409 NO_OFFICIAL_PLAYABLE → canPlay false + on-canvas next-step (no modal).
   */
  playTaste(date: string): Promise<{
    queue: QueueItem[];
    canPlay: boolean;
    reason?: string;
    code?: string;
  }>;
  /** GET /v1/listen/time-machine/works/{workId}/relationship */
  getRelationship(
    workId: string,
    asOf?: string
  ): Promise<ListenRelationshipDto | null>;
}

export type ParallelLivesQuery = {
  recordingId?: string;
  workId?: string;
};

export interface ParallelLivesApi {
  /**
   * GET /v1/listen/parallel-lives?recordingId= or ?workId=
   * Optional layer, deckA, deckB. No official-import / catalog search.
   */
  getVersions(
    query: string | ParallelLivesQuery,
    opts?: { layer?: 'official' | 'file'; deckA?: string; deckB?: string }
  ): Promise<TrackVersion[]>;
  switchToVersion(versionId: string): Promise<void>;
  previewVersion(versionId: string): Promise<void>;
  loadVersionToDeck(versionId: string, deck: 'A' | 'B'): Promise<void>;
  /** GET /v1/listen/stats?workId= or ?fileId= */
  getStats(query: {
    workId?: string;
    fileId?: string;
  }): Promise<ListenStatsDto>;
}

/** Nolan ledger helpers: scrobble + typed gap for official-import. */
export interface ListenLedgerApi {
  /** POST /v1/listen/events/scrobble — failure must not interrupt playback. */
  scrobble(
    events: ListenScrobbleEvent | ListenScrobbleEvent[]
  ): Promise<void>;
  /**
   * Do NOT call POST /v1/listen/official-import (catalog confirmation pending).
   * Typed gap — throws OFFICIAL_IMPORT_PENDING.
   */
  officialImport(_payload?: unknown): Promise<void>;
}

export interface FileEngineApi {
  getEngineState(): Promise<EngineState>;
  getRawEngineState(): Promise<FileEngineStateDto | null>;
  switchEngine(engine: 'official' | 'file'): Promise<void>;
  getDeckState(deck: 'A' | 'B'): Promise<DeckState>;
  getMixerState(): Promise<MixerState>;
  loadToDeck(deck: 'A' | 'B', fileId: string, overwrite?: boolean): Promise<void>;
  unloadDeck(deck: 'A' | 'B'): Promise<void>;
  playDeck(deck: 'A' | 'B'): Promise<void>;
  pauseDeck(deck: 'A' | 'B'): Promise<void>;
  seekDeck(deck: 'A' | 'B', position: number): Promise<void>;
  setPitch(deck: 'A' | 'B', pitch: number): Promise<void>;
  setDeckVolume(deck: 'A' | 'B', volume: number): Promise<void>;
  setEq(deck: 'A' | 'B', band: 'high' | 'mid' | 'low', value: number): Promise<void>;
  setFilter(deck: 'A' | 'B', value: number): Promise<void>;
  setCue(deck: 'A' | 'B', cueId: number, position: number): Promise<void>;
  triggerCue(deck: 'A' | 'B', cueId: number): Promise<void>;
  setCrossfader(value: number): Promise<void>;
  setMasterVolume(value: number): Promise<void>;
  setCueVolume(value: number): Promise<void>;
  setCueMix(value: number): Promise<void>;
  setSync(deck: 'A' | 'B', enabled: boolean): Promise<void>;
  nudge(deck: 'A' | 'B', direction: 'forward' | 'backward'): Promise<void>;
  jog(deck: 'A' | 'B', displacementMs: number, scratch?: boolean): Promise<void>;
  createSession(fileIds?: string[]): Promise<void>;
  getCurrentSession(): Promise<FileEngineStateDto | null>;
  preserveSession(): Promise<void>;
  resumeSession(): Promise<void>;
  getPartners(fileId: string): Promise<PartnerTrack[]>;
  subscribeDeckState(deck: 'A' | 'B', callback: (state: DeckState) => void): () => void;
  subscribeMixerState(callback: (state: MixerState) => void): () => void;
  subscribeEngineState(callback: (state: EngineState) => void): () => void;
}

export interface StructureApi {
  getStructure(trackId: string): Promise<TrackStructure | null>;
  getPartners(trackId: string): Promise<PartnerTrack[]>;
  getWaveform(trackId: string): Promise<WaveformData | null>;
  getBeatGrid(trackId: string): Promise<BeatGridData | null>;
  confirmFileMatch(trackId: string, filePath: string): Promise<void>;
}

export interface ReadinessApi {
  coreReachable(): Promise<boolean>;
  listenReachable(): Promise<boolean>;
  fileEngineReachable(): Promise<boolean>;
}

type ControlOp = Record<string, unknown>;

async function invokeTauri<T>(command: string, args?: Record<string, unknown>): Promise<T | null> {
  if (typeof window === 'undefined') return null;
  const internals = (window as unknown as {
    __TAURI_INTERNALS__?: {
      invoke?: (cmd: string, args?: Record<string, unknown>) => Promise<T>;
    };
  }).__TAURI_INTERNALS__;
  if (!internals?.invoke) return null;
  try {
    return await internals.invoke(command, args);
  } catch {
    return null;
  }
}

export async function createApiClient(
  bases?: ApiBases
): Promise<AloudApiClient> {
  const resolved = bases ?? (await resolveApiBases());
  const core = resolved.core;
  const listen = resolved.listen;
  let engine = resolved.fileEngine;

  // Wesley confirmed: two different sockets — do not collapse.
  // Hayden official-shell events → core root WS /ws
  // Wesley After Hours waveforms / engine.state → file-engine /v1/ws
  const coreWs = new MultiplexWs(resolved.coreWs, { role: 'core' });
  let officialQuotaStopped = false;
  coreWs.on('quota.status', (payload) => {
    if (!payload || typeof payload !== 'object') return;
    const exceeded = (payload as { exceeded?: boolean }).exceeded;
    if (exceeded === true) officialQuotaStopped = true;
    if (exceeded === false) officialQuotaStopped = false;
  });
  const engineWs = new MultiplexWs(resolved.fileEngineWs, {
    role: 'file-engine',
  });

  let engineAligned = false;
  let alignTask: Promise<void> | null = null;

  async function alignFileEngineAddress(): Promise<void> {
    if (!isTauriShell() || engineAligned) return;
    if (alignTask) {
      await alignTask;
      return;
    }
    alignTask = (async () => {
      const next = await resolveFileEngineUrl();
      const normalized = (next ?? loopbackHostnameForWebview(engine)).replace(
        /\/$/,
        ''
      );
      if (normalized && normalized !== engine) {
        engine = normalized;
        engineWs.retarget(websocketUrl(engine, '/v1/ws'));
      }
      if (next) engineAligned = true;
    })();
    try {
      await alignTask;
    } finally {
      alignTask = null;
    }
  }

  let lastPlayerState: OfficialPlayerStateDto | null = null;
  let lastEngineState: FileEngineStateDto | null = null;
  let lastSessionId: string | null = null;

  const trackCache = new Map<string, OfficialTrackDto>();
  const originalIds = new Map<string, number>();
  const playerStateListeners = new Set<(state: PlaybackState) => void>();
  let playerSubscribers = 0;
  let playerPollTimer: ReturnType<typeof setTimeout> | null = null;
  let playerStateEpoch = 0;

  /**
   * Assigned after `playback` exists. Official play must not start while the
   * file layer is the active core layer (or while the file engine is still
   * the sounding layer and core has not switched to official).
   */
  let fileLayerIsActive: () => Promise<boolean> = async () => false;

  async function fetchOfficialTrack(trackId: string): Promise<OfficialTrackDto | null> {
    if (trackCache.has(trackId)) return trackCache.get(trackId)!;
    try {
      const track = await officialCoreGet<OfficialTrackDto>(
        `/v1/catalog/track/${encodeURIComponent(trackId)}`
      );
      trackCache.set(trackId, track);
      return track;
    } catch {
      return null;
    }
  }

  function coerceOriginalId(value: unknown): number | undefined {
    if (typeof value === 'number' && Number.isFinite(value) && value !== 0) {
      return Math.trunc(value);
    }
    if (typeof value === 'string' && /^-?\d+$/.test(value.trim())) {
      const parsed = Number(value.trim());
      if (parsed !== 0) return parsed;
    }
    return undefined;
  }

  function rememberOriginalId(trackId: string, originalId: number | undefined) {
    if (!trackId || originalId === undefined) return;
    originalIds.set(trackId, originalId);
    const existing = trackCache.get(trackId);
    if (existing && !existing.id.originalId) {
      trackCache.set(trackId, {
        ...existing,
        id: { ...existing.id, originalId },
      });
    }
  }

  /** Build /v1/official-player/play body; include originalId when the client already has it. */
  function officialPlayBody(
    trackId: string,
    hinted?: number | string | null
  ): Record<string, unknown> {
    const fromState =
      lastPlayerState?.currentTrack?.id.encryptedId === trackId
        ? lastPlayerState.currentTrack.id.originalId
        : undefined;
    const originalId =
      coerceOriginalId(hinted) ||
      originalIds.get(trackId) ||
      coerceOriginalId(trackCache.get(trackId)?.id.originalId) ||
      coerceOriginalId(fromState);
    if (originalId) {
      rememberOriginalId(trackId, originalId);
      return { trackId, originalId };
    }
    return { trackId };
  }

  function cacheOfficialTrack(track: OfficialTrackDto | undefined) {
    const encryptedId = track?.id?.encryptedId;
    if (!track || !encryptedId) return;
    trackCache.set(encryptedId, track);
  }

  function emitPlayerState(dto: OfficialPlayerStateDto): PlaybackState {
    cacheOfficialTrack(dto.currentTrack);
    lastPlayerState = dto;
    const mapped = mapOfficialPlayerState(dto);
    playerStateListeners.forEach((listener) => listener(mapped));
    return mapped;
  }

  function stopPlayerPoll() {
    if (playerPollTimer) clearTimeout(playerPollTimer);
    playerPollTimer = null;
  }

  function quotaStoppedError(): ApiRequestError {
    return new ApiRequestError(403, {
      code: 'QUOTA_EXCEEDED',
      message: QUOTA_EXCEEDED_NOTICE,
    });
  }

  function noteQuota(error: unknown): void {
    if (!(error instanceof ApiRequestError)) return;
    const blob = `${error.code}\n${error.message}`;
    if (
      error.code === 'QUOTA_EXCEEDED' ||
      blob.includes('QUOTA_EXCEEDED') ||
      blob.includes('请求总量超限') ||
      error.message.includes(QUOTA_EXCEEDED_NOTICE) ||
      blob.toLowerCase().includes('quota exceeded')
    ) {
      officialQuotaStopped = true;
    }
  }

  function assertOfficialQuotaOpen(): void {
    if (officialQuotaStopped) throw quotaStoppedError();
  }

  async function officialCoreGet<T>(path: string): Promise<T> {
    assertOfficialQuotaOpen();
    try {
      return await coreGet<T>(core, path);
    } catch (error) {
      noteQuota(error);
      if (officialQuotaStopped) throw quotaStoppedError();
      throw error;
    }
  }

  function schedulePlayerPoll() {
    stopPlayerPoll();
    if (officialQuotaStopped || playerSubscribers <= 0) return;
    const mode = lastPlayerState?.state;
    const delay =
      mode === 'playing' || mode === 'buffering'
        ? 1000
        : mode === 'paused'
          ? 3000
          : 0;
    if (!delay) return;
    playerPollTimer = setTimeout(() => {
      void pullPlayerState().finally(() => schedulePlayerPoll());
    }, delay);
  }

  /**
   * GET /v1/official-player/state. Core does not push position ticks, so the
   * shell polls this while a session is playing or paused.
   */
  async function pullPlayerState(): Promise<PlaybackState> {
    const epoch = ++playerStateEpoch;
    const dto = await officialPlayerGet<OfficialPlayerStateDto>('state');
    if (epoch !== playerStateEpoch) {
      return mapOfficialPlayerState(dto);
    }
    return emitPlayerState(dto);
  }

  async function settleOfficialState() {
    try {
      await pullPlayerState();
    } catch {
      // The command already landed; keep the last painted frame.
    }
    schedulePlayerPoll();
  }

  function layerConflictError(): ApiRequestError {
    return new ApiRequestError(409, {
      code: LAYER_CONFLICT,
      message: LAYER_CONFLICT_NEXT_STEP,
      recoveryAction: 'stop-file-layer',
    });
  }

  async function engineControl(op: ControlOp): Promise<FileEngineStateDto | null> {
    try {
      const state = await modulePost<FileEngineStateDto>(
        engine,
        '/v1/engine/control',
        'file-engine',
        op
      );
      lastEngineState = state;
      if (state.sessionId) lastSessionId = state.sessionId;
      return state;
    } catch (error) {
      if (error instanceof ApiRequestError && error.code === 'UNREACHABLE') {
        return null;
      }
      throw error;
    }
  }

  async function refreshEngineState(): Promise<FileEngineStateDto | null> {
    await alignFileEngineAddress();
    try {
      const state = await moduleGet<FileEngineStateDto>(
        engine,
        '/v1/engine/state',
        'file-engine'
      );
      lastEngineState = state;
      if (state.sessionId) lastSessionId = state.sessionId;
      return state;
    } catch {
      return null;
    }
  }

  /**
   * Resolve a playable official encrypted ID from Nolan's listen ledger only.
   * Do not call catalog search / unofficial APIs to invent missing fields.
   */
  async function resolveEncryptedId(recordingId: string): Promise<string | null> {
    try {
      const rec = await moduleGet<ListenRecordingDto>(
        listen,
        `/v1/listen/recordings/${encodeURIComponent(recordingId)}`,
        'listen'
      );
      if (rec.encryptedId) return rec.encryptedId;
    } catch {
      // Typed gap: listen has no recording / no encryptedId yet.
    }
    // Quiet Room track ids from Hayden are already encrypted IDs (32-hex).
    if (recordingId.length === 32 && /^[a-f0-9]+$/i.test(recordingId)) {
      return recordingId;
    }
    return null;
  }

  function assertOwnedFileId(fileId: string): void {
    const trimmed = fileId.trim();
    const looksLikeUrl =
      /^https?:\/\//i.test(trimmed) ||
      trimmed.includes('://') ||
      /\.(mp3|flac|m4a|aac)(\?|$)/i.test(trimmed);
    const looksLikeStreamToken =
      trimmed.startsWith('stream:') ||
      trimmed.startsWith('netease:') ||
      trimmed.startsWith('orpheus:');
    if (!trimmed || looksLikeUrl || looksLikeStreamToken) {
      throw new ApiRequestError(409, {
        code: STREAM_NOT_ALLOWED_IN_FILE_ENGINE,
        message: STREAM_REJECTED_NEXT_STEP,
        recoveryAction: 'add-owned-file',
      });
    }
  }

  /**
   * Prefer desktop IPC. If the shell is absent or the bridge cannot reach
   * core, use HTTP `/v1`. API error envelopes are not retried — IPC returns
   * the same JSON body as HTTP, including 503 and LAYER_CONFLICT.
   */
  async function preferIpc(
    ipc: () => Promise<unknown>,
    http: () => Promise<unknown>
  ): Promise<void> {
    if (isTauriShell()) {
      try {
        const raw = await ipc();
        unwrapCore(raw, coreEnvelopeStatus(raw));
        return;
      } catch (error) {
        if (error instanceof ApiRequestError) throw error;
      }
    }
    await http();
  }

  /**
   * Official-player transport.
   * Play / pause / resume / stop / volume / state, plus catalog-era
   * seek / next / previous / queue replace. Desktop IPC when present, else HTTP.
   */
  async function officialPlayerGet<T>(action: 'state' | 'queue'): Promise<T> {
    assertOfficialQuotaOpen();
    try {
      if (isTauriShell()) {
        try {
          const raw = await invokeOfficialPlayer(action);
          return unwrapCore<T>(raw, coreEnvelopeStatus(raw));
        } catch (error) {
          if (error instanceof ApiRequestError) throw error;
        }
      }
      return await coreGet<T>(
        core,
        action === 'state'
          ? '/v1/official-player/state'
          : '/v1/official-player/queue'
      );
    } catch (error) {
      noteQuota(error);
      if (officialQuotaStopped) throw quotaStoppedError();
      throw error;
    }
  }

  async function officialPlayerPost(
    action:
      | 'play'
      | 'pause'
      | 'resume'
      | 'stop'
      | 'volume'
      | 'seek'
      | 'next'
      | 'previous'
      | 'queue_add'
      | 'queue_clear'
      | 'queue_replace',
    body?: Record<string, unknown>
  ): Promise<void> {
    const path =
      action === 'queue_add'
        ? '/v1/official-player/queue/add'
        : action === 'queue_clear'
          ? '/v1/official-player/queue/clear'
          : action === 'queue_replace'
            ? '/v1/official-player/queue'
            : `/v1/official-player/${action}`;
    assertOfficialQuotaOpen();
    try {
      await preferIpc(
        () => invokeOfficialPlayer(action, body),
        () => corePost(core, path, body ?? {})
      );
    } catch (error) {
      noteQuota(error);
      if (officialQuotaStopped) throw quotaStoppedError();
      throw error;
    }
  }

  async function resolvePracticeSessionId(): Promise<string | null> {
    if (lastSessionId) return lastSessionId;
    try {
      const current = await moduleGet<FileEngineStateDto & { session?: null }>(
        engine,
        '/v1/practice/sessions/current',
        'file-engine'
      );
      if (current.sessionId) {
        lastSessionId = current.sessionId;
        return current.sessionId;
      }
    } catch {
      // fall through to engine state
    }
    const state = await refreshEngineState();
    return state?.sessionId || null;
  }

  async function assertOfficialPlayAllowed(): Promise<void> {
    if (await fileLayerIsActive()) {
      throw layerConflictError();
    }
  }

  const player: PlayerApi = {
    async getState() {
      try {
        return await pullPlayerState();
      } catch {
        return lastPlayerState
          ? mapOfficialPlayerState(lastPlayerState)
          : emptyPlaybackState();
      }
    },
    async play() {
      await assertOfficialPlayAllowed();
      if (lastPlayerState?.state === 'paused') {
        await officialPlayerPost('resume');
        await settleOfficialState();
        return;
      }
      const trackId = lastPlayerState?.currentTrack?.id.encryptedId;
      if (!trackId) return;
      await officialPlayerPost(
        'play',
        officialPlayBody(trackId, lastPlayerState?.currentTrack?.id.originalId)
      );
      await settleOfficialState();
    },
    async pause() {
      await officialPlayerPost('pause');
      await settleOfficialState();
    },
    async stop() {
      await officialPlayerPost('stop');
      await settleOfficialState();
    },
    async seek(position) {
      // Official `ncm-cli seek <seconds>` (listed in `ncm-cli commands`).
      // UI may pass seconds; core expects positionMs.
      const positionMs =
        position > 0 && position < 10_000
          ? Math.max(0, Math.floor(position * 1000))
          : Math.max(0, Math.floor(position));
      await officialPlayerPost('seek', { positionMs });
      await settleOfficialState();
    },
    async next() {
      await officialPlayerPost('next');
      await settleOfficialState();
    },
    async previous() {
      await officialPlayerPost('previous');
      await settleOfficialState();
    },
    async setVolume(volume) {
      if (!Number.isFinite(volume)) return;
      const level = Math.min(1, Math.max(0, volume));
      await officialPlayerPost('volume', { volume: level });
      await settleOfficialState();
    },
    async playTrack(trackId, originalId) {
      if (!trackId) return;
      const cached = trackCache.get(trackId);
      if (cached?.playable === false) {
        throw new ApiRequestError(403, {
          code: 'PLAYBACK_TRACK_UNAVAILABLE',
          message:
            cached.unavailableReason ||
            'Track is not playable on the official catalog',
        });
      }
      await assertOfficialPlayAllowed();
      await officialPlayerPost('play', officialPlayBody(trackId, originalId));
      await settleOfficialState();
    },
    subscribeState(callback) {
      // Commands are request/response. Progress comes from GET /state because
      // core does not broadcast position. WS still applies if a frame arrives.
      playerSubscribers += 1;
      playerStateListeners.add(callback);
      let active = true;
      void pullPlayerState()
        .catch(() => {
          if (active) {
            callback(
              lastPlayerState
                ? mapOfficialPlayerState(lastPlayerState)
                : emptyPlaybackState()
            );
          }
        })
        .finally(() => {
          if (active) schedulePlayerPoll();
        });
      const unsub = coreWs.on('official-player.state', (payload) => {
        if (!active || !payload || typeof payload !== 'object') return;
        emitPlayerState(payload as OfficialPlayerStateDto);
        schedulePlayerPoll();
      });
      return () => {
        active = false;
        playerStateListeners.delete(callback);
        playerSubscribers = Math.max(0, playerSubscribers - 1);
        unsub();
        if (playerSubscribers === 0) stopPlayerPoll();
      };
    },
  };

  const queue: QueueApi = {
    async getQueue() {
      try {
        const state = await officialPlayerGet<QueueStateDto>('queue');
        for (const item of state.items ?? []) {
          cacheOfficialTrack(item.track);
        }
        return mapQueueState(state);
      } catch {
        return [];
      }
    },
    async addToQueue(trackId) {
      const track =
        (await fetchOfficialTrack(trackId)) ||
        lastPlayerState?.currentTrack ||
        trackCache.get(trackId);
      if (!track) {
        throw new ApiRequestError(404, {
          code: 'TRACK_NOT_FOUND',
          message: '找不到这首曲目的官方元数据，无法加入队列',
        });
      }
      if (track.playable === false) {
        throw new ApiRequestError(403, {
          code: 'PLAYBACK_TRACK_UNAVAILABLE',
          message:
            track.unavailableReason ||
            'Track is not playable on the official catalog',
        });
      }
      trackCache.set(trackId, track);
      await officialPlayerPost('queue_add', track as unknown as Record<string, unknown>);
    },
    async removeFromQueue(queueItemId) {
      if (isTauriShell()) {
        try {
          await invokeOfficialPlayer('queue_remove', { queueId: queueItemId });
          return;
        } catch {
          // fall through to HTTP
        }
      }
      await coreDelete(core, `/v1/official-player/queue/${encodeURIComponent(queueItemId)}`);
    },
    async clearQueue() {
      await officialPlayerPost('queue_clear');
    },
    async reorderQueue() {
      // Not on the current /v1 official-player surface.
    },
    async replaceQueue(trackIds: string[]) {
      const tracks: OfficialTrackDto[] = [];
      for (const id of trackIds) {
        const track =
          (await fetchOfficialTrack(id)) ||
          lastPlayerState?.currentTrack ||
          trackCache.get(id);
        if (!track) {
          throw new ApiRequestError(404, {
            code: 'TRACK_NOT_FOUND',
            message: '找不到这首曲目的官方元数据，无法替换队列',
          });
        }
        if (track.playable === false) {
          throw new ApiRequestError(409, {
            code: 'PLAYBACK_TRACK_UNAVAILABLE',
            message:
              track.unavailableReason ||
              'Track is not playable on the official catalog',
          });
        }
        tracks.push(track);
      }
      await officialPlayerPost('queue_replace', {
        tracks,
      } as unknown as Record<string, unknown>);
    },
    subscribeQueue(callback) {
      let active = true;
      const push = async () => {
        if (!active) return;
        callback(await queue.getQueue());
      };
      void push();
      const unsub = coreWs.on('official-player.state', () => {
        void push();
      });
      const timer = setInterval(() => {
        void push();
      }, 8000);
      return () => {
        active = false;
        unsub();
        clearInterval(timer);
      };
    },
  };

  const search: SearchApi = {
    async search(query, limit = 20) {
      const q = query.trim();
      if (!q) {
        throw new ApiRequestError(400, {
          code: 'CATALOG_NO_RESULTS',
          message: 'Search query `q` is required',
        });
      }
      const params = new URLSearchParams({
        q,
        limit: String(limit),
        offset: '0',
      });
      const dto = await officialCoreGet<CatalogSearchResponseDto>(
        `/v1/catalog/search?${params.toString()}`
      );
      for (const track of dto.tracks) {
        trackCache.set(track.id.encryptedId, track);
      }
      return mapCatalogSearch(dto);
    },
    async listPlaylists() {
      return officialCoreGet<PlaylistListResponseDto>('/v1/catalog/playlists');
    },
    async getPlaylistTracks(playlistId) {
      const id = playlistId.trim();
      if (!id) {
        throw new ApiRequestError(400, {
          code: 'CATALOG_NO_RESULTS',
          message: 'Playlist id is required',
        });
      }
      const dto = await officialCoreGet<PlaylistTracksResponseDto>(
        `/v1/catalog/playlists/${encodeURIComponent(id)}`
      );
      for (const track of dto.tracks) {
        trackCache.set(track.id.encryptedId, track);
      }
      return dto;
    },
    async dailyRecommend() {
      const dto = await officialCoreGet<DailyRecommendResponseDto>(
        '/v1/catalog/daily-recommend'
      );
      for (const track of dto.tracks) {
        trackCache.set(track.id.encryptedId, track);
      }
      return dto;
    },
    async getLyrics(officialId) {
      const id = officialId.trim();
      if (!id) {
        throw new ApiRequestError(400, {
          code: 'CATALOG_TRACK_NOT_FOUND',
          message: 'Track id is required for lyrics',
        });
      }
      return officialCoreGet<TrackLyricsResponseDto>(
        `/v1/catalog/tracks/${encodeURIComponent(id)}/lyrics`
      );
    },
  };

  const library: LibraryApi = {
    async listAssets() {
      try {
        const list = await coreGet<AssetListDto>(
          core,
          '/v1/library/assets?limit=100&offset=0'
        );
        return list.items.map(assetToTrack);
      } catch {
        return [];
      }
    },
    async resolveSource(trackId) {
      return corePost<ResolvedSourceDto>(core, '/v1/library/resolve', {
        trackId,
      });
    },
    async importFiles(pathTokens) {
      await corePost(core, '/v1/library/import-files', { pathTokens });
    },
    async importFolder(pathToken) {
      await corePost(core, '/v1/library/import-folder', {
        pathToken,
        recursive: true,
      });
    },
    async confirmMatch(matchId, confirm) {
      await corePost(core, '/v1/library/matches/resolve', { matchId, confirm });
    },
    async pickAndImportFiles() {
      const tokens = isTauriShell()
        ? await invokePickFiles()
        : (await invokeTauri<string[]>('pick_files')) || [];
      if (!tokens || tokens.length === 0) return [];
      await library.importFiles(tokens);
      return tokens;
    },
  };

  const auth: AuthApi = {
    async getStatus() {
      return mapAuthStatus(await coreGet<unknown>(core, '/v1/auth/status'));
    },
    async startLogin() {
      const response = await corePost<LoginStartResponseDto>(
        core,
        '/v1/auth/login/start',
        { method: 'qr' }
      );
      return response.state;
    },
    async waitLogin() {
      const response = await coreGet<LoginWaitResponseDto>(
        core,
        '/v1/auth/login/wait'
      );
      return response.state;
    },
    async logout() {
      await corePost(core, '/v1/auth/logout', {});
    },
    async configureCredentials(appId, privateKey) {
      return await corePost<CredentialsConfigResponseDto>(
        core,
        '/v1/auth/credentials',
        { appId, privateKey }
      );
    },
    async probeCredentials() {
      return await corePost<CredentialsConfigResponseDto>(
        core,
        '/v1/auth/credentials/probe',
        {}
      );
    },
    subscribeStatus(callback) {
      let active = true;
      void auth.getStatus()
        .then((status) => {
          if (active && status) callback(status);
        })
        .catch(() => {
          // Settings surfaces the status request itself.
        });
      const unsub = coreWs.on('auth.status', (payload) => {
        if (!active || !payload || typeof payload !== 'object') return;
        callback(payload as AuthStatusDto);
      });
      return () => {
        active = false;
        unsub();
      };
    },
  };

  const playback: PlaybackLayerApi = {
    async getLayer() {
      try {
        if (isTauriShell()) {
          try {
            const raw = await invokePlaybackLayer();
            return unwrapCore<PlaybackLayerStateDto>(raw, 200);
          } catch {
            // fall through to HTTP
          }
        }
        return await coreGet<PlaybackLayerStateDto>(core, '/v1/playback/layer');
      } catch {
        return {
          activeLayer: 'none',
          handoffState: 'idle',
          officialAvailable: false,
          fileAvailable: false,
        };
      }
    },
    async handoffToFile(assetId, resumePositionMs = 0) {
      assertOwnedFileId(assetId);
      // Hayden core hand-off (IPC when Tauri), then Wesley file-engine hand-off.
      if (isTauriShell()) {
        try {
          await invokeHandoffToFile({ assetId, resumePositionMs });
        } catch {
          await corePost(core, '/v1/playback/hand-off/to-file', {
            assetId,
            resumePositionMs,
          });
        }
      } else {
        await corePost(core, '/v1/playback/hand-off/to-file', {
          assetId,
          resumePositionMs,
        });
      }
      await modulePost(engine, '/v1/playback/hand-off/to-file', 'file-engine', {
        fileId: assetId,
        assetId,
        deck: 'A',
      });
    },
    async handoffToOfficial(trackId, resumePositionMs = 0) {
      const sessionId = await resolvePracticeSessionId();
      // File engine stops its own output first, then core switches the layer.
      // Core answers 503 + PLAYBACK_HANDOFF_TARGET_NOT_READY when not ready.
      try {
        const engineState = await modulePost<FileEngineStateDto>(
          engine,
          '/v1/playback/hand-off/to-official',
          'file-engine',
          {
            trackId,
            sessionId,
            preview: true,
          }
        );
        lastEngineState = engineState;
        if (engineState.sessionId) lastSessionId = engineState.sessionId;
      } catch (error) {
        if (!(error instanceof ApiRequestError)) throw error;
        const notReady =
          error.status === 503 ||
          error.code === OFFICIAL_PLAYBACK_NOT_READY ||
          error.code === 'PLAYBACK_SERVICE_UNAVAILABLE' ||
          error.code === 'PLAYBACK_MPV_FAILED' ||
          error.message.includes('PLAYBACK_HANDOFF_TARGET_NOT_READY') ||
          error.message.includes('PLAYBACK_SERVICE_UNAVAILABLE') ||
          error.message.includes('PLAYBACK_MPV_FAILED');
        if (notReady) {
          throw new ApiRequestError(503, {
            code: OFFICIAL_PLAYBACK_NOT_READY,
            message:
              officialShellNotice(error) || OFFICIAL_PLAYBACK_NOT_READY_NEXT_STEP,
            recoveryAction: 'official-login',
          });
        }
        throw error;
      }
      await preferIpc(
        () => invokeHandoffToOfficial({ trackId, resumePositionMs }),
        () =>
          corePost(core, '/v1/playback/hand-off/to-official', {
            trackId,
            resumePositionMs,
          })
      );
    },
    subscribeLayer(callback) {
      // Layer events arrive on aloud-core root WS /ws.
      void playback.getLayer().then(callback);
      return coreWs.on('playback.layer', (payload) => {
        callback(payload as PlaybackLayerStateDto);
      });
    },
    subscribeEngineSwitching(callback) {
      return coreWs.on('playback.engineSwitching', (payload) => {
        const data = payload as {
          state?: string;
          message?: string;
          error?: string;
        };
        const switching =
          data.state === 'preparing' ||
          data.state === 'stoppingSource' ||
          data.state === 'startingTarget';
        callback(data.message || data.error || null, switching);
      });
    },
  };

  fileLayerIsActive = async () => {
    const layer = await playback.getLayer();
    if (layer.activeLayer === 'file') return true;
    if (layer.activeLayer === 'official') return false;
    const engine = lastEngineState ?? (await refreshEngineState());
    if (!engine) return false;
    return engine.fileSounding === true || engine.layer === 'file';
  };

  const timeMachine: TimeMachineApi = {
    async getYears() {
      try {
        const dto = await moduleGet<ListenYearsDto>(
          listen,
          '/v1/listen/time-machine/years',
          'listen'
        );
        const fallbackYear = Number(
          new Intl.DateTimeFormat('en-CA', {
            timeZone: 'Asia/Shanghai',
            year: 'numeric',
          }).format(new Date())
        );
        return dto.years?.length ? dto.years : [fallbackYear];
      } catch {
        const fallbackYear = Number(
          new Intl.DateTimeFormat('en-CA', {
            timeZone: 'Asia/Shanghai',
            year: 'numeric',
          }).format(new Date())
        );
        return [fallbackYear];
      }
    },
    async getMonths(year) {
      try {
        const dto = await moduleGet<ListenMonthsDto>(
          listen,
          `/v1/listen/time-machine/months?year=${year}`,
          'listen'
        );
        return dto.months || [];
      } catch (error) {
        if (error instanceof ApiRequestError && error.code === 'UNREACHABLE') {
          const shanghai = new Intl.DateTimeFormat('en-CA', {
            timeZone: 'Asia/Shanghai',
            year: 'numeric',
            month: '2-digit',
          }).formatToParts(new Date());
          const todayY = Number(shanghai.find((p) => p.type === 'year')?.value);
          const todayM = Number(shanghai.find((p) => p.type === 'month')?.value);
          const maxMonth = year > todayY ? 0 : year === todayY ? todayM : 12;
          return Array.from({ length: maxMonth }, (_, i) => ({
            month: i + 1,
            hasRecords: false,
          }));
        }
        throw error;
      }
    },
    async getHistory(year, month) {
      try {
        const dto = await moduleGet<ListenMonthDaysDto>(
          listen,
          `/v1/listen/time-machine/days?year=${year}&month=${month}`,
          'listen'
        );
        return mapMonthDays(dto);
      } catch (error) {
        if (error instanceof ApiRequestError && error.code === 'UNREACHABLE') {
          return [];
        }
        throw error;
      }
    },
    async getDayDetail(date) {
      const dto = await moduleGet<ListenDayDetailDto>(
        listen,
        `/v1/listen/time-machine/days/${encodeURIComponent(date)}`,
        'listen'
      );
      return mapDayDetail(dto);
    },
    async playTaste(date) {
      try {
        const { status, body } = await requestJson(
          listen,
          `/v1/listen/time-machine/days/${encodeURIComponent(date)}/play-taste`,
          { method: 'POST', body: {} }
        );
        const dto = unwrapOk<ListenPlayTasteDto>(body, status, 'listen');
        if (!dto.queue?.length) {
          return {
            queue: [],
            canPlay: false,
            code: NO_OFFICIAL_PLAYABLE,
            reason: NO_OFFICIAL_PLAYABLE_NEXT_STEP,
          };
        }

        if (await fileLayerIsActive()) {
          return {
            queue: [],
            canPlay: false,
            code: LAYER_CONFLICT,
            reason: LAYER_CONFLICT_NEXT_STEP,
          };
        }

        await queue.clearQueue();
        for (const item of dto.queue) {
          const encryptedId = item.encryptedId;
          if (!encryptedId) continue;
          const track: OfficialTrackDto = {
            id: {
              encryptedId,
              originalId: Number(item.originalId) || 0,
            },
            title: item.title,
            artist: item.artist,
            durationMs: 0,
            playable: true,
          };
          trackCache.set(encryptedId, track);
          await officialPlayerPost(
            'queue_add',
            track as unknown as Record<string, unknown>
          );
        }
        const firstItem = dto.queue.find((q) => q.encryptedId);
        if (firstItem?.encryptedId) {
          await player.playTrack(firstItem.encryptedId, firstItem.originalId);
        }
        const built = await queue.getQueue();
        return { queue: built, canPlay: true };
      } catch (error) {
        const notice = officialShellNotice(error);
        if (notice && error instanceof ApiRequestError) {
          return {
            queue: [],
            canPlay: false,
            code: error.code,
            reason: notice,
          };
        }
        if (error instanceof ApiRequestError) {
          if (
            error.code === NO_OFFICIAL_PLAYABLE ||
            error.code === 'NO_OFFICIAL_PLAYABLE' ||
            error.status === 409
          ) {
            return {
              queue: [],
              canPlay: false,
              code: NO_OFFICIAL_PLAYABLE,
              reason: NO_OFFICIAL_PLAYABLE_NEXT_STEP,
            };
          }
          if (error.code === 'UNREACHABLE') {
            return {
              queue: [],
              canPlay: false,
              reason: 'Time Machine 模块暂不可达。启动 aloud-listen 后再试。',
            };
          }
        }
        throw error;
      }
    },
    async getRelationship(workId, asOf) {
      try {
        const q = asOf ? `?asOf=${encodeURIComponent(asOf)}` : '';
        return await moduleGet<ListenRelationshipDto>(
          listen,
          `/v1/listen/time-machine/works/${encodeURIComponent(workId)}/relationship${q}`,
          'listen'
        );
      } catch {
        return null;
      }
    },
  };

  // Nolan: Time Machine / Parallel Lives — exact /v1/listen routes only.
  // Never hard-wire official-import or catalog search; missing fields stay typed gaps.
  const parallelLives: ParallelLivesApi = {
    async getVersions(query, opts) {
      try {
        const params = new URLSearchParams();
        const q: ParallelLivesQuery =
          typeof query === 'string' ? { recordingId: query } : query;
        if (q.recordingId) params.set('recordingId', q.recordingId);
        if (q.workId) params.set('workId', q.workId);
        if (!q.recordingId && !q.workId) return [];
        if (opts?.layer) params.set('layer', opts.layer);
        if (opts?.deckA) params.set('deckA', opts.deckA);
        if (opts?.deckB) params.set('deckB', opts.deckB);
        const dto = await moduleGet<ParallelLivesDto>(
          listen,
          `/v1/listen/parallel-lives?${params.toString()}`,
          'listen'
        );
        return dto.versions.map((v) => mapListenVersion(v, dto.workId));
      } catch (error) {
        if (error instanceof ApiRequestError && error.code === 'UNREACHABLE') {
          return [];
        }
        if (error instanceof ApiRequestError && error.status === 404) {
          return [];
        }
        throw error;
      }
    },
    async switchToVersion(versionId) {
      const encryptedId = await resolveEncryptedId(versionId);
      if (!encryptedId) {
        throw new ApiRequestError(404, {
          code: 'LISTEN_FIELD_GAP',
          message:
            '对照里还没有可在干净壳播放的官方 ID。等 listen 账本补齐后再切换，不走非官方检索。',
        });
      }
      await player.playTrack(encryptedId);
    },
    async previewVersion(versionId) {
      const encryptedId = await resolveEncryptedId(versionId);
      if (!encryptedId) {
        throw new ApiRequestError(404, {
          code: 'LISTEN_FIELD_GAP',
          message:
            '这个版本还不能试听：listen 未提供官方 ID。不绕开走非官方接口。',
        });
      }
      // Leave the file layer first, then official play. A 503 from to-official
      // must not start sound on top of the file layer.
      await playback.handoffToOfficial(encryptedId);
      await player.playTrack(encryptedId);
    },
    async loadVersionToDeck(versionId, deck) {
      let fileId: string | null = null;
      try {
        const rec = await moduleGet<ListenRecordingDto>(
          listen,
          `/v1/listen/recordings/${encodeURIComponent(versionId)}`,
          'listen'
        );
        fileId = rec.fileId || null;
      } catch {
        fileId = null;
      }
      if (!fileId) {
        throw new ApiRequestError(404, {
          code: 'LISTEN_FIELD_GAP',
          message: '这个版本还没有对应文件 ID。添加用户拥有的文件后再上盘。',
        });
      }
      await fileEngine.loadToDeck(deck, fileId, false);
    },
    async getStats(query) {
      const params = new URLSearchParams();
      if (query.workId) params.set('workId', query.workId);
      if (query.fileId) params.set('fileId', query.fileId);
      if (!query.workId && !query.fileId) {
        return { workId: null, fileId: null, listenCount: 0, lastHeardAt: null };
      }
      return moduleGet<ListenStatsDto>(
        listen,
        `/v1/listen/stats?${params.toString()}`,
        'listen'
      );
    },
  };

  const listenLedger: ListenLedgerApi = {
    async scrobble(events) {
      // Nolan: scrobble failures must not interrupt playback.
      try {
        await modulePost(listen, '/v1/listen/events/scrobble', 'listen', events);
      } catch {
        // swallow
      }
    },
    async officialImport(_payload) {
      void _payload;
      // Nolan: do not hard-wire POST /v1/listen/official-import.
      throw new ApiRequestError(501, {
        code: OFFICIAL_IMPORT_PENDING,
        message: OFFICIAL_IMPORT_NEXT_STEP,
        recoveryAction: 'wait-catalog-confirm',
      });
    },
  };

  const fileEngine: FileEngineApi = {
    async getEngineState() {
      const state = await refreshEngineState();
      return state
        ? mapFileEngineState(state)
        : { activeEngine: 'official', switching: false };
    },
    async getRawEngineState() {
      return refreshEngineState();
    },
    async switchEngine(next) {
      if (next === 'file') {
        const asset = (await library.listAssets())[0];
        if (asset) {
          await playback.handoffToFile(asset.id);
        }
      } else {
        const trackId = lastPlayerState?.currentTrack?.id.encryptedId;
        if (trackId) await playback.handoffToOfficial(trackId);
      }
    },
    async getDeckState(deck) {
      const state = lastEngineState || (await refreshEngineState());
      if (!state) return emptyDeck(deck);
      return mapFileDeck(deck, state.decks[deck]);
    },
    async getMixerState() {
      const state = lastEngineState || (await refreshEngineState());
      return state ? mapFileMixer(state) : emptyMixer();
    },
    async loadToDeck(deck, fileId, overwrite = false) {
      // Exact path: POST /v1/engine/decks/:deck/load — fileId only.
      // Never send streamId / streamUrl / officialId / url.
      assertOwnedFileId(fileId);
      try {
        await modulePost(engine, `/v1/engine/decks/${deck}/load`, 'file-engine', {
          fileId,
          overwrite,
        });
      } catch (error) {
        if (error instanceof ApiRequestError && error.isStreamRejected()) {
          throw new ApiRequestError(error.status || 409, {
            code: STREAM_NOT_ALLOWED_IN_FILE_ENGINE,
            message: STREAM_REJECTED_NEXT_STEP,
            recoveryAction: 'add-owned-file',
          });
        }
        throw error;
      }
      await refreshEngineState();
    },
    async unloadDeck(deck) {
      await modulePost(
        engine,
        `/v1/engine/decks/${deck}/eject`,
        'file-engine',
        {}
      );
      await refreshEngineState();
    },
    async playDeck(deck) {
      await engineControl({ op: 'play', deck });
    },
    async pauseDeck(deck) {
      await engineControl({ op: 'pause', deck });
    },
    async seekDeck(deck, position) {
      await engineControl({
        op: 'seek',
        deck,
        positionMs: secondsToMs(position),
      });
    },
    async setPitch(deck, pitch) {
      await engineControl({
        op: 'speed',
        deck,
        speed: 1 + pitch / 100,
      });
    },
    async setDeckVolume(deck, volume) {
      await engineControl({ op: 'fader', deck, value: volume });
    },
    async setEq(deck, band, value) {
      await engineControl({ op: 'eq', deck, band, value });
    },
    async setFilter(deck, value) {
      await engineControl({ op: 'filter', deck, value });
    },
    async setCue(deck, cueId, position) {
      await engineControl({
        op: 'hotCue',
        deck,
        index: cueId,
        action: 'set',
      });
      if (position >= 0) {
        await engineControl({
          op: 'seek',
          deck,
          positionMs: secondsToMs(position),
        });
        await engineControl({
          op: 'hotCue',
          deck,
          index: cueId,
          action: 'set',
        });
      }
    },
    async triggerCue(deck, cueId) {
      await engineControl({
        op: 'hotCue',
        deck,
        index: cueId,
        action: 'trigger',
      });
    },
    async setCrossfader(value) {
      await engineControl({ op: 'crossfader', value });
    },
    async setMasterVolume() {
      // Master gain is session-level; no dedicated control op beyond route.
    },
    async setCueVolume() {
      // Cue gain is fixed by engine; CueMix is the user-facing control.
    },
    async setCueMix(value) {
      await engineControl({ op: 'cueMix', value });
    },
    async setSync(deck, enabled) {
      await engineControl({ op: 'sync', deck, enabled });
    },
    async nudge(deck, direction) {
      const beats = direction === 'forward' ? 1 : -1;
      await engineControl({ op: 'beatJump', deck, beats });
    },
    async jog(deck, displacementMs, scratch = false) {
      await engineControl({
        op: 'jog',
        deck,
        displacementMs,
        scratch,
      });
    },
    async createSession(fileIds = []) {
      for (const id of fileIds) assertOwnedFileId(id);
      // Exact path: POST /v1/practice/sessions
      await modulePost(engine, '/v1/practice/sessions', 'file-engine', {
        fileIds,
        emptyLibrary: fileIds.length === 0,
        primaryDeck: 'A',
      });
      await refreshEngineState();
    },
    async getCurrentSession() {
      // Exact path: GET /v1/practice/sessions/current
      try {
        const current = await moduleGet<FileEngineStateDto>(
          engine,
          '/v1/practice/sessions/current',
          'file-engine'
        );
        if (current.sessionId) {
          lastSessionId = current.sessionId;
          lastEngineState = current;
        }
        return current.sessionId ? current : null;
      } catch {
        return null;
      }
    },
    async preserveSession() {
      const id = await resolvePracticeSessionId();
      if (!id) return;
      // Exact path: POST /v1/practice/sessions/:id/preserve
      await modulePost(
        engine,
        `/v1/practice/sessions/${encodeURIComponent(id)}/preserve`,
        'file-engine',
        {}
      );
    },
    async resumeSession() {
      const id = await resolvePracticeSessionId();
      if (!id) return;
      // Exact path: POST /v1/practice/sessions/:id/resume
      await modulePost(
        engine,
        `/v1/practice/sessions/${encodeURIComponent(id)}/resume`,
        'file-engine',
        {}
      );
      await refreshEngineState();
    },
    async getPartners(fileId) {
      try {
        const dto = await moduleGet<{ partners: FilePartnerDto[] }>(
          engine,
          `/v1/practice/partners?fileId=${encodeURIComponent(fileId)}`,
          'file-engine'
        );
        return (dto.partners || []).map(mapFilePartner);
      } catch {
        return [];
      }
    },
    subscribeDeckState(deck, callback) {
      let active = true;
      void fileEngine.getDeckState(deck).then((state) => {
        if (active) callback(state);
      });
      const unsub = engineWs.on('engine.state', (payload) => {
        lastEngineState = payload as FileEngineStateDto;
        callback(mapFileDeck(deck, lastEngineState.decks[deck]));
      });
      return () => {
        active = false;
        unsub();
      };
    },
    subscribeMixerState(callback) {
      let active = true;
      void fileEngine.getMixerState().then((state) => {
        if (active) callback(state);
      });
      const unsub = engineWs.on('engine.state', (payload) => {
        lastEngineState = payload as FileEngineStateDto;
        callback(mapFileMixer(lastEngineState));
      });
      return () => {
        active = false;
        unsub();
      };
    },
    subscribeEngineState(callback) {
      let active = true;
      void fileEngine.getEngineState().then((state) => {
        if (active) callback(state);
      });
      const unsub = engineWs.on('engine.state', (payload) => {
        lastEngineState = payload as FileEngineStateDto;
        callback(mapFileEngineState(lastEngineState));
      });
      return () => {
        active = false;
        unsub();
      };
    },
  };

  const structure: StructureApi = {
    async getStructure(trackId) {
      // Stream teach layer: static section labels only — no fabricated seek times.
      return {
        trackId,
        sections: STATIC_TEACH_SECTIONS.map((section) => ({
          id: section.id,
          label: section.label,
          startTime: 0,
          endTime: 0,
          type: section.type,
        })),
        bpm: 0,
        key: '',
        timeSignature: '4/4',
      };
    },
    async getPartners(trackId) {
      // Prefer file-engine partners when the track is a local file id.
      const fromEngine = await fileEngine.getPartners(trackId);
      if (fromEngine.length) return fromEngine;
      try {
        const resolved = await library.resolveSource(trackId);
        if (resolved.localAsset) {
          return fileEngine.getPartners(resolved.localAsset.id);
        }
      } catch {
        // leave empty
      }
      return [];
    },
    async getWaveform(trackId) {
      try {
        const analysis = await moduleGet<{
          peaks?: number[];
          durationMs?: number;
        }>(engine, `/v1/engine/analysis/${encodeURIComponent(trackId)}`, 'file-engine');
        if (!analysis.peaks?.length) return null;
        return {
          peaks: analysis.peaks,
          duration: msToSeconds(analysis.durationMs),
          sampleRate: analysis.peaks.length,
        };
      } catch {
        return null;
      }
    },
    async getBeatGrid(trackId) {
      try {
        const analysis = await moduleGet<{
          beatGrid?: number[];
          bpm?: number;
        }>(engine, `/v1/engine/analysis/${encodeURIComponent(trackId)}`, 'file-engine');
        if (!analysis.beatGrid?.length) return null;
        return {
          beats: analysis.beatGrid.map(msToSeconds),
          bpm: analysis.bpm || 0,
          offset: msToSeconds(analysis.beatGrid[0]),
        };
      } catch {
        return null;
      }
    },
    async confirmFileMatch(trackId, filePath) {
      // filePath here is an asset/match id when coming from resolveSource pending matches.
      try {
        await library.confirmMatch(filePath, true);
      } catch {
        await library.resolveSource(trackId);
      }
    },
  };

  const readiness: ReadinessApi = {
    async coreReachable() {
      try {
        await requestJson(core, '/v1/health');
        return true;
      } catch {
        return false;
      }
    },
    async listenReachable() {
      try {
        await requestJson(listen, '/v1/listen/time-machine/years');
        return true;
      } catch {
        return false;
      }
    },
    async fileEngineReachable() {
      // The shell publishes the port, then the process binds. Keep checking
      // through that window; 重试 runs this again.
      await alignFileEngineAddress();
      // Packaged cold start binds after the page can ask. Dev fails immediately.
      const deadline = Date.now() + (isTauriShell() ? 5000 : 0);
      while (true) {
        try {
          await requestJson(engine, '/v1/health');
          return true;
        } catch {
          if (Date.now() >= deadline) return false;
          await new Promise((resolve) => setTimeout(resolve, 200));
        }
      }
    },
  };

  return {
    player,
    queue,
    search,
    library,
    auth,
    playback,
    timeMachine,
    parallelLives,
    listen: listenLedger,
    fileEngine,
    structure,
    readiness,
  };
}

export type { OfficialTrackDto, FileEngineStateDto, ListenRelationshipDto };
