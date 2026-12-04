'use client';

import { clsx } from 'clsx';
import type { CuePoint } from '@/types';

const PAD_COLORS = [
  '#E23D28',
  '#F0A000',
  '#E8D84A',
  '#3CB86A',
  '#2AA8C4',
  '#3B6FE0',
  '#8A4FE0',
  '#E04A9A',
];

interface HotCuePadsProps {
  cuePoints: CuePoint[];
  activeCues: number[];
  onTrigger: (cueId: number) => void;
  onSet: (cueId: number) => void;
  className?: string;
}

export function HotCuePads({
  activeCues,
  onTrigger,
  onSet,
  className,
}: HotCuePadsProps) {
  const handleClick = (cueId: number) => {
    if (activeCues.includes(cueId)) {
      onTrigger(cueId);
    } else {
      onSet(cueId);
    }
  };

  return (
    <div className={clsx('grid grid-cols-4 gap-2', className)}>
      {[1, 2, 3, 4, 5, 6, 7, 8].map((id) => {
        const isActive = activeCues.includes(id);
        const color = PAD_COLORS[id - 1];

        return (
          <button
            key={id}
            type="button"
            onClick={() => handleClick(id)}
            className={clsx('pad-slot', isActive ? 'is-on' : 'is-off')}
            style={
              isActive
                ? {
                    background: `linear-gradient(180deg, ${color} 0%, color-mix(in srgb, ${color} 72%, #000) 100%)`,
                    boxShadow: `inset 0 1px 0 rgba(255,255,255,0.28), 0 0 10px ${color}55`,
                  }
                : undefined
            }
          >
            {id}
          </button>
        );
      })}
    </div>
  );
}

interface TransportButtonsProps {
  isPlaying: boolean;
  onPlay: () => void;
  onCue: () => void;
  onSync: () => void;
  syncEnabled: boolean;
  className?: string;
}

export function TransportButtons({
  isPlaying,
  onPlay,
  onCue,
  onSync,
  syncEnabled,
  className,
}: TransportButtonsProps) {
  return (
    <div className={clsx('flex gap-2', className)}>
      <button
        type="button"
        onClick={onCue}
        className="px-3 py-1.5 rounded bg-bg-surface text-text-secondary text-sm hover:bg-bg-hover transition-colors"
      >
        Cue
      </button>
      <button
        type="button"
        onClick={onPlay}
        className={clsx(
          'px-3 py-1.5 rounded text-sm transition-colors',
          isPlaying
            ? 'bg-accent text-accent-fg'
            : 'bg-bg-surface text-text-secondary hover:bg-bg-hover'
        )}
      >
        Play
      </button>
      <button
        type="button"
        onClick={onSync}
        className={clsx(
          'px-3 py-1.5 rounded text-sm transition-colors',
          syncEnabled
            ? 'bg-accent text-accent-fg'
            : 'bg-bg-surface text-text-secondary hover:bg-bg-hover'
        )}
      >
        锁调
      </button>
      <button
        type="button"
        className="px-2 py-1.5 rounded bg-bg-surface text-text-secondary text-xs hover:bg-bg-hover transition-colors"
      >
        1/2
      </button>
      <button
        type="button"
        className="px-2 py-1.5 rounded bg-bg-surface text-text-secondary text-xs hover:bg-bg-hover transition-colors"
      >
        ×2
      </button>
    </div>
  );
}
