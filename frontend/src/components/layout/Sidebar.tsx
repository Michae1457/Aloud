'use client';

import { useState } from 'react';
import { clsx } from 'clsx';
import { useAppStore, type View } from '@/store/app';
import { SettingsPanel } from './SettingsPanel';

const NAV_ITEMS: { id: View; label: string }[] = [
  { id: 'quiet-room', label: 'Quiet Room' },
  { id: 'time-machine', label: 'Time Machine' },
  { id: 'after-hours', label: 'After Hours' },
];

export function Sidebar() {
  const currentView = useAppStore((s) => s.currentView);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const [settingsOpen, setSettingsOpen] = useState(false);

  return (
    <>
      <aside className="flex flex-col w-[184px] h-full bg-bg-base border-r border-border-subtle flex-shrink-0">
        <div className="px-5 pt-5 pb-4">
          {/* Sidebar uses wordmark only — light text on near-black */}
          <span className="wordmark text-[20px] text-text-primary leading-none">Aloud</span>
        </div>

        <nav className="flex-1 px-3 py-2">
          {NAV_ITEMS.map((item) => {
            const active = currentView === item.id;
            return (
              <button
                key={item.id}
                onClick={() => setCurrentView(item.id)}
                className={clsx(
                  'relative w-full text-left pl-3 pr-3 py-2 rounded-md text-sm transition-colors whitespace-nowrap',
                  active
                    ? 'bg-accent-muted text-text-primary font-medium'
                    : 'text-text-secondary hover:text-text-primary hover:bg-bg-hover'
                )}
              >
                {active && (
                  <span className="absolute left-0 top-1.5 bottom-1.5 w-0.5 rounded-full bg-accent" />
                )}
                {item.label}
              </button>
            );
          })}
        </nav>

        <div className="px-3 py-2">
          <button
            onClick={() => setSettingsOpen(true)}
            className="w-full text-left px-3 py-2 rounded-md text-sm text-text-secondary hover:text-text-primary hover:bg-bg-hover transition-colors"
          >
            设置
          </button>
        </div>

        <div className="px-5 py-4 text-[11px] leading-relaxed text-text-muted">
          <p>无广告，无营销弹窗</p>
          <p>其他平台槽位已预留</p>
        </div>
      </aside>

      <SettingsPanel isOpen={settingsOpen} onClose={() => setSettingsOpen(false)} />
    </>
  );
}
