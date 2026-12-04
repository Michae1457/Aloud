'use client';

import { clsx } from 'clsx';
import type { CuePoint } from '@/types';

const PAD_COLORS = [
  '#ef4444',
  '#f97316',
  '#eab308',
  '#22c55e',
  '#3b82f6',
  '#8b5cf6',
  '#ec4899',
  '#14b8a6',
];

interface HotCuePadsProps {
  cuePoints: CuePoint[];
  activeCues: number[];
  onTrigger: (cueId: number) => void;
  onSet: (cueId: number) => void;
  className?: string;
}

export function HotCuePads({
  cuePoints,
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
            onClick={() => handleClick(id)}
            className={clsx(
              'aspect-square rounded-lg font-medium text-sm transition-all',
              'active:scale-95',
              isActive
                ? 'text-white shadow-lg'
                : 'bg-bg-surface text-text-muted hover:bg-bg-hover'
            )}
            style={isActive ? {
              backgroundColor: color,
              boxShadow: `0 4px 12px ${color}40`,
            } : undefined}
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
        onClick={onCue}
        className="px-3 py-1.5 rounded bg-bg-surface text-text-secondary text-sm hover:bg-bg-hover transition-colors"
      >
        Cue
      </button>
      <button
        onClick={onPlay}
        className={clsx(
          'px-3 py-1.5 rounded text-sm transition-colors',
          isPlaying
            ? 'bg-accent text-bg-base'
            : 'bg-bg-surface text-text-secondary hover:bg-bg-hover'
        )}
      >
        Play
      </button>
      <button
        onClick={onSync}
        className={clsx(
          'px-3 py-1.5 rounded text-sm transition-colors',
          syncEnabled
            ? 'bg-accent text-bg-base'
            : 'bg-bg-surface text-text-secondary hover:bg-bg-hover'
        )}
      >
        锁调
      </button>
      <button className="px-2 py-1.5 rounded bg-bg-surface text-text-muted text-xs hover:bg-bg-hover transition-colors">
        1/2
      </button>
      <button className="px-2 py-1.5 rounded bg-bg-surface text-text-muted text-xs hover:bg-bg-hover transition-colors">
        ×2
      </button>
    </div>
  );
}
