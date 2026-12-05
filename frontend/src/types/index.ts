export type Source = 'netease' | 'file' | 'other';
export type SourceType = 'official' | 'local';

export interface Track {
  id: string;
  title: string;
  artist: string;
  album?: string;
  coverUrl?: string;
  duration: number;
  bpm?: number;
  key?: string;
  source: Source;
  sourceId?: string;
  hasFile: boolean;
  fileConfirmed: boolean;
  filePath?: string;
  /** On-disk name for a library asset. Used to match a picker token to a deck. */
  filename?: string;
  /**
   * Advisory catalog list signal. `false` may still be shown; do not hard-block
   * official play/queue — final entitlement is `ncm-cli play`.
   * Omitted on local files and older callers — those are not catalog-unplayable.
   */
  playable?: boolean;
  unavailableReason?: string;
}

export interface TrackVersion {
  id: string;
  trackId: string;
  title: string;
  artist: string;
  versionType: 'studio' | 'live' | 'remix' | 'cover' | 'other';
  versionLabel?: string;
  year?: number;
  source: Source;
  coverUrl?: string;
  listenAction: 'switch_in_shell' | 'preview_leave_deck' | 'load_to_deck' | 'none';
  actionReason?: string;
}

export interface QueueItem {
  id: string;
  track: Track;
  addedAt: number;
}

export interface PlaybackState {
  isPlaying: boolean;
  currentTrack: Track | null;
  position: number;
  duration: number;
  volume: number;
}

export interface StructureSection {
  id: string;
  label: string;
  startTime: number;
  endTime: number;
  type: 'intro' | 'verse' | 'chorus' | 'bridge' | 'outro' | 'drop' | 'breakdown' | 'other';
}

export interface TrackStructure {
  trackId: string;
  sections: StructureSection[];
  bpm: number;
  key: string;
  timeSignature: string;
}

export interface ListeningRecord {
  id: string;
  track: Track;
  playedAt: number;
  source: SourceType;
  playCount: number;
  workId?: string;
  recordingId?: string;
}

export interface DayHistory {
  date: string;
  year: number;
  month: number;
  day: number;
  dayOfWeek: number;
  records: ListeningRecord[];
  hasOfficialRecords: boolean;
}

export interface DeckState {
  id: 'A' | 'B';
  track: Track | null;
  isPlaying: boolean;
  position: number;
  bpm: number;
  pitch: number;
  volume: number;
  eqHigh: number;
  eqMid: number;
  eqLow: number;
  filter: number;
  cuePoints: CuePoint[];
  activeCues: number[];
  waveformData?: WaveformData;
  gridData?: BeatGridData;
}

export interface CuePoint {
  id: number;
  position: number;
  color: string;
  label?: string;
}

export interface WaveformData {
  peaks: number[];
  duration: number;
  sampleRate: number;
}

export interface BeatGridData {
  beats: number[];
  bpm: number;
  offset: number;
}

export interface MixerState {
  crossfader: number;
  masterVolume: number;
  cueVolume: number;
  cueMix: number;
  deckA: DeckChannelState;
  deckB: DeckChannelState;
}

export interface DeckChannelState {
  volume: number;
  eqHigh: number;
  eqMid: number;
  eqLow: number;
  filter: number;
  cue: boolean;
}

export interface PartnerTrack {
  track: Track;
  matchReason: string;
  canLoadToDeck: boolean;
  loadBlockReason?: string;
}

export type PlaybackEngine = 'official' | 'file';

export interface EngineState {
  activeEngine: PlaybackEngine;
  switching: boolean;
  switchError?: string;
}

export type Theme = 'ivory' | 'clay' | 'sage';

export interface SearchResult {
  tracks: Track[];
  hasMore: boolean;
  total: number;
}

export interface ApiError {
  code: string;
  message: string;
  recoveryAction?: string;
}
