'use client';

import { useAppStore } from '@/store/app';

/** One line inside the player-bar block. Not a page-header banner. */
export function PlayerBarNotice() {
  const engineSwitchHint = useAppStore((s) => s.engineSwitchHint);
  const playerNotice = useAppStore((s) => s.playerNotice);
  const playerNoticeAction = useAppStore((s) => s.playerNoticeAction);
  const openSettings = useAppStore((s) => s.openSettings);
  const line = playerNotice || engineSwitchHint;
  if (!line) return null;

  return (
    <div className="px-4 py-1.5 text-center text-xs text-text-secondary border-b border-border-subtle flex items-center justify-center gap-3">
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
  );
}
