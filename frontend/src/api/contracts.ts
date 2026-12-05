/** Typed shapes matching the /v1 contracts on main (camelCase JSON). */

export type OfficialTrackDto = {
  id: { encryptedId: string; originalId: number };
  title: string;
  artist: string;
  album?: string;
  durationMs: number;
  coverUrl?: string;
  playable: boolean;
  unavailableReason?: string;
  aliases?: string[];
};

export type OfficialPlayerStateDto = {
  state: 'stopped' | 'playing' | 'paused' | 'buffering';
  currentTrack?: OfficialTrackDto;
  positionMs: number;
  durationMs: number;
  volume: number;
  mpvHealthy: boolean;
  serviceConnected: boolean;
  timestamp?: string;
};

export type QueueItemDto = {
  queueId: string;
  track: OfficialTrackDto;
  position: number;
};

export type QueueStateDto = {
  items: QueueItemDto[];
  currentIndex: number;
  totalDurationMs: number;
};

export type CatalogSearchResponseDto = {
  tracks: OfficialTrackDto[];
  total: number;
  offset: number;
  hasMore: boolean;
};

export type OfficialPlaylistDto = {
  id: string;
  name: string;
  kind: 'created' | 'collected';
  trackCount?: number;
  coverUrl?: string;
  creator?: string;
};

export type PlaylistListResponseDto = {
  playlists: OfficialPlaylistDto[];
};

export type PlaylistTracksResponseDto = {
  playlistId: string;
  tracks: OfficialTrackDto[];
};

export type DailyRecommendResponseDto = {
  tracks: OfficialTrackDto[];
};

export type TrackLyricsResponseDto = {
  trackId: string;
  lyrics: string;
  translatedLyrics?: string;
};

export type AssetDto = {
  id: string;
  filename: string;
  title?: string;
  artist?: string;
  album?: string;
  durationMs: number;
  format: string;
  fileExists: boolean;
};

export type AssetListDto = {
  items: AssetDto[];
  total: number;
  offset: number;
  limit: number;
};

export type ResolvedSourceDto = {
  officialTrack?: OfficialTrackDto;
  localAsset?: AssetDto;
  canHandoffToFile: boolean;
  pendingMatches?: Array<{
    id: string;
    assetId: string;
    trackEncryptedId: string;
    confidence: number;
    confirmed: boolean;
    rejected: boolean;
  }>;
};

export type PlaybackLayerStateDto = {
  activeLayer: 'none' | 'official' | 'file';
  handoffState: string;
  officialAvailable: boolean;
  fileAvailable: boolean;
};

/** GET /v1/auth/status — mirrors aloud-types AuthStatus. */
export type AuthUserDto = {
  userId: number;
  nickname: string;
  avatarUrl?: string | null;
  vipType: number;
};

/** Keychain probe for official AppID/PrivateKey slots. */
export type KeychainProbeStateDto = 'ready' | 'empty' | 'unavailable';

export type AuthStatusDto = {
  loggedIn?: boolean;
  user?: AuthUserDto | null;
  expiresAt?: string | null;
  credentialsConfigured?: boolean;
  /** `ready` | `empty` | `unavailable` — distinguishes missing vs ACL/timeout. */
  keychainState?: KeychainProbeStateDto;
  /** Legacy / loose fields some callers still check. */
  authenticated?: boolean;
  nickname?: string;
  displayName?: string;
};

/** POST /v1/auth/credentials and /v1/auth/credentials/probe — never returns secrets. */
export type CredentialsConfigResponseDto = {
  credentialsConfigured: boolean;
  keychainState: KeychainProbeStateDto;
};

/** Tagged login flow state from POST /v1/auth/login/start and GET /v1/auth/login/wait. */
export type LoginStateDto =
  | { state: 'idle' }
  | {
      state: 'qrPending';
      qrDataUrl: string;
      qrKey: string;
      expiresAt: string;
      loginUrl?: string | null;
    }
  | { state: 'qrScanned'; avatarUrl?: string | null }
  | { state: 'success'; user: AuthUserDto }
  | { state: 'failed'; code: string; message: string }
  | { state: 'cancelled' };

export type LoginStartResponseDto = {
  state: LoginStateDto;
};

export type LoginWaitResponseDto = {
  state: LoginStateDto;
};

export type ListenDayItemDto = {
  workId: string;
  recordingId: string;
  title: string;
  artist: string;
  coverUrl?: string | null;
  listenCount?: number;
  source: 'official' | 'local';
  hasFile?: boolean;
  fileId?: string | null;
  canPlayInOfficialShell?: boolean;
  officialId?: string | null;
  encryptedId?: string | null;
  isTopOfDay?: boolean;
};

export type ListenMonthDaysDto = {
  year: number;
  month: number;
  days: Array<{
    date: string;
    empty: boolean;
    items: ListenDayItemDto[];
  }>;
};

export type ListenDayDetailDto = {
  date: string;
  weekday: string;
  top: ListenDayItemDto[];
  playTasteAvailable: boolean;
};

export type ListenPlayTasteDto = {
  ok?: boolean;
  code?: string;
  reason?: string;
  queue: Array<{
    recordingId: string;
    encryptedId?: string | null;
    originalId?: string | number | null;
    title: string;
    artist: string;
  }>;
};

export type ListenYearsDto = {
  years: number[];
  recordingStartedOn?: string | null;
};

export type ListenMonthsDto = {
  year: number;
  months: Array<{ month: number; hasRecords: boolean }>;
};

export type ListenStatsDto = {
  workId?: string | null;
  fileId?: string | null;
  listenCount: number;
  lastHeardAt?: string | null;
};

/** Payload for POST /v1/listen/events/scrobble (official shell / file engine callback). */
export type ListenScrobbleEvent = {
  title?: string;
  artist?: string;
  officialId?: string;
  encryptedId?: string;
  fileId?: string;
  recordingId?: string;
  workId?: string;
  startedAt: string;
  endedAt?: string;
  heardMs?: number;
  durationMs?: number;
  engine?: 'official_shell' | 'file_engine';
};

export type ListenRelationshipDto = {
  workId: string;
  asOf?: string;
  points: Array<{
    weekStart: string;
    officialCount: number;
    localCount: number;
  }>;
  phases: {
    startedRepeating: string | null;
    cooledOff: string | null;
    returned: string | null;
  };
};

export type ListenVersionDto = {
  recordingId: string | null;
  title: string;
  artist: string;
  versionType: 'studio' | 'live' | 'remix' | 'cover' | 'unknown' | string;
  year?: number | null;
  sourceLabel?: string;
  playableInOfficialShell?: boolean;
  hasFile?: boolean;
  fileId?: string | null;
  onDeck?: 'A' | 'B' | null;
  availability?: string;
  placeholderPlatform?: string | null;
  listenAction: 'switch_in_shell' | 'preview_leave_deck' | 'load_to_deck' | 'none';
  current?: boolean;
};

export type ParallelLivesDto = {
  workId: string;
  currentRecordingId: string | null;
  versions: ListenVersionDto[];
};

export type ListenRecordingDto = {
  recordingId: string;
  workId: string;
  title: string;
  artist: string;
  versionType?: string;
  year?: number | null;
  durationMs?: number | null;
  coverUrl?: string | null;
  officialId?: string | null;
  encryptedId?: string | null;
  fileId?: string | null;
  hasFile: boolean;
  canPlayInOfficialShell: boolean;
  availability?: string;
  sourceLabel?: string;
};

export type FileEngineDeckDto = {
  fileId?: string | null;
  title: string;
  artist: string;
  playing: boolean;
  positionMs: number;
  durationMs: number;
  bpm?: number | null;
  key?: string | null;
  keyName?: string | null;
  speed: number;
  keylock: boolean;
  gain: number;
  eq: { high: number; mid: number; low: number };
  filter: number;
  fader: number;
  pfl: boolean;
  quantize: boolean;
  sync: boolean;
  hotCues: Array<{ index: number; positionMs: number }>;
  waveform: { peaks: number[]; beatGrid: number[] };
  analysisStatus?: string;
};

export type FileEngineStateDto = {
  layer: string;
  fileSounding: boolean;
  officialSounding: boolean;
  dualDeck: boolean;
  mixerActive: boolean;
  preserved: boolean;
  sessionId?: string | null;
  workbench: string;
  teachStep: number;
  cueMix: number;
  masterGain: number;
  crossfader: number;
  splitEnabled: boolean;
  splitNote: string;
  decks: { A: FileEngineDeckDto; B: FileEngineDeckDto };
  ready: boolean;
};

export type FilePartnerDto = {
  fileId: string;
  title: string;
  artist: string;
  hasFile: boolean;
  canLoadToDeck: boolean;
  reason: string;
  blockedLabel?: string | null;
};
