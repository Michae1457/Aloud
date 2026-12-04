'use client';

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
  const settingsOpen = useAppStore((s) => s.settingsOpen);
  const openSettings = useAppStore((s) => s.openSettings);
  const closeSettings = useAppStore((s) => s.closeSettings);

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
                type="button"
                onClick={() => setCurrentView(item.id)}
                className={clsx(
                  'nav-item w-full text-left text-sm transition-colors',
                  active && 'on'
                )}
              >
                {item.label}
              </button>
            );
          })}
        </nav>

        <div className="px-3 pb-4">
          <button
            type="button"
            onClick={() => openSettings()}
            className="w-full text-left px-[19px] py-2 text-sm text-[#C6C6CC] hover:text-text-primary transition-colors"
          >
            设置
          </button>
        </div>
      </aside>

      <SettingsPanel isOpen={settingsOpen} onClose={closeSettings} />
    </>
  );
}
