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

export interface AloudApiClient {
  player: PlayerApi;
  queue: QueueApi;
  search: SearchApi;
  timeMachine: TimeMachineApi;
  parallelLives: ParallelLivesApi;
  fileEngine: FileEngineApi;
  structure: StructureApi;
  /** Hayden playback-layer hand-off (exclusive official ↔ file). */
  playback: PlaybackApi;
}

export interface PlayerApi {
  getState(): Promise<PlaybackState>;
  play(): Promise<void>;
  pause(): Promise<void>;
  stop(): Promise<void>;
  seek(position: number): Promise<void>;
  setVolume(volume: number): Promise<void>;
  playTrack(trackId: string): Promise<void>;
  subscribeState(callback: (state: PlaybackState) => void): () => void;
}

export interface QueueApi {
  getQueue(): Promise<QueueItem[]>;
  addToQueue(trackId: string): Promise<void>;
  removeFromQueue(queueItemId: string): Promise<void>;
  clearQueue(): Promise<void>;
  reorderQueue(itemIds: string[]): Promise<void>;
  subscribeQueue(callback: (queue: QueueItem[]) => void): () => void;
}

export interface SearchApi {
  search(query: string, limit?: number): Promise<SearchResult>;
}

export interface TimeMachineApi {
  getHistory(year: number, month: number): Promise<DayHistory[]>;
  getDayDetail(date: string): Promise<DayHistory>;
  playTaste(date: string): Promise<{ queue: QueueItem[]; canPlay: boolean; reason?: string }>;
}

export interface ParallelLivesApi {
  getVersions(trackId: string): Promise<TrackVersion[]>;
  switchToVersion(versionId: string): Promise<void>;
  previewVersion(versionId: string): Promise<void>;
}

export interface FileEngineApi {
  getEngineState(): Promise<EngineState>;
  switchEngine(engine: 'official' | 'file'): Promise<void>;
  getDeckState(deck: 'A' | 'B'): Promise<DeckState>;
  getMixerState(): Promise<MixerState>;
  loadToDeck(deck: 'A' | 'B', filePath: string): Promise<void>;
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
  subscribeDeckState(deck: 'A' | 'B', callback: (state: DeckState) => void): () => void;
  subscribeMixerState(callback: (state: MixerState) => void): () => void;
  subscribeEngineState(callback: (state: EngineState) => void): () => void;
}

/** Hand-off only through Hayden's playback layer — never stack both engines. */
export interface PlaybackApi {
  getLayer(): Promise<EngineState>;
  handoffToFile(assetId: string, resumePositionMs?: number): Promise<void>;
  handoffToOfficial(trackId: string, resumePositionMs?: number): Promise<void>;
  subscribeLayer(callback: (state: EngineState) => void): () => void;
}

export interface StructureApi {
  getStructure(trackId: string): Promise<TrackStructure | null>;
  getPartners(trackId: string): Promise<PartnerTrack[]>;
  getWaveform(trackId: string): Promise<WaveformData | null>;
  getBeatGrid(trackId: string): Promise<BeatGridData | null>;
  confirmFileMatch(trackId: string, filePath: string): Promise<void>;
}

interface ApiEnvelope<T> {
  success: boolean;
  data?: T;
  error?: { code?: string; message?: string };
}

/** Hayden official-player state (camelCase JSON). */
interface OfficialPlayerStateDto {
  state: 'stopped' | 'playing' | 'paused' | 'buffering';
  currentTrack?: OfficialTrackDto | null;
  positionMs: number;
  durationMs: number;
  volume: number;
}

interface OfficialTrackDto {
  id: { encryptedId: string; originalId: number } | string;
  title: string;
  artist: string;
  album?: string;
  durationMs: number;
  coverUrl?: string;
  playable?: boolean;
}

interface QueueStateDto {
  items: Array<{
    queueId: string;
    track: OfficialTrackDto;
    position: number;
  }>;
  currentIndex: number;
}

interface PlaybackLayerStateDto {
  activeLayer: 'none' | 'official' | 'file';
  handoffState: string;
  officialAvailable: boolean;
  fileAvailable: boolean;
}

interface CatalogSearchDto {
  tracks: OfficialTrackDto[];
  total: number;
  hasMore: boolean;
}

class HttpClient {
  private baseUrl: string;

  constructor(baseUrl: string) {
    this.baseUrl = baseUrl.replace(/\/$/, '');
  }

  async getRaw<T>(path: string): Promise<T> {
    const response = await fetch(`${this.baseUrl}${path}`);
    if (!response.ok) {
      throw new Error(`API error: ${response.status}`);
    }
    return response.json();
  }

  async postRaw<T>(path: string, body?: unknown): Promise<T> {
    const response = await fetch(`${this.baseUrl}${path}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: body !== undefined ? JSON.stringify(body) : undefined,
    });
    if (!response.ok) {
      throw new Error(`API error: ${response.status}`);
    }
    // Some endpoints may return empty body
    const text = await response.text();
    if (!text) return undefined as T;
    return JSON.parse(text) as T;
  }

  async delete(path: string): Promise<void> {
    const response = await fetch(`${this.baseUrl}${path}`, { method: 'DELETE' });
    if (!response.ok) {
      throw new Error(`API error: ${response.status}`);
    }
  }

  async get<T>(path: string): Promise<T> {
    const envelope = await this.getRaw<ApiEnvelope<T>>(path);
    return unwrap(envelope);
  }

  async post<T>(path: string, body?: unknown): Promise<T> {
    const envelope = await this.postRaw<ApiEnvelope<T>>(path, body);
    return unwrap(envelope);
  }
}

function unwrap<T>(envelope: ApiEnvelope<T>): T {
  if (!envelope.success) {
    const msg = envelope.error?.message || envelope.error?.code || 'API request failed';
    throw new Error(msg);
  }
  return envelope.data as T;
}

function trackIdOf(track: OfficialTrackDto): string {
  if (typeof track.id === 'string') return track.id;
  return track.id.encryptedId;
}

function mapOfficialTrack(track: OfficialTrackDto): Track {
  return {
    id: trackIdOf(track),
    title: track.title,
    artist: track.artist,
    album: track.album,
    coverUrl: track.coverUrl,
    duration: (track.durationMs || 0) / 1000,
    source: 'netease',
    hasFile: false,
    fileConfirmed: false,
  };
}

function mapOfficialState(dto: OfficialPlayerStateDto): PlaybackState {
  return {
    isPlaying: dto.state === 'playing' || dto.state === 'buffering',
    currentTrack: dto.currentTrack ? mapOfficialTrack(dto.currentTrack) : null,
    position: (dto.positionMs || 0) / 1000,
    duration: (dto.durationMs || 0) / 1000,
    volume: dto.volume ?? 1,
  };
}

function mapLayerState(dto: PlaybackLayerStateDto): EngineState {
  const active =
    dto.activeLayer === 'file'
      ? 'file'
      : dto.activeLayer === 'official'
        ? 'official'
        : 'official';
  return {
    activeEngine: active,
    switching: dto.handoffState !== 'idle' && dto.handoffState !== 'complete',
    switchError: undefined,
  };
}

/**
 * HTTP client against Hayden's aloud-core `/v1` surface.
 *
 * Quiet Room / official shell → `/official-player/*` + `/catalog/*`
 * Layer hand-off → `/playback/layer` + `/playback/hand-off/*`
 * After Hours deck/mixer paths stay on Miles's UI contract; Wesley owns the file engine.
 */
export function createApiClient(baseUrl: string = 'http://127.0.0.1:19876/v1'): AloudApiClient {
  const http = new HttpClient(baseUrl);
  const subscriptions = new Map<string, Set<(data: unknown) => void>>();

  function subscribe<T>(channel: string, callback: (data: T) => void): () => void {
    if (!subscriptions.has(channel)) {
      subscriptions.set(channel, new Set());
    }
    subscriptions.get(channel)!.add(callback as (data: unknown) => void);
    return () => {
      subscriptions.get(channel)?.delete(callback as (data: unknown) => void);
    };
  }

  function publish(channel: string, data: unknown) {
    subscriptions.get(channel)?.forEach((cb) => cb(data));
  }

  // Optional live updates from aloud-core WebSocket (degrades if unavailable).
  if (typeof window !== 'undefined') {
    try {
      const root = baseUrl.replace(/\/v1\/?$/, '');
      const wsUrl = root.replace(/^http/, 'ws') + '/ws';
      const ws = new WebSocket(wsUrl);
      ws.onmessage = (event) => {
        try {
          const msg = JSON.parse(String(event.data));
          const payload = msg.type === 'event' || msg.event ? msg : msg;
          const inner = payload.data !== undefined && payload.event ? payload : payload;
          // WsServerMessage::Event wraps WsEvent { event, data }
          const envelope = inner.type === 'event' ? inner : inner;
          const evt = envelope.event ? envelope : envelope.data;
          const name = evt?.event ?? envelope?.event;
          const data = evt?.data ?? envelope?.data;
          if (name === 'official-player.state' && data) {
            publish('player.state', mapOfficialState(data as OfficialPlayerStateDto));
          }
          if (name === 'playback.layer' && data) {
            const engine = mapLayerState(data as PlaybackLayerStateDto);
            publish('engine.state', engine);
            publish('playback.layer', engine);
          }
        } catch {
          // ignore malformed frames
        }
      };
    } catch {
      // WebSocket optional
    }
  }

  return {
    player: {
      getState: async () => mapOfficialState(await http.get<OfficialPlayerStateDto>('/official-player/state')),
      // Resume current track; starting a new track uses playTrack.
      play: async () => {
        await http.post('/official-player/resume');
      },
      pause: async () => {
        await http.post('/official-player/pause');
      },
      stop: async () => {
        await http.post('/official-player/stop');
      },
      seek: async (position) => {
        await http.post('/official-player/seek', { positionMs: Math.round(position * 1000) });
      },
      setVolume: async (volume) => {
        await http.post('/official-player/volume', { volume });
      },
      playTrack: async (trackId) => {
        await http.post('/official-player/play', { trackId });
      },
      subscribeState: (callback) => subscribe('player.state', callback),
    },
    queue: {
      getQueue: async () => {
        const state = await http.get<QueueStateDto>('/official-player/queue');
        return (state.items || []).map((item) => ({
          id: item.queueId,
          track: mapOfficialTrack(item.track),
          addedAt: Date.now(),
        }));
      },
      // Queue add expects a full OfficialTrack on the server; trackId-only is Miles UI.
      // Until Miles passes full metadata, this degrades with a clear error from core.
      addToQueue: async (trackId) => {
        await http.post('/official-player/queue/add', {
          id: { encryptedId: trackId, originalId: 0 },
          title: '',
          artist: '',
          durationMs: 0,
          playable: true,
        });
      },
      removeFromQueue: async () => {
        throw new Error('Queue item removal is not exposed on Hayden /v1/official-player yet');
      },
      clearQueue: async () => {
        await http.post('/official-player/queue/clear');
      },
      reorderQueue: async () => {
        throw new Error('Queue reorder is not exposed on Hayden /v1/official-player yet');
      },
      subscribeQueue: (callback) => subscribe('queue', callback),
    },
    search: {
      search: async (query, limit = 20) => {
        try {
          const result = await http.get<CatalogSearchDto>(
            `/catalog/search?query=${encodeURIComponent(query)}&limit=${limit}`,
          );
          return {
            tracks: (result.tracks || []).map(mapOfficialTrack),
            hasMore: result.hasMore,
            total: result.total,
          };
        } catch (error) {
          // Official catalog degrades cleanly without AppID / console confirmation.
          console.warn('[Aloud] catalog search unavailable:', error);
          return { tracks: [], hasMore: false, total: 0 };
        }
      },
    },
    timeMachine: {
      // Nolan's aloud-listen — not Hayden. Keep UI contract paths for Miles/Nolan.
      getHistory: (year, month) => http.getRaw(`/time-machine/${year}/${month}`),
      getDayDetail: (date) => http.getRaw(`/time-machine/day/${date}`),
      playTaste: (date) => http.postRaw('/time-machine/play-taste', { date }),
    },
    parallelLives: {
      getVersions: (trackId) => http.getRaw(`/parallel-lives/${trackId}`),
      switchToVersion: async (versionId) => {
        await http.postRaw('/parallel-lives/switch', { versionId });
      },
      previewVersion: async (versionId) => {
        await http.postRaw('/parallel-lives/preview', { versionId });
      },
    },
    fileEngine: {
      // Engine exclusivity is Hayden's layer; deck/mixer traffic is Wesley's file engine.
      getEngineState: async () => mapLayerState(await http.get<PlaybackLayerStateDto>('/playback/layer')),
      switchEngine: async (engine) => {
        // View-level engine flip without a track/asset must not invent a hand-off.
        // Callers with an asset/track id should use playback.handoffTo*.
        const layer = mapLayerState(await http.get<PlaybackLayerStateDto>('/playback/layer'));
        if (layer.activeEngine !== engine && layer.switching) {
          throw new Error('Playback hand-off already in progress');
        }
        publish('engine.state', { ...layer, activeEngine: engine });
      },
      getDeckState: (deck) => http.getRaw(`/deck/${deck}/state`),
      getMixerState: () => http.getRaw('/mixer/state'),
      loadToDeck: async (deck, filePath) => {
        await http.postRaw(`/deck/${deck}/load`, { filePath });
      },
      unloadDeck: async (deck) => {
        await http.postRaw(`/deck/${deck}/unload`);
      },
      playDeck: async (deck) => {
        await http.postRaw(`/deck/${deck}/play`);
      },
      pauseDeck: async (deck) => {
        await http.postRaw(`/deck/${deck}/pause`);
      },
      seekDeck: async (deck, position) => {
        await http.postRaw(`/deck/${deck}/seek`, { position });
      },
      setPitch: async (deck, pitch) => {
        await http.postRaw(`/deck/${deck}/pitch`, { pitch });
      },
      setDeckVolume: async (deck, volume) => {
        await http.postRaw(`/deck/${deck}/volume`, { volume });
      },
      setEq: async (deck, band, value) => {
        await http.postRaw(`/deck/${deck}/eq`, { band, value });
      },
      setFilter: async (deck, value) => {
        await http.postRaw(`/deck/${deck}/filter`, { value });
      },
      setCue: async (deck, cueId, position) => {
        await http.postRaw(`/deck/${deck}/cue`, { cueId, position });
      },
      triggerCue: async (deck, cueId) => {
        await http.postRaw(`/deck/${deck}/trigger-cue`, { cueId });
      },
      setCrossfader: async (value) => {
        await http.postRaw('/mixer/crossfader', { value });
      },
      setMasterVolume: async (value) => {
        await http.postRaw('/mixer/master-volume', { value });
      },
      setCueVolume: async (value) => {
        await http.postRaw('/mixer/cue-volume', { value });
      },
      setCueMix: async (value) => {
        await http.postRaw('/mixer/cue-mix', { value });
      },
      setSync: async (deck, enabled) => {
        await http.postRaw(`/deck/${deck}/sync`, { enabled });
      },
      nudge: async (deck, direction) => {
        await http.postRaw(`/deck/${deck}/nudge`, { direction });
      },
      subscribeDeckState: (deck, callback) => subscribe(`deck.${deck}.state`, callback),
      subscribeMixerState: (callback) => subscribe('mixer.state', callback),
      subscribeEngineState: (callback) => subscribe('engine.state', callback),
    },
    playback: {
      getLayer: async () => mapLayerState(await http.get<PlaybackLayerStateDto>('/playback/layer')),
      handoffToFile: async (assetId, resumePositionMs = 0) => {
        await http.post('/playback/hand-off/to-file', { assetId, resumePositionMs });
      },
      handoffToOfficial: async (trackId, resumePositionMs = 0) => {
        await http.post('/playback/hand-off/to-official', { trackId, resumePositionMs });
      },
      subscribeLayer: (callback) => subscribe('playback.layer', callback),
    },
    structure: {
      getStructure: (trackId) => http.getRaw(`/structure/${trackId}`),
      getPartners: (trackId) => http.getRaw(`/structure/${trackId}/partners`),
      getWaveform: (trackId) => http.getRaw(`/waveform/${trackId}`),
      getBeatGrid: (trackId) => http.getRaw(`/beatgrid/${trackId}`),
      confirmFileMatch: async (trackId, filePath) => {
        await http.postRaw('/structure/confirm-file', { trackId, filePath });
      },
    },
  };
}
