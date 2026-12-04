import type {
  Track,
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
} from '@/types';

export interface AloudApiClient {
  player: PlayerApi;
  queue: QueueApi;
  search: SearchApi;
  timeMachine: TimeMachineApi;
  parallelLives: ParallelLivesApi;
  fileEngine: FileEngineApi;
  structure: StructureApi;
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

export interface StructureApi {
  getStructure(trackId: string): Promise<TrackStructure | null>;
  getPartners(trackId: string): Promise<PartnerTrack[]>;
  getWaveform(trackId: string): Promise<WaveformData | null>;
  getBeatGrid(trackId: string): Promise<BeatGridData | null>;
  confirmFileMatch(trackId: string, filePath: string): Promise<void>;
}

const API_BASE = '/v1';

class HttpClient {
  private baseUrl: string;

  constructor(baseUrl: string) {
    this.baseUrl = baseUrl;
  }

  async get<T>(path: string): Promise<T> {
    const response = await fetch(`${this.baseUrl}${path}`);
    if (!response.ok) {
      throw new Error(`API error: ${response.status}`);
    }
    return response.json();
  }

  async post<T>(path: string, body?: unknown): Promise<T> {
    const response = await fetch(`${this.baseUrl}${path}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: body ? JSON.stringify(body) : undefined,
    });
    if (!response.ok) {
      throw new Error(`API error: ${response.status}`);
    }
    return response.json();
  }

  async delete(path: string): Promise<void> {
    const response = await fetch(`${this.baseUrl}${path}`, { method: 'DELETE' });
    if (!response.ok) {
      throw new Error(`API error: ${response.status}`);
    }
  }
}

export function createApiClient(baseUrl: string = API_BASE): AloudApiClient {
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

  return {
    player: {
      getState: () => http.get('/player/state'),
      play: () => http.post('/player/play'),
      pause: () => http.post('/player/pause'),
      stop: () => http.post('/player/stop'),
      seek: (position) => http.post('/player/seek', { position }),
      setVolume: (volume) => http.post('/player/volume', { volume }),
      playTrack: (trackId) => http.post('/player/play-track', { trackId }),
      subscribeState: (callback) => subscribe('player.state', callback),
    },
    queue: {
      getQueue: () => http.get('/queue'),
      addToQueue: (trackId) => http.post('/queue/add', { trackId }),
      removeFromQueue: (queueItemId) => http.delete(`/queue/${queueItemId}`),
      clearQueue: () => http.delete('/queue'),
      reorderQueue: (itemIds) => http.post('/queue/reorder', { itemIds }),
      subscribeQueue: (callback) => subscribe('queue', callback),
    },
    search: {
      search: (query, limit = 20) => http.get(`/search?q=${encodeURIComponent(query)}&limit=${limit}`),
    },
    timeMachine: {
      getHistory: (year, month) => http.get(`/time-machine/${year}/${month}`),
      getDayDetail: (date) => http.get(`/time-machine/day/${date}`),
      playTaste: (date) => http.post('/time-machine/play-taste', { date }),
    },
    parallelLives: {
      getVersions: (trackId) => http.get(`/parallel-lives/${trackId}`),
      switchToVersion: (versionId) => http.post('/parallel-lives/switch', { versionId }),
      previewVersion: (versionId) => http.post('/parallel-lives/preview', { versionId }),
    },
    fileEngine: {
      getEngineState: () => http.get('/engine/state'),
      switchEngine: (engine) => http.post('/engine/switch', { engine }),
      getDeckState: (deck) => http.get(`/deck/${deck}/state`),
      getMixerState: () => http.get('/mixer/state'),
      loadToDeck: (deck, filePath) => http.post(`/deck/${deck}/load`, { filePath }),
      unloadDeck: (deck) => http.post(`/deck/${deck}/unload`),
      playDeck: (deck) => http.post(`/deck/${deck}/play`),
      pauseDeck: (deck) => http.post(`/deck/${deck}/pause`),
      seekDeck: (deck, position) => http.post(`/deck/${deck}/seek`, { position }),
      setPitch: (deck, pitch) => http.post(`/deck/${deck}/pitch`, { pitch }),
      setDeckVolume: (deck, volume) => http.post(`/deck/${deck}/volume`, { volume }),
      setEq: (deck, band, value) => http.post(`/deck/${deck}/eq`, { band, value }),
      setFilter: (deck, value) => http.post(`/deck/${deck}/filter`, { value }),
      setCue: (deck, cueId, position) => http.post(`/deck/${deck}/cue`, { cueId, position }),
      triggerCue: (deck, cueId) => http.post(`/deck/${deck}/trigger-cue`, { cueId }),
      setCrossfader: (value) => http.post('/mixer/crossfader', { value }),
      setMasterVolume: (value) => http.post('/mixer/master-volume', { value }),
      setCueVolume: (value) => http.post('/mixer/cue-volume', { value }),
      setCueMix: (value) => http.post('/mixer/cue-mix', { value }),
      setSync: (deck, enabled) => http.post(`/deck/${deck}/sync`, { enabled }),
      nudge: (deck, direction) => http.post(`/deck/${deck}/nudge`, { direction }),
      subscribeDeckState: (deck, callback) => subscribe(`deck.${deck}.state`, callback),
      subscribeMixerState: (callback) => subscribe('mixer.state', callback),
      subscribeEngineState: (callback) => subscribe('engine.state', callback),
    },
    structure: {
      getStructure: (trackId) => http.get(`/structure/${trackId}`),
      getPartners: (trackId) => http.get(`/structure/${trackId}/partners`),
      getWaveform: (trackId) => http.get(`/waveform/${trackId}`),
      getBeatGrid: (trackId) => http.get(`/beatgrid/${trackId}`),
      confirmFileMatch: (trackId, filePath) => http.post('/structure/confirm-file', { trackId, filePath }),
    },
  };
}
