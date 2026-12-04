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
  settingsOpen: boolean;
  /** One line on the player bar. `relogin` opens Settings official login. */
  playerNotice: string | null;
  playerNoticeAction: 'relogin' | null;
  
  setTheme: (theme: Theme) => void;
  setCurrentView: (view: View) => void;
  openSettings: () => void;
  closeSettings: () => void;
  setPlayerNotice: (message: string | null, action?: 'relogin' | null) => void;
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
  settingsOpen: false,
  playerNotice: null,
  playerNoticeAction: null,

  setTheme: (theme) => set({ theme }),

  openSettings: () => set({ settingsOpen: true }),
  closeSettings: () => set({ settingsOpen: false }),
  setPlayerNotice: (playerNotice, playerNoticeAction = null) =>
    set({ playerNotice, playerNoticeAction: playerNotice ? playerNoticeAction : null }),
  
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
