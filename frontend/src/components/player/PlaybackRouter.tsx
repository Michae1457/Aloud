'use client';

import { useAppStore } from '@/store/app';
import { OfficialPlayerBar } from './OfficialPlayerBar';
import { FileEngineBar } from './FileEngineBar';

/** Official and file bars never mount together — one playback layer only. */
export function PlaybackRouter() {
  const activeEngine = useAppStore((s) => s.activeEngine);
  const engineSwitchHint = useAppStore((s) => s.engineSwitchHint);
  const playerNotice = useAppStore((s) => s.playerNotice);
  const playerNoticeAction = useAppStore((s) => s.playerNoticeAction);
  const openSettings = useAppStore((s) => s.openSettings);
  const line = playerNotice || engineSwitchHint;

  return (
    <>
      {line && (
        <div className="px-4 py-1.5 text-center text-xs text-text-secondary bg-bg-elevated border-t border-border-subtle flex items-center justify-center gap-3">
          <span>{line}</span>
          {playerNotice && playerNoticeAction === 'relogin' && (
            <button
              type="button"
              onClick={openSettings}
              className="text-accent hover:text-accent-hover"
            >
              重新登录
            </button>
          )}
        </div>
      )}
      {activeEngine === 'official' ? <OfficialPlayerBar /> : <FileEngineBar />}
    </>
  );
}
