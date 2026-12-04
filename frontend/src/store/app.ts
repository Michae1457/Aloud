import { create } from 'zustand';
import type { Theme, PlaybackEngine, Track } from '@/types';

export type View = 'quiet-room' | 'time-machine' | 'after-hours';
export type OverlayView = 'teach-structure' | 'parallel-lives' | null;

interface AppState {
  theme: Theme;
  currentView: View;
  overlayView: OverlayView;
  parallelLivesTrackId: string | null;
  activeEngine: PlaybackEngine;
  engineSwitching: boolean;
  engineSwitchHint: string | null;
  teachTrack: Track | null;
  
  setTheme: (theme: Theme) => void;
  setCurrentView: (view: View) => void;
  setOverlayView: (view: OverlayView) => void;
  openParallelLives: (trackId: string) => void;
  closeParallelLives: () => void;
  setActiveEngine: (engine: PlaybackEngine) => void;
  setEngineSwitching: (switching: boolean, hint?: string | null) => void;
  openTeachStructure: (track: Track) => void;
  closeTeachStructure: () => void;
}

export const useAppStore = create<AppState>((set) => ({
  theme: 'ivory',
  currentView: 'quiet-room',
  overlayView: null,
  parallelLivesTrackId: null,
  activeEngine: 'official',
  engineSwitching: false,
  engineSwitchHint: null,
  teachTrack: null,

  setTheme: (theme) => set({ theme }),
  
  setCurrentView: (currentView) => set({ currentView, overlayView: null }),
  
  setOverlayView: (overlayView) => set({ overlayView }),
  
  openParallelLives: (trackId) => set({ 
    overlayView: 'parallel-lives', 
    parallelLivesTrackId: trackId 
  }),
  
  closeParallelLives: () => set({ 
    overlayView: null, 
    parallelLivesTrackId: null 
  }),
  
  setActiveEngine: (activeEngine) => set({ activeEngine }),
  
  setEngineSwitching: (engineSwitching, engineSwitchHint = null) => 
    set({ engineSwitching, engineSwitchHint }),
  
  openTeachStructure: (teachTrack) => set({ 
    overlayView: 'teach-structure', 
    teachTrack 
  }),
  
  closeTeachStructure: () => set({ 
    overlayView: null, 
    teachTrack: null 
  }),
}));
