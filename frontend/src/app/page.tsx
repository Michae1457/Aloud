'use client';

import { useEffect } from 'react';
import { clsx } from 'clsx';
import { getApiClient } from '@/api';
import { useAppStore } from '@/store/app';
import { ApiBootstrap } from '@/components/ApiBootstrap';
import { Sidebar } from '@/components/layout/Sidebar';
import { PlaybackRouter } from '@/components/player/PlaybackRouter';
import { QuietRoomView } from '@/features/quiet-room/QuietRoomView';
import { TeachStructureOverlay } from '@/features/quiet-room/TeachStructureOverlay';
import { TimeMachineView } from '@/features/time-machine/TimeMachineView';
import { AfterHoursView } from '@/features/after-hours/AfterHoursView';
import { ParallelLivesPanel } from '@/features/parallel-lives/ParallelLivesPanel';
import { StartupScreen } from '@/features/startup/StartupScreen';

const BOOT_STATUS_MS = 4000;

function Shell() {
  const theme = useAppStore((s) => s.theme);
  const currentView = useAppStore((s) => s.currentView);
  const overlayView = useAppStore((s) => s.overlayView);
  const settingsOpen = useAppStore((s) => s.settingsOpen);
  const officialLoggedIn = useAppStore((s) => s.officialLoggedIn);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme);
  }, [theme]);

  const parallelOpen = overlayView === 'parallel-lives' && !settingsOpen;
  const parallelAsSidebar = parallelOpen && currentView !== 'after-hours';
  const parallelAsFloat = parallelOpen && currentView === 'after-hours';
  const teachOpen = overlayView === 'teach-structure' && !settingsOpen;
  const unloggedListen = !officialLoggedIn && currentView !== 'after-hours';

  return (
    <div
      className="flex h-screen w-screen overflow-hidden bg-bg-base"
      data-shell="main"
      data-logged-in={officialLoggedIn ? 'true' : 'false'}
      data-view={currentView}
    >
      <Sidebar />

      <div className="flex-1 flex flex-col min-w-0 relative">
        <main
          className={clsx(
            'flex-1 flex overflow-hidden',
            unloggedListen && 'surface-unlogged'
          )}
        >
          <div className="flex-1 flex flex-col overflow-hidden relative">
            {currentView === 'quiet-room' && <QuietRoomView />}
            {currentView === 'time-machine' && <TimeMachineView />}
            {currentView === 'after-hours' && <AfterHoursView />}

            {teachOpen && <TeachStructureOverlay />}
          </div>

          {parallelAsSidebar && <ParallelLivesPanel />}
        </main>

        {parallelAsFloat && <ParallelLivesPanel />}

        <PlaybackRouter />
      </div>
    </div>
  );
}

function ShellGate() {
  const shellPhase = useAppStore((s) => s.shellPhase);

  useEffect(() => {
    let cancelled = false;
    const timer = window.setTimeout(() => {
      if (cancelled) return;
      if (useAppStore.getState().shellPhase === 'checking') {
        useAppStore.getState().showStartup();
      }
    }, BOOT_STATUS_MS);

    void (async () => {
      try {
        const status = await getApiClient().auth.getStatus();
        if (cancelled) return;
        const state = useAppStore.getState();
        if (
          status.loggedIn &&
          !state.startupFlowActive &&
          state.shellPhase !== 'main'
        ) {
          state.enterQuietRoomFromSession();
          return;
        }
        if (useAppStore.getState().shellPhase === 'checking') {
          useAppStore.getState().showStartup();
        }
      } catch {
        if (cancelled) return;
        if (useAppStore.getState().shellPhase === 'checking') {
          useAppStore.getState().showStartup();
        }
      } finally {
        window.clearTimeout(timer);
      }
    })();

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, []);

  useEffect(() => {
    if (shellPhase !== 'main') return;
    let unsub = () => {};
    try {
      unsub = getApiClient().auth.subscribeStatus((status) => {
        const state = useAppStore.getState();
        if (state.shellPhase !== 'main') return;
        const next = Boolean(status.loggedIn);
        if (next && !state.officialLoggedIn) {
          state.completeInShellLogin();
          return;
        }
        if (!next && state.officialLoggedIn) {
          state.noteOfficialLoginExpired();
        }
      });
    } catch {
      // HTTP status on the views is enough when the socket is down.
    }
    return () => unsub();
  }, [shellPhase]);

  if (shellPhase === 'main') return <Shell />;
  if (shellPhase === 'startup') return <StartupScreen />;
  return <div className="startup-screen" data-shell="checking" />;
}

export default function App() {
  return (
    <ApiBootstrap>
      <ShellGate />
    </ApiBootstrap>
  );
}
