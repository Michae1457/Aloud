import { create } from 'zustand';
import type { PlaybackState, QueueItem, Track } from '@/types';

interface PlaybackStore {
  state: PlaybackState;
  queue: QueueItem[];
  
  setState: (state: PlaybackState) => void;
  setQueue: (queue: QueueItem[]) => void;
  updatePosition: (position: number) => void;
  setPlaying: (isPlaying: boolean) => void;
  setCurrentTrack: (track: Track | null) => void;
}

export const usePlaybackStore = create<PlaybackStore>((set) => ({
  state: {
    isPlaying: false,
    currentTrack: null,
    position: 0,
    duration: 0,
    volume: 0.8,
  },
  queue: [],

  setState: (state) => set({ state }),
  
  setQueue: (queue) => set({ queue }),
  
  updatePosition: (position) => set((s) => ({
    state: { ...s.state, position }
  })),
  
  setPlaying: (isPlaying) => set((s) => ({
    state: { ...s.state, isPlaying }
  })),
  
  setCurrentTrack: (currentTrack) => set((s) => ({
    state: { 
      ...s.state, 
      currentTrack,
      position: 0,
      duration: currentTrack?.duration || 0,
    }
  })),
}));
