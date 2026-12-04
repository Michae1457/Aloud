'use client';

import { useState } from 'react';
import { clsx } from 'clsx';
import { useAppStore, type View } from '@/store/app';
import { Logo } from '@/components/ui/Logo';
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
      <aside className="flex flex-col w-[184px] h-full bg-bg-base border-r border-border-subtle">
        <div className="p-5">
          <Logo variant="wordmark" size="md" />
        </div>

        <nav className="flex-1 px-3 py-2">
          {NAV_ITEMS.map((item) => (
            <button
              key={item.id}
              onClick={() => setCurrentView(item.id)}
              className={clsx(
                'w-full text-left px-3 py-2 rounded-lg text-sm transition-colors whitespace-nowrap',
                currentView === item.id
                  ? 'bg-accent-muted text-accent font-medium'
                  : 'text-text-secondary hover:text-text-primary hover:bg-bg-hover'
              )}
            >
              {item.label}
            </button>
          ))}
        </nav>

        <div className="px-3 py-2">
          <button
            onClick={() => setSettingsOpen(true)}
            className="w-full text-left px-3 py-2 rounded-lg text-sm text-text-secondary hover:text-text-primary hover:bg-bg-hover transition-colors"
          >
            设置
          </button>
        </div>

        <div className="px-5 py-4 text-xs text-text-muted">
          <p>无广告，无营销弹窗</p>
          <p>其他平台接位已预留</p>
        </div>
      </aside>

      <SettingsPanel isOpen={settingsOpen} onClose={() => setSettingsOpen(false)} />
    </>
  );
}
