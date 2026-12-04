'use client';

import { clsx } from 'clsx';
import type { Track } from '@/types';
import { Cover } from './Cover';
import { SourceBadge } from './Badge';

interface TrackItemProps {
  track: Track;
  isPlaying?: boolean;
  isActive?: boolean;
  showSource?: boolean;
  showActions?: boolean;
  actions?: React.ReactNode;
  onClick?: () => void;
  className?: string;
  size?: 'sm' | 'md';
}

export function TrackItem({
  track,
  isPlaying,
  isActive,
  showSource = true,
  showActions,
  actions,
  onClick,
  className,
  size = 'md',
}: TrackItemProps) {
  return (
    <div
      className={clsx(
        'group flex items-center gap-3 rounded-lg transition-colors',
        onClick && 'cursor-pointer hover:bg-bg-hover',
        isActive && 'bg-bg-surface',
        size === 'sm' ? 'p-2' : 'p-3',
        className
      )}
      onClick={onClick}
    >
      <div className="relative">
        <Cover
          src={track.coverUrl}
          alt={track.title}
          size={size === 'sm' ? 'sm' : 'md'}
          title={track.title}
        />
        {isPlaying && (
          <div className="absolute inset-0 flex items-center justify-center bg-black/40 rounded">
            <div className="flex gap-0.5">
              {[...Array(3)].map((_, i) => (
                <div
                  key={i}
                  className="w-0.5 bg-accent animate-pulse"
                  style={{
                    height: `${8 + Math.random() * 8}px`,
                    animationDelay: `${i * 100}ms`,
                  }}
                />
              ))}
            </div>
          </div>
        )}
      </div>

      <div className="flex-1 min-w-0">
        <div className={clsx(
          'font-medium text-text-primary truncate',
          size === 'sm' ? 'text-sm' : 'text-base'
        )}>
          {track.title}
        </div>
        <div className={clsx(
          'text-text-secondary truncate',
          size === 'sm' ? 'text-xs' : 'text-sm'
        )}>
          {track.artist}
        </div>
      </div>

      {showSource && (
        <div className="flex items-center gap-2">
          <SourceBadge source={track.source} hasFile={track.fileConfirmed} />
        </div>
      )}

      {showActions && actions && (
        <div className="flex items-center gap-2 opacity-0 group-hover:opacity-100 transition-opacity">
          {actions}
        </div>
      )}
    </div>
  );
}
