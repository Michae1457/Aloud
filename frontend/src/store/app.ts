import { create } from 'zustand';
import { LOGIN_EXPIRED_NOTICE } from '@/api/http';
import type { Theme, PlaybackEngine, Track } from '@/types';

export type View = 'quiet-room' | 'time-machine' | 'after-hours';
export type OverlayView = 'teach-structure' | 'parallel-lives' | null;
/** `checking` is the launch status read. `startup` is the login screen. `main` is the shell. */
export type ShellPhase = 'checking' | 'startup' | 'main';

interface AppState {
  theme: Theme;
  shellPhase: ShellPhase;
  /** Official NetEase session for this launch. Bypass stays false until a real login. */
  officialLoggedIn: boolean;
  /** This shell visit started from 「先用自己的文件练习」, not from an official session. */
  enteredViaBypass: boolean;
  /**
   * True while the startup screen is in QR, official-page, or post-login 「进入」.
   * A late boot status must not skip 「进入」.
   */
  startupFlowActive: boolean;
  currentView: View;
  overlayView: OverlayView;
  parallelLivesTrackId: string | null;
  activeEngine: PlaybackEngine;
  engineSwitching: boolean;
  engineSwitchHint: string | null;
  teachTrack: Track | null;
  settingsOpen: boolean;
  /**
   * Official playback controls may mount only after the file layer is quiet.
   * False while After Hours may be sounding, and while a leave is still
   * preserving that layer.
   */
  fileLayerQuiet: boolean;
  /** Leave path ran preserve. Return / re-entering the desk calls resumeSession. */
  practicePreserved: boolean;
  /** One line on the player bar. `relogin` opens Settings official login. */
  playerNotice: string | null;
  playerNoticeAction: 'relogin' | null;
  
  setTheme: (theme: Theme) => void;
  showStartup: () => void;
  /** Already logged in at launch, or the user pressed 「进入」. Lands on Quiet Room. */
  enterQuietRoomFromSession: () => void;
  /** 「先用自己的文件练习」. Lands on After Hours. Local library stays available. */
  enterAfterHoursBypass: () => void;
  /** Settings logout. Back to the startup screen; decks are left in memory. */
  returnToStartup: () => void;
  /** Login that started inside the shell. Stay on the current surface. */
  completeInShellLogin: () => void;
  /** Session dropped after the shell was entered. Do not tear the shell down. */
  noteOfficialLoginExpired: () => void;
  setStartupFlowActive: (active: boolean) => void;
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
  shellPhase: 'checking',
  officialLoggedIn: false,
  enteredViaBypass: false,
  startupFlowActive: false,
  currentView: 'quiet-room',
  overlayView: null,
  parallelLivesTrackId: null,
  activeEngine: 'official',
  engineSwitching: false,
  engineSwitchHint: null,
  teachTrack: null,
  settingsOpen: false,
  fileLayerQuiet: true,
  practicePreserved: false,
  playerNotice: null,
  playerNoticeAction: null,

  setTheme: (theme) => set({ theme }),

  showStartup: () =>
    set((state) => {
      if (state.shellPhase === 'main') return state;
      return { shellPhase: 'startup', officialLoggedIn: false };
    }),

  enterQuietRoomFromSession: () =>
    set({
      shellPhase: 'main',
      officialLoggedIn: true,
      enteredViaBypass: false,
      startupFlowActive: false,
      currentView: 'quiet-room',
      overlayView: null,
      settingsOpen: false,
      playerNotice: null,
      playerNoticeAction: null,
    }),

  enterAfterHoursBypass: () =>
    set({
      shellPhase: 'main',
      officialLoggedIn: false,
      enteredViaBypass: true,
      startupFlowActive: false,
      currentView: 'after-hours',
      overlayView: null,
      settingsOpen: false,
      activeEngine: 'file',
      fileLayerQuiet: false,
      practicePreserved: false,
      playerNotice: null,
      playerNoticeAction: null,
    }),

  returnToStartup: () =>
    set({
      shellPhase: 'startup',
      officialLoggedIn: false,
      enteredViaBypass: false,
      startupFlowActive: false,
      settingsOpen: false,
      overlayView: null,
      parallelLivesTrackId: null,
      teachTrack: null,
      playerNotice: null,
      playerNoticeAction: null,
    }),

  completeInShellLogin: () =>
    set((state) => {
      if (state.shellPhase !== 'main') return state;
      const clearNotice = state.playerNoticeAction === 'relogin';
      return {
        officialLoggedIn: true,
        enteredViaBypass: false,
        playerNotice: clearNotice ? null : state.playerNotice,
        playerNoticeAction: clearNotice ? null : state.playerNoticeAction,
      };
    }),

  noteOfficialLoginExpired: () =>
    set((state) => {
      if (state.shellPhase !== 'main' || !state.officialLoggedIn) return state;
      return {
        officialLoggedIn: false,
        playerNotice: LOGIN_EXPIRED_NOTICE,
        playerNoticeAction: 'relogin',
      };
    }),

  setStartupFlowActive: (startupFlowActive) => set({ startupFlowActive }),

  // Settings, Parallel Lives, and teach-structure are one overlay slot.
  openSettings: () =>
    set({
      settingsOpen: true,
      overlayView: null,
      parallelLivesTrackId: null,
      teachTrack: null,
    }),
  closeSettings: () => set({ settingsOpen: false }),
  setPlayerNotice: (playerNotice, playerNoticeAction = null) =>
    set({ playerNotice, playerNoticeAction: playerNotice ? playerNoticeAction : null }),
  
  setCurrentView: (currentView) =>
    set(
      currentView === 'after-hours'
        ? {
            currentView,
            overlayView: null,
            fileLayerQuiet: false,
            activeEngine: 'file',
          }
        : { currentView, overlayView: null }
    ),
  
  setOverlayView: (overlayView) =>
    set((state) => ({
      overlayView,
      settingsOpen: overlayView ? false : state.settingsOpen,
      parallelLivesTrackId:
        overlayView === 'parallel-lives' ? state.parallelLivesTrackId : null,
      teachTrack: overlayView === 'teach-structure' ? state.teachTrack : null,
    })),
  
  openParallelLives: (trackId) => set({
    settingsOpen: false,
    overlayView: 'parallel-lives',
    parallelLivesTrackId: trackId,
    teachTrack: null,
  }),
  
  closeParallelLives: () => set({ 
    overlayView: null, 
    parallelLivesTrackId: null 
  }),
  
  setActiveEngine: (activeEngine) => set({ activeEngine }),
  
  setEngineSwitching: (engineSwitching, engineSwitchHint = null) => 
    set({ engineSwitching, engineSwitchHint }),
  
  openTeachStructure: (teachTrack) => set({
    settingsOpen: false,
    overlayView: 'teach-structure',
    teachTrack,
    parallelLivesTrackId: null,
  }),
  
  closeTeachStructure: () => set({ 
    overlayView: null, 
    teachTrack: null 
  }),
}));
