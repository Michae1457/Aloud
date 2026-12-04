'use client';

import { useEffect } from 'react';
import { useAppStore } from '@/store/app';
import { ensureApiClient } from '@/api';
import { Sidebar } from '@/components/layout/Sidebar';
import { PlaybackRouter } from '@/components/player/PlaybackRouter';
import { QuietRoomView } from '@/features/quiet-room/QuietRoomView';
import { TeachStructureOverlay } from '@/features/quiet-room/TeachStructureOverlay';
import { TimeMachineView } from '@/features/time-machine/TimeMachineView';
import { AfterHoursView } from '@/features/after-hours/AfterHoursView';
import { ParallelLivesPanel } from '@/features/parallel-lives/ParallelLivesPanel';

export default function App() {
  const theme = useAppStore((s) => s.theme);
  const currentView = useAppStore((s) => s.currentView);
  const overlayView = useAppStore((s) => s.overlayView);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme);
  }, [theme]);

  // Warm the API client so Tauri can resolve aloud-core before first control.
  useEffect(() => {
    void ensureApiClient();
  }, []);

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-bg-base">
      <Sidebar />

      <div className="flex-1 flex flex-col min-w-0 relative">
        <main className="flex-1 flex overflow-hidden">
          <div className="flex-1 flex flex-col overflow-hidden relative">
            {currentView === 'quiet-room' && <QuietRoomView />}
            {currentView === 'time-machine' && <TimeMachineView />}
            {currentView === 'after-hours' && <AfterHoursView />}

            {overlayView === 'teach-structure' && <TeachStructureOverlay />}
          </div>

          {overlayView === 'parallel-lives' && <ParallelLivesPanel />}
        </main>

        <PlaybackRouter />
      </div>
    </div>
  );
}
