'use client';

import { useAppStore } from '@/store/app';
import { OfficialPlayerBar } from './OfficialPlayerBar';
import { FileEngineBar } from './FileEngineBar';

/**
 * The After Hours teaching bar (「已放到 … 盘」/「保存这次练习」) is part of
 * that module only. Quiet Room, Time Machine, and Settings get the normal
 * playback bar back. Official and file bars never mount together.
 */
export function PlaybackRouter() {
  const currentView = useAppStore((s) => s.currentView);
  const settingsOpen = useAppStore((s) => s.settingsOpen);
  const afterHoursBar = currentView === 'after-hours' && !settingsOpen;

  return afterHoursBar ? <FileEngineBar /> : <OfficialPlayerBar />;
}
