'use client';

import { useAppStore } from '@/store/app';
import { OfficialPlayerBar } from './OfficialPlayerBar';
import { FileEngineBar } from './FileEngineBar';

export function PlaybackRouter() {
  const activeEngine = useAppStore((s) => s.activeEngine);
  const engineSwitching = useAppStore((s) => s.engineSwitching);
  const engineSwitchHint = useAppStore((s) => s.engineSwitchHint);

  return (
    <div className="relative">
      {engineSwitching && engineSwitchHint && (
        <div className="absolute -top-8 left-0 right-0 flex justify-center">
          <div className="bg-bg-surface text-text-secondary text-sm px-4 py-1.5 rounded-full shadow-lg">
            {engineSwitchHint}
          </div>
        </div>
      )}
      
      {activeEngine === 'official' ? (
        <OfficialPlayerBar />
      ) : (
        <FileEngineBar />
      )}
    </div>
  );
}
