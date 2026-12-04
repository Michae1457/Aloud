import type {
  Track,
  TrackVersion,
  QueueItem,
  PlaybackState,
  TrackStructure,
  DayHistory,
  ListeningRecord,
  DeckState,
  MixerState,
  PartnerTrack,
  WaveformData,
  BeatGridData,
  EngineState,
} from '@/types';

export const MOCK_TRACKS: Track[] = [
  {
    id: 'track-1',
    title: '北窗',
    artist: '陈予',
    album: '录音室版',
    coverUrl: '/mock/covers/beichuang.jpg',
    duration: 243,
    bpm: 96.0,
    key: '8A',
    source: 'netease',
    sourceId: 'ne-12345',
    hasFile: true,
    fileConfirmed: true,
    filePath: '/music/陈予 - 北窗.flac',
  },
  {
    id: 'track-2',
    title: '旧自行车',
    artist: '河岸',
    album: '河岸',
    coverUrl: '/mock/covers/jiuzixingche.jpg',
    duration: 287,
    bpm: 96.4,
    key: '9A',
    source: 'netease',
    sourceId: 'ne-23456',
    hasFile: true,
    fileConfirmed: true,
    filePath: '/music/河岸 - 旧自行车.flac',
  },
  {
    id: 'track-3',
    title: '夜班车',
    artist: '南口',
    album: '夜班车',
    coverUrl: '/mock/covers/yebanke.jpg',
    duration: 265,
    bpm: 118,
    key: '5A',
    source: 'netease',
    sourceId: 'ne-34567',
    // Candidate local match — needs on-canvas confirm before treated as 文件
    hasFile: true,
    fileConfirmed: false,
    filePath: '/music/南口 - 夜班车.flac',
  },
  {
    id: 'track-4',
    title: '潮退以后',
    artist: '林可',
    album: '潮退以后',
    coverUrl: '/mock/covers/chaotui.jpg',
    duration: 312,
    bpm: 88,
    key: '11B',
    source: 'netease',
    sourceId: 'ne-45678',
    hasFile: true,
    fileConfirmed: true,
    filePath: '/music/林可 - 潮退以后.flac',
  },
];

export const MOCK_TRACK_VERSIONS: TrackVersion[] = [
  {
    id: 'version-1',
    trackId: 'track-1',
    title: '北窗',
    artist: '陈予',
    versionType: 'studio',
    versionLabel: '录音室版',
    year: 2023,
    source: 'netease',
    coverUrl: '/mock/covers/beichuang.jpg',
    listenAction: 'switch_in_shell',
  },
  {
    id: 'version-2',
    trackId: 'track-1',
    title: '北窗（Live at 南岸）',
    artist: '陈予',
    versionType: 'live',
    versionLabel: '现场',
    year: 2024,
    source: 'netease',
    coverUrl: '/mock/covers/beichuang-live.jpg',
    listenAction: 'preview_leave_deck',
  },
  {
    id: 'version-3',
    trackId: 'track-1',
    title: '北窗 · Midnight Remix',
    artist: '陈予',
    versionType: 'remix',
    versionLabel: 'Remix',
    year: 2024,
    source: 'netease',
    coverUrl: '/mock/covers/beichuang-remix.jpg',
    listenAction: 'load_to_deck',
  },
  {
    id: 'version-4',
    trackId: 'track-1',
    title: '北窗（翻唱）',
    artist: '翻唱',
    versionType: 'cover',
    year: 2024,
    source: 'other',
    listenAction: 'none',
    actionReason: '这库里暂无',
  },
  {
    id: 'version-5',
    trackId: 'track-1',
    title: '北窗（日语版）',
    artist: '陈予',
    versionType: 'other',
    year: 2024,
    source: 'other',
    listenAction: 'none',
    actionReason: '在 xx 可听',
  },
];

export const MOCK_STRUCTURE: TrackStructure = {
  trackId: 'track-1',
  sections: [
    { id: 's1', label: '前奏', startTime: 0, endTime: 18, type: 'intro' },
    { id: 's2', label: '主歌', startTime: 18, endTime: 52, type: 'verse' },
    { id: 's3', label: '副歌', startTime: 52, endTime: 108, type: 'chorus' },
    { id: 's4', label: '桥段', startTime: 108, endTime: 136, type: 'bridge' },
    { id: 's5', label: '副歌', startTime: 136, endTime: 243, type: 'chorus' },
  ],
  bpm: 96.0,
  key: '8A',
  timeSignature: '4/4',
};

export const MOCK_PARTNERS: PartnerTrack[] = [
  {
    track: MOCK_TRACKS[1],
    matchReason: 'BPM 接近，且你有文件，补上后可直接放到 B 盘。',
    canLoadToDeck: true,
  },
  {
    track: MOCK_TRACKS[2],
    matchReason: '同一时期常听，调性相投。添加文件后才能放到 B 盘。',
    canLoadToDeck: false,
    loadBlockReason: '添加文件后才能放到 B 盘',
  },
  {
    track: MOCK_TRACKS[3],
    matchReason: '拍感接近，你有文件，适合做第一次按乐句切换。',
    canLoadToDeck: true,
  },
];

function generateWaveformData(duration: number): WaveformData {
  const sampleRate = 100;
  const numSamples = Math.floor(duration * sampleRate);
  const peaks: number[] = [];
  for (let i = 0; i < numSamples; i++) {
    const t = i / numSamples;
    const base = 0.3 + Math.sin(t * Math.PI) * 0.3;
    const variation = Math.random() * 0.4;
    peaks.push(Math.min(1, base + variation));
  }
  return { peaks, duration, sampleRate };
}

function generateBeatGrid(duration: number, bpm: number): BeatGridData {
  const beatInterval = 60 / bpm;
  const beats: number[] = [];
  for (let t = 0; t < duration; t += beatInterval) {
    beats.push(t);
  }
  return { beats, bpm, offset: 0 };
}

export const MOCK_WAVEFORMS: Record<string, WaveformData> = {
  'track-1': generateWaveformData(243),
  'track-2': generateWaveformData(287),
  'track-3': generateWaveformData(265),
  'track-4': generateWaveformData(312),
};

export const MOCK_BEATGRIDS: Record<string, BeatGridData> = {
  'track-1': generateBeatGrid(243, 96.0),
  'track-2': generateBeatGrid(287, 96.4),
  'track-3': generateBeatGrid(265, 118),
  'track-4': generateBeatGrid(312, 88),
};

export function createMockPlaybackState(): PlaybackState {
  return {
    isPlaying: true,
    currentTrack: MOCK_TRACKS[0],
    position: 86,
    duration: 243,
    volume: 0.8,
  };
}

export function createMockQueue(): QueueItem[] {
  return MOCK_TRACKS.map((track, index) => ({
    id: `queue-${index}`,
    track,
    addedAt: Date.now() - index * 60000,
  }));
}

export function createMockDayHistory(date: string): DayHistory {
  const [year, month, day] = date.split('-').map(Number);
  const d = new Date(year, month - 1, day);
  
  const records: ListeningRecord[] = [
    {
      id: `rec-${date}-1`,
      track: MOCK_TRACKS[0],
      playedAt: d.getTime() + 10 * 3600000,
      source: 'official',
      playCount: 11,
    },
    {
      id: `rec-${date}-2`,
      track: MOCK_TRACKS[1],
      playedAt: d.getTime() + 11 * 3600000,
      source: 'local',
      playCount: 6,
    },
    {
      id: `rec-${date}-3`,
      track: MOCK_TRACKS[2],
      playedAt: d.getTime() + 12 * 3600000,
      source: 'official',
      playCount: 4,
    },
  ];

  return {
    date,
    year,
    month,
    day,
    dayOfWeek: d.getDay(),
    records,
    hasOfficialRecords: records.some(r => r.source === 'official'),
  };
}

export function createMockMonthHistory(year: number, month: number): DayHistory[] {
  const daysInMonthCount = new Date(Date.UTC(year, month, 0)).getUTCDate();
  // Align mock "today" with Asia/Shanghai calendar used by Time Machine UI.
  const shanghai = new Intl.DateTimeFormat('en-CA', {
    timeZone: 'Asia/Shanghai',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(new Date());
  const todayY = Number(shanghai.find((p) => p.type === 'year')?.value);
  const todayM = Number(shanghai.find((p) => p.type === 'month')?.value);
  const todayD = Number(shanghai.find((p) => p.type === 'day')?.value);
  const days: DayHistory[] = [];

  for (let day = daysInMonthCount; day >= 1; day--) {
    const afterToday =
      year > todayY ||
      (year === todayY && month > todayM) ||
      (year === todayY && month === todayM && day > todayD);
    if (afterToday) continue;

    const date = `${year}-${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')}`;
    const dayOfWeek = new Date(Date.UTC(year, month - 1, day, 4, 0, 0)).getUTCDay();

    // Current Shanghai month stays empty so empty-day scanning is testable.
    // Older months get sparse placeholder rows for layout contrast only —
    // not the screenshot's November sample set written as a real ledger seed.
    const isCurrentMonth = year === todayY && month === todayM;
    const hasRecords = !isCurrentMonth && day % 7 === 2;
    if (hasRecords) {
      days.push(createMockDayHistory(date));
    } else {
      days.push({
        date,
        year,
        month,
        day,
        dayOfWeek,
        records: [],
        hasOfficialRecords: false,
      });
    }
  }

  return days;
}

export function createMockDeckState(deck: 'A' | 'B', track?: Track): DeckState {
  return {
    id: deck,
    track: track || null,
    isPlaying: false,
    position: 0,
    bpm: track?.bpm || 0,
    pitch: 0,
    volume: 1,
    eqHigh: 0,
    eqMid: 0,
    eqLow: 0,
    filter: 0,
    cuePoints: track ? [
      { id: 1, position: 0, color: '#ef4444' },
      { id: 2, position: 18, color: '#f97316' },
      { id: 3, position: 52, color: '#eab308' },
      { id: 4, position: 108, color: '#22c55e' },
      { id: 5, position: 136, color: '#3b82f6' },
      { id: 6, position: 180, color: '#8b5cf6' },
    ] : [],
    activeCues: track ? [1, 3, 5] : [],
    waveformData: track ? MOCK_WAVEFORMS[track.id] : undefined,
    gridData: track ? MOCK_BEATGRIDS[track.id] : undefined,
  };
}

export function createMockMixerState(): MixerState {
  return {
    crossfader: 0.5,
    masterVolume: 0.8,
    cueVolume: 0.6,
    cueMix: 0.5,
    deckA: {
      volume: 0.85,
      eqHigh: 0,
      eqMid: 0,
      eqLow: 0,
      filter: 0,
      cue: false,
    },
    deckB: {
      volume: 0.85,
      eqHigh: 0,
      eqMid: 0,
      eqLow: 0,
      filter: 0,
      cue: true,
    },
  };
}

export function createMockEngineState(): EngineState {
  return {
    activeEngine: 'official',
    switching: false,
  };
}
