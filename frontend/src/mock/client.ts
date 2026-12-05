import type { AloudApiClient } from '@/api/client';
import type {
  PlaybackState,
  QueueItem,
  DeckState,
  MixerState,
  EngineState,
  Track,
} from '@/types';
import type { OfficialTrackDto } from '@/api/contracts';
import {
  ApiRequestError,
  OFFICIAL_IMPORT_NEXT_STEP,
  OFFICIAL_IMPORT_PENDING,
  OFFICIAL_TRACK_UNPLAYABLE_NOTICE,
} from '@/api/http';
import {
  MOCK_TRACKS,
  MOCK_TRACK_VERSIONS,
  MOCK_STRUCTURE,
  MOCK_PARTNERS,
  MOCK_WAVEFORMS,
  MOCK_BEATGRIDS,
  createMockPlaybackState,
  createMockQueue,
  createMockDayHistory,
  createMockMonthHistory,
  createMockDeckState,
  createMockMixerState,
  createMockEngineState,
} from './data';

type Callback<T> = (data: T) => void;

class MockState {
  playbackState: PlaybackState;
  queue: QueueItem[];
  deckA: DeckState;
  deckB: DeckState;
  mixer: MixerState;
  engine: EngineState;
  
  private playbackListeners = new Set<Callback<PlaybackState>>();
  private queueListeners = new Set<Callback<QueueItem[]>>();
  private deckAListeners = new Set<Callback<DeckState>>();
  private deckBListeners = new Set<Callback<DeckState>>();
  private mixerListeners = new Set<Callback<MixerState>>();
  private engineListeners = new Set<Callback<EngineState>>();
  
  private playbackInterval?: ReturnType<typeof setInterval>;
  private deckAInterval?: ReturnType<typeof setInterval>;
  private deckBInterval?: ReturnType<typeof setInterval>;

  constructor() {
    this.playbackState = createMockPlaybackState();
    this.queue = createMockQueue();
    this.deckA = createMockDeckState('A');
    this.deckB = createMockDeckState('B');
    this.mixer = createMockMixerState();
    this.engine = createMockEngineState();
    
    this.startPlaybackSimulation();
  }

  private startPlaybackSimulation() {
    this.playbackInterval = setInterval(() => {
      if (this.playbackState.isPlaying && this.playbackState.currentTrack) {
        this.playbackState = {
          ...this.playbackState,
          position: Math.min(
            this.playbackState.position + 0.1,
            this.playbackState.duration
          ),
        };
        this.notifyPlayback();
      }
    }, 100);
  }

  startDeckSimulation(deck: 'A' | 'B') {
    const intervalKey = deck === 'A' ? 'deckAInterval' : 'deckBInterval';
    if (this[intervalKey]) return;
    
    this[intervalKey] = setInterval(() => {
      const deckState = deck === 'A' ? this.deckA : this.deckB;
      if (deckState.isPlaying && deckState.track) {
        const newPosition = deckState.position + 0.1;
        if (newPosition >= deckState.track.duration) {
          if (deck === 'A') {
            this.deckA = { ...this.deckA, position: 0, isPlaying: false };
          } else {
            this.deckB = { ...this.deckB, position: 0, isPlaying: false };
          }
        } else {
          if (deck === 'A') {
            this.deckA = { ...this.deckA, position: newPosition };
          } else {
            this.deckB = { ...this.deckB, position: newPosition };
          }
        }
        this.notifyDeck(deck);
      }
    }, 100);
  }

  subscribePlayback(cb: Callback<PlaybackState>) {
    this.playbackListeners.add(cb);
    cb(this.playbackState);
    return () => this.playbackListeners.delete(cb);
  }

  subscribeQueue(cb: Callback<QueueItem[]>) {
    this.queueListeners.add(cb);
    cb(this.queue);
    return () => this.queueListeners.delete(cb);
  }

  subscribeDeck(deck: 'A' | 'B', cb: Callback<DeckState>) {
    const listeners = deck === 'A' ? this.deckAListeners : this.deckBListeners;
    listeners.add(cb);
    cb(deck === 'A' ? this.deckA : this.deckB);
    return () => listeners.delete(cb);
  }

  subscribeMixer(cb: Callback<MixerState>) {
    this.mixerListeners.add(cb);
    cb(this.mixer);
    return () => this.mixerListeners.delete(cb);
  }

  subscribeEngine(cb: Callback<EngineState>) {
    this.engineListeners.add(cb);
    cb(this.engine);
    return () => this.engineListeners.delete(cb);
  }

  private notifyPlayback() {
    this.playbackListeners.forEach(cb => cb(this.playbackState));
  }

  private notifyQueue() {
    this.queueListeners.forEach(cb => cb(this.queue));
  }

  private notifyDeck(deck: 'A' | 'B') {
    const listeners = deck === 'A' ? this.deckAListeners : this.deckBListeners;
    const state = deck === 'A' ? this.deckA : this.deckB;
    listeners.forEach(cb => cb(state));
  }

  private notifyMixer() {
    this.mixerListeners.forEach(cb => cb(this.mixer));
  }

  private notifyEngine() {
    this.engineListeners.forEach(cb => cb(this.engine));
  }

  updatePlayback(updates: Partial<PlaybackState>) {
    this.playbackState = { ...this.playbackState, ...updates };
    this.notifyPlayback();
  }

  updateQueue(queue: QueueItem[]) {
    this.queue = queue;
    this.notifyQueue();
  }

  updateDeck(deck: 'A' | 'B', updates: Partial<DeckState>) {
    if (deck === 'A') {
      this.deckA = { ...this.deckA, ...updates };
    } else {
      this.deckB = { ...this.deckB, ...updates };
    }
    this.notifyDeck(deck);
  }

  updateMixer(updates: Partial<MixerState>) {
    this.mixer = { ...this.mixer, ...updates };
    this.notifyMixer();
  }

  updateEngine(updates: Partial<EngineState>) {
    this.engine = { ...this.engine, ...updates };
    this.notifyEngine();
  }

  loadTrackToDeck(deck: 'A' | 'B', track: Track) {
    const waveformData = MOCK_WAVEFORMS[track.id];
    const gridData = MOCK_BEATGRIDS[track.id];
    this.updateDeck(deck, {
      track,
      position: 0,
      isPlaying: false,
      bpm: track.bpm || 0,
      waveformData,
      gridData,
      cuePoints: [
        { id: 1, position: 0, color: '#ef4444' },
        { id: 2, position: 18, color: '#f97316' },
        { id: 3, position: 52, color: '#eab308' },
        { id: 4, position: 108, color: '#22c55e' },
        { id: 5, position: 136, color: '#3b82f6' },
        { id: 6, position: 180, color: '#8b5cf6' },
      ],
      activeCues: [1, 3, 5],
    });
    this.startDeckSimulation(deck);
  }
}

const mockState = new MockState();
let mockLoggedIn = false;
let mockLoginPollsLeft = 0;
let mockQrData = '';
const authListeners = new Set<(status: ReturnType<typeof mockAuthStatus>) => void>();

function mockAuthStatus() {
  return {
    loggedIn: mockLoggedIn,
    credentialsConfigured: true,
    keychainState: 'ready' as const,
    nickname: mockLoggedIn ? '预览' : undefined,
    user: mockLoggedIn
      ? { userId: 1, nickname: '预览', vipType: 0 }
      : null,
  };
}

function emitAuth() {
  const status = mockAuthStatus();
  authListeners.forEach((listener) => listener(status));
}

/** Deterministic stand-in for the official `qrDataUrl`. Not the design placeholder. */
function mockQrDataUrl(): string {
  const cells = 21;
  let rects = '';
  for (let y = 0; y < cells; y += 1) {
    for (let x = 0; x < cells; x += 1) {
      const finder =
        (x < 7 && y < 7) || (x > 13 && y < 7) || (x < 7 && y > 13);
      const on = finder || ((x * 3 + y * 5) % 4 === 0);
      if (on) rects += `<rect x="${x}" y="${y}" width="1" height="1"/>`;
    }
  }
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${cells} ${cells}" shape-rendering="crispEdges">` +
    `<rect width="${cells}" height="${cells}" fill="#fff"/>` +
    `<g fill="#161412">${rects}</g></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

function mockQrPending() {
  return {
    state: 'qrPending' as const,
    qrDataUrl: mockQrData,
    qrKey: 'mock-qr',
    expiresAt: new Date(Date.now() + 120_000).toISOString(),
    loginUrl: 'https://music.163.com',
  };
}

function delay(ms: number = 50): Promise<void> {
  return new Promise(resolve => setTimeout(resolve, ms));
}

export function createMockApiClient(): AloudApiClient {
  /** Opt-in only via NEXT_PUBLIC_USE_MOCK=true — not the live path. */
  return {
    readiness: {
      coreReachable: async () => true,
      listenReachable: async () => true,
      fileEngineReachable: async () => true,
    },
    auth: {
      getStatus: async () => mockAuthStatus(),
      startLogin: async () => {
        mockLoginPollsLeft = 4;
        mockQrData = mockQrDataUrl();
        return mockQrPending();
      },
      waitLogin: async () => {
        if (mockLoginPollsLeft > 0) {
          mockLoginPollsLeft -= 1;
          return mockQrPending();
        }
        mockLoggedIn = true;
        emitAuth();
        return {
          state: 'success' as const,
          user: { userId: 1, nickname: '预览', vipType: 0 },
        };
      },
      logout: async () => {
        mockLoggedIn = false;
        mockLoginPollsLeft = 0;
      },
      configureCredentials: async () => ({
        credentialsConfigured: true,
        keychainState: 'ready' as const,
      }),
      probeCredentials: async () => ({
        credentialsConfigured: true,
        keychainState: 'ready' as const,
      }),
      subscribeStatus: (callback) => {
        authListeners.add(callback);
        queueMicrotask(() => {
          if (authListeners.has(callback)) callback(mockAuthStatus());
        });
        return () => {
          authListeners.delete(callback);
        };
      },
    },
    library: {
      listAssets: async () => MOCK_TRACKS.filter((t) => t.fileConfirmed),
      resolveSource: async (trackId) => {
        const track = MOCK_TRACKS.find((t) => t.id === trackId);
        return {
          canHandoffToFile: Boolean(track?.fileConfirmed),
          localAsset: track?.fileConfirmed
            ? {
                id: track.id,
                filename: track.filePath || track.title,
                title: track.title,
                artist: track.artist,
                durationMs: track.duration * 1000,
                format: 'flac',
                fileExists: true,
              }
            : undefined,
          pendingMatches: [],
        };
      },
      importFiles: async () => undefined,
      importFolder: async () => undefined,
      confirmMatch: async () => undefined,
      pickAndImportFiles: async () => [],
    },
    playback: {
      getLayer: async () => ({
        activeLayer: mockState.engine.activeEngine,
        handoffState: 'idle',
        officialAvailable: true,
        fileAvailable: true,
      }),
      handoffToFile: async () => {
        mockState.updateEngine({ activeEngine: 'file', switching: false });
      },
      handoffToOfficial: async () => {
        mockState.updateEngine({ activeEngine: 'official', switching: false });
      },
      subscribeLayer: (callback) => {
        callback({
          activeLayer: mockState.engine.activeEngine,
          handoffState: 'idle',
          officialAvailable: true,
          fileAvailable: true,
        });
        return () => undefined;
      },
      subscribeEngineSwitching: () => () => undefined,
    },
    player: {
      getState: async () => {
        await delay();
        return mockState.playbackState;
      },
      play: async () => {
        await delay();
        mockState.updatePlayback({ isPlaying: true });
      },
      pause: async () => {
        await delay();
        mockState.updatePlayback({ isPlaying: false });
      },
      stop: async () => {
        await delay();
        mockState.updatePlayback({ isPlaying: false, position: 0 });
      },
      seek: async (position) => {
        await delay();
        mockState.updatePlayback({ position });
      },
      next: async () => {
        await delay();
        const upcoming = mockState.queue.find(
          (item) => item.track.id !== mockState.playbackState.currentTrack?.id
        );
        if (!upcoming || upcoming.track.playable === false) return;
        mockState.updatePlayback({
          currentTrack: upcoming.track,
          isPlaying: true,
          position: 0,
          duration: upcoming.track.duration,
        });
      },
      previous: async () => {
        await delay();
        mockState.updatePlayback({ position: 0, isPlaying: true });
      },
      setVolume: async (volume) => {
        await delay();
        mockState.updatePlayback({ volume });
      },
      playTrack: async (trackId) => {
        await delay();
        const track = MOCK_TRACKS.find(t => t.id === trackId);
        if (!track || track.playable === false) return;
        mockState.updatePlayback({
          currentTrack: track,
          isPlaying: true,
          position: 0,
          duration: track.duration,
        });
      },
      subscribeState: (callback) => mockState.subscribePlayback(callback),
    },
    queue: {
      getQueue: async () => {
        await delay();
        return mockState.queue;
      },
      addToQueue: async (trackId) => {
        await delay();
        const track = MOCK_TRACKS.find(t => t.id === trackId);
        if (track?.playable === false) {
          throw new ApiRequestError(403, {
            code: 'PLAYBACK_TRACK_UNAVAILABLE',
            message: OFFICIAL_TRACK_UNPLAYABLE_NOTICE,
          });
        }
        if (track) {
          const newItem: QueueItem = {
            id: `queue-${Date.now()}`,
            track,
            addedAt: Date.now(),
          };
          mockState.updateQueue([...mockState.queue, newItem]);
        }
      },
      removeFromQueue: async (queueItemId) => {
        await delay();
        mockState.updateQueue(mockState.queue.filter(q => q.id !== queueItemId));
      },
      clearQueue: async () => {
        await delay();
        mockState.updateQueue([]);
      },
      reorderQueue: async (itemIds) => {
        await delay();
        const reordered = itemIds
          .map(id => mockState.queue.find(q => q.id === id))
          .filter(Boolean) as QueueItem[];
        mockState.updateQueue(reordered);
      },
      replaceQueue: async (trackIds) => {
        await delay();
        const items: QueueItem[] = trackIds
          .map((id, index) => {
            const track = MOCK_TRACKS.find((t) => t.id === id);
            if (!track) return null;
            return {
              id: `queue-${index}-${Date.now()}`,
              track,
              addedAt: Date.now(),
            } as QueueItem;
          })
          .filter(Boolean) as QueueItem[];
        mockState.updateQueue(items);
      },
      subscribeQueue: (callback) => mockState.subscribeQueue(callback),
    },
    search: {
      search: async (query, limit = 20) => {
        await delay(200);
        if (!mockLoggedIn) {
          throw new ApiRequestError(401, {
            code: 'AUTH_NOT_LOGGED_IN',
            message: 'Please log in to access the official catalog',
          });
        }
        const q = query.toLowerCase();
        if (q === 'quota') {
          throw new ApiRequestError(403, {
            code: 'QUOTA_EXCEEDED',
            message: '额度用完，稍后再试，或改听已导入的文件。',
          });
        }
        if (q === 'expired') {
          throw new ApiRequestError(401, {
            code: 'AUTH_SESSION_EXPIRED',
            message: 'Session expired',
          });
        }
        const filtered = MOCK_TRACKS.filter(
          t => t.title.toLowerCase().includes(q) || t.artist.toLowerCase().includes(q)
        ).map((track) => ({ ...track, playable: track.playable !== false }));
        const unplayable: Track = {
          id: 'track-unplayable',
          title: '版权样本',
          artist: '不可播',
          album: '试听',
          duration: 180,
          source: 'netease',
          hasFile: false,
          fileConfirmed: false,
          playable: false,
          unavailableReason: 'Track is not visible/playable on the official catalog',
        };
        const tracks: Track[] = filtered.slice(0, limit);
        if (tracks.length > 0 && (unplayable.title.includes(query) || q.length > 0)) {
          tracks.push(unplayable);
        }
        return {
          tracks,
          hasMore: filtered.length > limit,
          total: tracks.length,
        };
      },
      listPlaylists: async () => {
        await delay();
        if (!mockLoggedIn) {
          throw new ApiRequestError(401, {
            code: 'AUTH_NOT_LOGGED_IN',
            message: 'Please log in to access the official catalog',
          });
        }
        return {
          playlists: [
            {
              id: 'mock-created-1',
              name: '夜窗',
              kind: 'created' as const,
              trackCount: MOCK_TRACKS.length,
              creator: '预览',
            },
            {
              id: 'mock-collected-1',
              name: '收藏的安静',
              kind: 'collected' as const,
              trackCount: 2,
              creator: '陈予',
            },
          ],
        };
      },
      getPlaylistTracks: async (playlistId) => {
        await delay();
        if (!mockLoggedIn) {
          throw new ApiRequestError(401, {
            code: 'AUTH_NOT_LOGGED_IN',
            message: 'Please log in to access the official catalog',
          });
        }
        const tracks: OfficialTrackDto[] = MOCK_TRACKS.slice(0, 3).map((t, index) => ({
          id: { encryptedId: t.id, originalId: index + 1 },
          title: t.title,
          artist: t.artist,
          album: t.album,
          durationMs: t.duration * 1000,
          playable: true,
        }));
        tracks.push({
          id: { encryptedId: 'unplayabletrackid0000000000000000', originalId: 9 },
          title: '版权样本',
          artist: '不可播',
          album: '试听',
          durationMs: 180000,
          playable: false,
          unavailableReason: 'Track is not visible/playable on the official catalog',
        });
        return { playlistId, tracks };
      },
      dailyRecommend: async () => {
        await delay();
        if (!mockLoggedIn) {
          throw new ApiRequestError(401, {
            code: 'AUTH_NOT_LOGGED_IN',
            message: 'Please log in to access the official catalog',
          });
        }
        return {
          tracks: MOCK_TRACKS.map((t, index) => ({
            id: { encryptedId: t.id, originalId: index + 11 },
            title: t.title,
            artist: t.artist,
            album: t.album,
            durationMs: t.duration * 1000,
            playable: index !== 2,
            unavailableReason:
              index === 2
                ? 'Track is not visible/playable on the official catalog'
                : undefined,
          })),
        };
      },
      getLyrics: async (officialId) => {
        await delay();
        if (!mockLoggedIn) {
          throw new ApiRequestError(401, {
            code: 'AUTH_NOT_LOGGED_IN',
            message: 'Please log in to access the official catalog',
          });
        }
        const lines = Array.from({ length: 18 }, (_, index) => {
          const second = String(index * 4).padStart(2, '0');
          return `[00:${second}.000] 北窗第 ${index + 1} 行`;
        });
        return {
          trackId: officialId,
          lyrics: lines.join('\n'),
          translatedLyrics: 'a north window\nstill open',
        };
      },
    },
    timeMachine: {
      getYears: async () => [2026, 2025, 2024],
      getMonths: async (year) => {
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
      },
      getHistory: async (year, month) => {
        await delay(100);
        return createMockMonthHistory(year, month);
      },
      getDayDetail: async (date) => {
        await delay();
        return createMockDayHistory(date);
      },
      playTaste: async (date) => {
        await delay(100);
        const day = createMockDayHistory(date);
        const officialTracks = day.records.filter(r => r.source === 'official');
        if (officialTracks.length === 0) {
          return {
            queue: [],
            canPlay: false,
            code: 'NO_OFFICIAL_PLAYABLE',
            reason: '这一天记下的歌，还没有能在干净壳里播放的。可以先看记录，或把已有文件放到 After Hours。',
          };
        }
        const queue: QueueItem[] = officialTracks.map((r, i) => ({
          id: `taste-${i}`,
          track: r.track,
          addedAt: Date.now(),
        }));
        return { queue, canPlay: true };
      },
      getRelationship: async () => null,
    },
    parallelLives: {
      getVersions: async (query) => {
        await delay();
        const id =
          typeof query === 'string'
            ? query
            : query.recordingId || query.workId || '';
        return MOCK_TRACK_VERSIONS.filter(
          (v) => v.trackId === id || v.id === id
        );
      },
      switchToVersion: async () => {
        await delay(100);
      },
      previewVersion: async () => {
        await delay(100);
      },
      loadVersionToDeck: async () => {
        await delay(100);
      },
      getStats: async (query) => ({
        workId: query.workId || null,
        fileId: query.fileId || null,
        listenCount: 0,
        lastHeardAt: null,
      }),
    },
    listen: {
      scrobble: async () => {
        await delay();
      },
      officialImport: async () => {
        throw new ApiRequestError(501, {
          code: OFFICIAL_IMPORT_PENDING,
          message: OFFICIAL_IMPORT_NEXT_STEP,
        });
      },
    },
    fileEngine: {
      getEngineState: async () => {
        await delay();
        return mockState.engine;
      },
      getRawEngineState: async () => null,
      switchEngine: async (engine) => {
        await delay(200);
        mockState.updateEngine({ activeEngine: engine, switching: false });
      },
      getDeckState: async (deck) => {
        await delay();
        return deck === 'A' ? mockState.deckA : mockState.deckB;
      },
      getMixerState: async () => {
        await delay();
        return mockState.mixer;
      },
      loadToDeck: async (deck, filePath) => {
        await delay(300);
        const track = MOCK_TRACKS.find(
          (t) => t.filePath === filePath || t.id === filePath
        );
        if (track) {
          mockState.loadTrackToDeck(deck, track);
        }
      },
      unloadDeck: async (deck) => {
        await delay();
        mockState.updateDeck(deck, {
          track: null,
          position: 0,
          isPlaying: false,
          waveformData: undefined,
          gridData: undefined,
          cuePoints: [],
          activeCues: [],
        });
      },
      playDeck: async (deck) => {
        await delay();
        mockState.updateDeck(deck, { isPlaying: true });
      },
      pauseDeck: async (deck) => {
        await delay();
        mockState.updateDeck(deck, { isPlaying: false });
      },
      seekDeck: async (deck, position) => {
        await delay();
        mockState.updateDeck(deck, { position });
      },
      setPitch: async (deck, pitch) => {
        await delay();
        const state = deck === 'A' ? mockState.deckA : mockState.deckB;
        const baseBpm = state.track?.bpm || 100;
        const newBpm = baseBpm * (1 + pitch / 100);
        mockState.updateDeck(deck, { pitch, bpm: newBpm });
      },
      setDeckVolume: async (deck, volume) => {
        await delay();
        mockState.updateDeck(deck, { volume });
      },
      setEq: async (deck, band, value) => {
        await delay();
        const key = `eq${band.charAt(0).toUpperCase() + band.slice(1)}` as 'eqHigh' | 'eqMid' | 'eqLow';
        mockState.updateDeck(deck, { [key]: value });
      },
      setFilter: async (deck, value) => {
        await delay();
        mockState.updateDeck(deck, { filter: value });
      },
      setCue: async (deck, cueId, position) => {
        await delay();
        const state = deck === 'A' ? mockState.deckA : mockState.deckB;
        const cuePoints = state.cuePoints.map(c =>
          c.id === cueId ? { ...c, position } : c
        );
        mockState.updateDeck(deck, { cuePoints });
      },
      triggerCue: async (deck, cueId) => {
        await delay();
        const state = deck === 'A' ? mockState.deckA : mockState.deckB;
        const cue = state.cuePoints.find(c => c.id === cueId);
        if (cue) {
          mockState.updateDeck(deck, { position: cue.position });
        }
      },
      setCrossfader: async (value) => {
        await delay();
        mockState.updateMixer({ crossfader: value });
      },
      setMasterVolume: async (value) => {
        await delay();
        mockState.updateMixer({ masterVolume: value });
      },
      setCueVolume: async (value) => {
        await delay();
        mockState.updateMixer({ cueVolume: value });
      },
      setCueMix: async (value) => {
        await delay();
        mockState.updateMixer({ cueMix: value });
      },
      setSync: async () => {
        await delay();
      },
      nudge: async (deck, direction) => {
        await delay();
        const state = deck === 'A' ? mockState.deckA : mockState.deckB;
        const delta = direction === 'forward' ? 0.05 : -0.05;
        mockState.updateDeck(deck, {
          position: Math.max(0, state.position + delta),
        });
      },
      jog: async (deck, displacementMs) => {
        await delay();
        const state = deck === 'A' ? mockState.deckA : mockState.deckB;
        mockState.updateDeck(deck, {
          position: Math.max(0, state.position + displacementMs / 1000),
        });
      },
      createSession: async () => {
        await delay();
      },
      getCurrentSession: async () => null,
      preserveSession: async () => {
        await delay();
      },
      resumeSession: async () => {
        await delay();
      },
      getPartners: async () => {
        await delay();
        return MOCK_PARTNERS;
      },
      subscribeDeckState: (deck, callback) => mockState.subscribeDeck(deck, callback),
      subscribeMixerState: (callback) => mockState.subscribeMixer(callback),
      subscribeEngineState: (callback) => mockState.subscribeEngine(callback),
    },
    structure: {
      getStructure: async (trackId) => {
        await delay();
        if (trackId === 'track-1') return MOCK_STRUCTURE;
        return null;
      },
      getPartners: async () => {
        await delay();
        return MOCK_PARTNERS;
      },
      getWaveform: async (trackId) => {
        await delay();
        return MOCK_WAVEFORMS[trackId] || null;
      },
      getBeatGrid: async (trackId) => {
        await delay();
        return MOCK_BEATGRIDS[trackId] || null;
      },
      confirmFileMatch: async () => {
        await delay();
      },
    },
  };
}

export { mockState };
