'use client';

import { useEffect, useState } from 'react';
import { useAppStore } from '@/store/app';
import { Button } from '@/components/ui/Button';
import {
  followPracticeSurface,
  retryQuietFileLayer,
} from '@/lib/practiceHandoff';
import { OfficialPlayerBar } from './OfficialPlayerBar';
import { FileEngineBar } from './FileEngineBar';

/**
 * Teaching bar only while After Hours is the visible module.
 * Leaving that module, or opening Settings, preserves and pauses the file
 * layer first. The official bar mounts only after that layer is quiet, so
 * official play cannot stack on a still-sounding file engine.
 */
export function PlaybackRouter() {
  const currentView = useAppStore((s) => s.currentView);
  const settingsOpen = useAppStore((s) => s.settingsOpen);
  const fileLayerQuiet = useAppStore((s) => s.fileLayerQuiet);
  const onDesk = currentView === 'after-hours' && !settingsOpen;

  useEffect(() => followPracticeSurface(onDesk), [onDesk]);

  if (onDesk) return <FileEngineBar />;
  if (!fileLayerQuiet) return <FileLayerHoldingBar />;
  return <OfficialPlayerBar />;
}

function FileLayerHoldingBar() {
  const [busy, setBusy] = useState(false);

  return (
    <div
      className="bg-bg-elevated border-t border-border-subtle"
      data-player-bar="holding"
    >
      <div className="h-20 flex items-center justify-center gap-3 px-4">
        <span className="text-text-secondary text-sm">正在停下练习…</span>
        <Button
          variant="secondary"
          size="sm"
          disabled={busy}
          onClick={() => {
            setBusy(true);
            void retryQuietFileLayer().finally(() => setBusy(false));
          }}
        >
          再试一次
        </Button>
      </div>
    </div>
  );
}
