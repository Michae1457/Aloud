import type {
  Track,
  QueueItem,
  PlaybackState,
  DayHistory,
  ListeningRecord,
  TrackVersion,
  DeckState,
  MixerState,
  EngineState,
  PartnerTrack,
  CuePoint,
  WaveformData,
  BeatGridData,
  SearchResult,
} from '@/types';
import type {
  OfficialTrackDto,
  OfficialPlayerStateDto,
  QueueStateDto,
  CatalogSearchResponseDto,
  AssetDto,
  ListenDayItemDto,
  ListenMonthDaysDto,
  ListenDayDetailDto,
  ListenVersionDto,
  FileEngineDeckDto,
  FileEngineStateDto,
  FilePartnerDto,
} from './contracts';

const CUE_COLORS = [
  '#ef4444',
  '#f97316',
  '#eab308',
  '#22c55e',
  '#3b82f6',
  '#8b5cf6',
  '#ec4899',
  '#14b8a6',
];

export function msToSeconds(ms: number | undefined | null): number {
  if (!ms || Number.isNaN(ms)) return 0;
  return ms / 1000;
}

export function secondsToMs(seconds: number): number {
  return Math.max(0, Math.round(seconds * 1000));
}

export function officialTrackToUi(
  track: OfficialTrackDto,
  extras?: Partial<Track>
): Track {
  return {
    id: track.id.encryptedId,
    title: track.title,
    artist: track.artist,
    album: track.album,
    coverUrl: track.coverUrl,
    duration: msToSeconds(track.durationMs),
    source: 'netease',
    sourceId: String(track.id.originalId),
    hasFile: extras?.hasFile ?? false,
    fileConfirmed: extras?.fileConfirmed ?? false,
    filePath: extras?.filePath,
    bpm: extras?.bpm,
    key: extras?.key,
    playable: extras?.playable ?? track.playable,
    unavailableReason: extras?.unavailableReason ?? track.unavailableReason,
  };
}

export function assetToTrack(asset: AssetDto): Track {
  return {
    id: asset.id,
    title: asset.title || asset.filename,
    artist: asset.artist || '未知艺人',
    album: asset.album,
    duration: msToSeconds(asset.durationMs),
    source: 'file',
    sourceId: asset.id,
    hasFile: asset.fileExists,
    fileConfirmed: asset.fileExists,
    filePath: asset.id,
    filename: asset.filename,
  };
}

export function mapOfficialPlayerState(
  dto: OfficialPlayerStateDto,
  fileExtras?: Partial<Track>
): PlaybackState {
  return {
    isPlaying: dto.state === 'playing' || dto.state === 'buffering',
    currentTrack: dto.currentTrack
      ? officialTrackToUi(dto.currentTrack, fileExtras)
      : null,
    position: msToSeconds(dto.positionMs),
    duration: msToSeconds(dto.durationMs || dto.currentTrack?.durationMs),
    volume: dto.volume,
  };
}

export function mapQueueState(dto: QueueStateDto): QueueItem[] {
  return dto.items.map((item) => ({
    id: item.queueId,
    track: officialTrackToUi(item.track),
    addedAt: Date.now(),
  }));
}

export function mapCatalogSearch(dto: CatalogSearchResponseDto): SearchResult {
  return {
    tracks: dto.tracks.map((t) => officialTrackToUi(t)),
    hasMore: dto.hasMore,
    total: dto.total,
  };
}

export function listenItemToRecord(item: ListenDayItemDto): ListeningRecord {
  const isFile = Boolean(item.fileId) && !item.officialId;
  return {
    id: `${item.recordingId}:${item.source}`,
    track: {
      id: item.encryptedId || item.recordingId,
      title: item.title,
      artist: item.artist,
      coverUrl: item.coverUrl || undefined,
      duration: 0,
      source: isFile ? 'file' : 'netease',
      sourceId: item.officialId || item.fileId || undefined,
      hasFile: Boolean(item.hasFile || item.fileId),
      fileConfirmed: Boolean(item.hasFile || item.fileId),
      filePath: item.fileId || undefined,
    },
    playedAt: Date.now(),
    source: item.source,
    playCount: item.listenCount || 1,
    workId: item.workId,
    recordingId: item.recordingId,
  };
}

export function mapMonthDays(dto: ListenMonthDaysDto): DayHistory[] {
  return dto.days.map((day) => {
    const [year, month, dayNum] = day.date.split('-').map(Number);
    const date = new Date(year, month - 1, dayNum);
    return {
      date: day.date,
      year,
      month,
      day: dayNum,
      dayOfWeek: date.getDay(),
      records: day.items.map(listenItemToRecord),
      hasOfficialRecords: day.items.some((i) => i.source === 'official'),
    };
  });
}

export function mapDayDetail(dto: ListenDayDetailDto): DayHistory {
  const [year, month, dayNum] = dto.date.split('-').map(Number);
  const date = new Date(year, month - 1, dayNum);
  return {
    date: dto.date,
    year,
    month,
    day: dayNum,
    dayOfWeek: date.getDay(),
    records: dto.top.map(listenItemToRecord),
    hasOfficialRecords: dto.playTasteAvailable || dto.top.some((i) => i.source === 'official'),
  };
}

const VERSION_LABELS: Record<string, string> = {
  studio: '录音室版',
  live: '现场',
  remix: 'Remix',
  cover: '翻唱',
  unknown: '其他',
  other: '其他',
};

export function mapListenVersion(
  version: ListenVersionDto,
  workId: string
): TrackVersion {
  const versionType =
    version.versionType === 'studio' ||
    version.versionType === 'live' ||
    version.versionType === 'remix' ||
    version.versionType === 'cover'
      ? version.versionType
      : 'other';

  let actionReason: string | undefined;
  if (version.listenAction === 'none') {
    if (version.availability === 'other_platform_placeholder') {
      actionReason = version.placeholderPlatform
        ? `在 ${version.placeholderPlatform} 可听`
        : '在其他平台可听';
    } else {
      actionReason = '这库里暂无';
    }
  }

  return {
    id: version.recordingId || `${workId}:${version.versionType}`,
    trackId: workId,
    title: version.title,
    artist: version.artist,
    versionType,
    versionLabel: VERSION_LABELS[version.versionType] || version.versionType,
    year: version.year ?? undefined,
    source: version.hasFile && !version.playableInOfficialShell ? 'file' : 'netease',
    listenAction: version.listenAction,
    actionReason,
  };
}

function mapHotCues(
  hotCues: FileEngineDeckDto['hotCues']
): { cuePoints: CuePoint[]; activeCues: number[] } {
  const cuePoints: CuePoint[] = Array.from({ length: 8 }, (_, i) => {
    const found = hotCues.find((c) => c.index === i + 1 || c.index === i);
    return {
      id: i + 1,
      position: found ? msToSeconds(found.positionMs) : 0,
      color: CUE_COLORS[i],
    };
  });
  const activeCues = cuePoints.filter((c) => c.position > 0).map((c) => c.id);
  return { cuePoints, activeCues };
}

export function mapFileDeck(
  deckId: 'A' | 'B',
  deck: FileEngineDeckDto
): DeckState {
  const { cuePoints, activeCues } = mapHotCues(deck.hotCues || []);
  const waveformData: WaveformData | undefined = deck.waveform?.peaks?.length
    ? {
        peaks: deck.waveform.peaks,
        duration: msToSeconds(deck.durationMs),
        sampleRate: deck.waveform.peaks.length,
      }
    : undefined;
  const gridData: BeatGridData | undefined = deck.waveform?.beatGrid?.length
    ? {
        beats: deck.waveform.beatGrid.map(msToSeconds),
        bpm: deck.bpm || 0,
        offset: deck.waveform.beatGrid[0]
          ? msToSeconds(deck.waveform.beatGrid[0])
          : 0,
      }
    : undefined;

  const track: Track | null = deck.fileId
    ? {
        id: deck.fileId,
        title: deck.title || '未命名',
        artist: deck.artist || '未知艺人',
        duration: msToSeconds(deck.durationMs),
        bpm: deck.bpm ?? undefined,
        key: deck.keyName || deck.key || undefined,
        source: 'file',
        sourceId: deck.fileId,
        hasFile: true,
        fileConfirmed: true,
        filePath: deck.fileId,
      }
    : null;

  return {
    id: deckId,
    track,
    isPlaying: deck.playing,
    position: msToSeconds(deck.positionMs),
    bpm: deck.bpm || 0,
    pitch: (deck.speed - 1) * 100,
    volume: deck.fader,
    eqHigh: deck.eq?.high ?? 0,
    eqMid: deck.eq?.mid ?? 0,
    eqLow: deck.eq?.low ?? 0,
    filter: deck.filter,
    cuePoints,
    activeCues,
    waveformData,
    gridData,
  };
}

export function mapFileMixer(state: FileEngineStateDto): MixerState {
  return {
    crossfader: state.crossfader,
    masterVolume: state.masterGain,
    cueVolume: 0.6,
    cueMix: state.cueMix,
    deckA: {
      volume: state.decks.A.fader,
      eqHigh: state.decks.A.eq?.high ?? 0,
      eqMid: state.decks.A.eq?.mid ?? 0,
      eqLow: state.decks.A.eq?.low ?? 0,
      filter: state.decks.A.filter,
      cue: state.decks.A.pfl,
    },
    deckB: {
      volume: state.decks.B.fader,
      eqHigh: state.decks.B.eq?.high ?? 0,
      eqMid: state.decks.B.eq?.mid ?? 0,
      eqLow: state.decks.B.eq?.low ?? 0,
      filter: state.decks.B.filter,
      cue: state.decks.B.pfl,
    },
  };
}

export function mapFileEngineState(state: FileEngineStateDto): EngineState {
  const activeEngine =
    state.layer === 'file' || state.fileSounding ? 'file' : 'official';
  return {
    activeEngine,
    switching: false,
  };
}

export function mapFilePartner(partner: FilePartnerDto): PartnerTrack {
  return {
    track: {
      id: partner.fileId,
      title: partner.title,
      artist: partner.artist,
      duration: 0,
      source: 'file',
      sourceId: partner.fileId,
      hasFile: partner.hasFile,
      fileConfirmed: partner.hasFile,
      filePath: partner.fileId,
    },
    matchReason: partner.reason,
    canLoadToDeck: partner.canLoadToDeck,
    loadBlockReason: partner.blockedLabel || undefined,
  };
}

export function emptyPlaybackState(): PlaybackState {
  return {
    isPlaying: false,
    currentTrack: null,
    position: 0,
    duration: 0,
    volume: 0.8,
  };
}

export function emptyDeck(id: 'A' | 'B'): DeckState {
  return {
    id,
    track: null,
    isPlaying: false,
    position: 0,
    bpm: 0,
    pitch: 0,
    volume: 1,
    eqHigh: 0,
    eqMid: 0,
    eqLow: 0,
    filter: 0,
    cuePoints: [],
    activeCues: [],
  };
}

export function emptyMixer(): MixerState {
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
      cue: false,
    },
  };
}
