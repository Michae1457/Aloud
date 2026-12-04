'use client';

import { useAppStore } from '@/store/app';
import { OfficialPlayerBar } from './OfficialPlayerBar';
import { FileEngineBar } from './FileEngineBar';

/** Official and file bars never mount together — one playback layer only. */
export function PlaybackRouter() {
  const activeEngine = useAppStore((s) => s.activeEngine);

  return activeEngine === 'official' ? <OfficialPlayerBar /> : <FileEngineBar />;
}
