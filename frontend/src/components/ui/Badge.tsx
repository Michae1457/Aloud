'use client';

import { clsx } from 'clsx';
import type { ReactNode } from 'react';

interface BadgeProps {
  variant?: 'default' | 'file' | 'stream' | 'official' | 'local' | 'accent';
  size?: 'sm' | 'md';
  children: ReactNode;
  className?: string;
}

export function Badge({
  variant = 'default',
  size = 'sm',
  children,
  className,
}: BadgeProps) {
  return (
    <span
      className={clsx(
        'inline-flex items-center gap-1 rounded font-medium',
        {
          'bg-bg-surface text-text-secondary': variant === 'default',
          'bg-file/15 text-file': variant === 'file',
          'bg-stream/15 text-stream': variant === 'stream',
          'bg-accent-muted text-accent': variant === 'official' || variant === 'accent',
          'bg-bg-hover text-text-secondary': variant === 'local',
          'px-1.5 py-0.5 text-xs': size === 'sm',
          'px-2 py-1 text-sm': size === 'md',
        },
        className
      )}
    >
      {variant === 'file' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-file" />}
      {variant === 'stream' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-stream" />}
      {variant === 'official' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-accent" />}
      {variant === 'local' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-text-tertiary" />}
      {children}
    </span>
  );
}

export function SourceBadge({ source, hasFile }: { source: 'netease' | 'file' | 'other'; hasFile: boolean }) {
  if (hasFile) {
    return <Badge variant="file">文件</Badge>;
  }
  if (source === 'netease') {
    return <Badge variant="stream">流媒体仅讲解</Badge>;
  }
  return null;
}

export function RecordSourceBadge({ source }: { source: 'official' | 'local' }) {
  if (source === 'official') {
    return <Badge variant="official">官方记录</Badge>;
  }
  return <Badge variant="local">本应用记下的</Badge>;
}
