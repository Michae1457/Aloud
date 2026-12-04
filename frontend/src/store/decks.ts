import { create } from 'zustand';
import type { DeckState, MixerState, Track, WaveformData, BeatGridData, CuePoint } from '@/types';

interface DecksStore {
  deckA: DeckState;
  deckB: DeckState;
  mixer: MixerState;
  syncEnabled: { A: boolean; B: boolean };
  masterDeck: 'A' | 'B' | null;
  
  setDeckState: (deck: 'A' | 'B', state: DeckState) => void;
  setMixerState: (state: MixerState) => void;
  updateDeck: (deck: 'A' | 'B', updates: Partial<DeckState>) => void;
  updateMixer: (updates: Partial<MixerState>) => void;
  loadTrack: (deck: 'A' | 'B', track: Track, waveform?: WaveformData, grid?: BeatGridData) => void;
  unloadTrack: (deck: 'A' | 'B') => void;
  setSync: (deck: 'A' | 'B', enabled: boolean) => void;
  setMasterDeck: (deck: 'A' | 'B' | null) => void;
  triggerCue: (deck: 'A' | 'B', cueId: number) => void;
  setCuePoint: (deck: 'A' | 'B', cue: CuePoint) => void;
}

const initialDeckState = (id: 'A' | 'B'): DeckState => ({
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
});

const initialMixerState: MixerState = {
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

export const useDecksStore = create<DecksStore>((set) => ({
  deckA: initialDeckState('A'),
  deckB: initialDeckState('B'),
  mixer: initialMixerState,
  syncEnabled: { A: false, B: false },
  masterDeck: null,

  setDeckState: (deck, state) => set(deck === 'A' ? { deckA: state } : { deckB: state }),
  
  setMixerState: (mixer) => set({ mixer }),
  
  updateDeck: (deck, updates) => set((s) => ({
    [deck === 'A' ? 'deckA' : 'deckB']: {
      ...(deck === 'A' ? s.deckA : s.deckB),
      ...updates,
    },
  })),
  
  updateMixer: (updates) => set((s) => ({
    mixer: { ...s.mixer, ...updates },
  })),
  
  loadTrack: (deck, track, waveform, grid) => set((s) => ({
    [deck === 'A' ? 'deckA' : 'deckB']: {
      ...(deck === 'A' ? s.deckA : s.deckB),
      track,
      position: 0,
      isPlaying: false,
      bpm: track.bpm || 0,
      waveformData: waveform,
      gridData: grid,
      cuePoints: [
        { id: 1, position: 0, color: '#ef4444' },
        { id: 2, position: 0, color: '#f97316' },
        { id: 3, position: 0, color: '#eab308' },
        { id: 4, position: 0, color: '#22c55e' },
        { id: 5, position: 0, color: '#3b82f6' },
        { id: 6, position: 0, color: '#8b5cf6' },
      ],
      activeCues: [],
    },
  })),
  
  unloadTrack: (deck) => set((s) => ({
    [deck === 'A' ? 'deckA' : 'deckB']: initialDeckState(deck),
  })),
  
  setSync: (deck, enabled) => set((s) => ({
    syncEnabled: { ...s.syncEnabled, [deck]: enabled },
  })),
  
  setMasterDeck: (masterDeck) => set({ masterDeck }),
  
  triggerCue: (deck, cueId) => set((s) => {
    const deckState = deck === 'A' ? s.deckA : s.deckB;
    const cue = deckState.cuePoints.find(c => c.id === cueId);
    if (!cue) return {};
    return {
      [deck === 'A' ? 'deckA' : 'deckB']: {
        ...deckState,
        position: cue.position,
      },
    };
  }),
  
  setCuePoint: (deck, cue) => set((s) => {
    const deckState = deck === 'A' ? s.deckA : s.deckB;
    const cuePoints = deckState.cuePoints.map(c => 
      c.id === cue.id ? cue : c
    );
    const activeCues = cue.position > 0 
      ? [...new Set([...deckState.activeCues, cue.id])]
      : deckState.activeCues.filter(id => id !== cue.id);
    return {
      [deck === 'A' ? 'deckA' : 'deckB']: {
        ...deckState,
        cuePoints,
        activeCues,
      },
    };
  }),
}));
