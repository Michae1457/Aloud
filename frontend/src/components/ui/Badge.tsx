'use client';

import { clsx } from 'clsx';
import type { ReactNode } from 'react';

interface BadgeProps {
  variant?: 'default' | 'file' | 'stream' | 'official' | 'local' | 'accent';
  size?: 'sm' | 'md';
  children: ReactNode;
  className?: string;
}

/** Dot + text source label — no outlined chip chrome. */
export function Badge({
  variant = 'default',
  size = 'sm',
  children,
  className,
}: BadgeProps) {
  return (
    <span
      className={clsx(
        'inline-flex items-center gap-1.5 font-medium',
        {
          'text-text-secondary':
            variant === 'default' ||
            variant === 'local' ||
            variant === 'stream' ||
            variant === 'official',
          'text-file': variant === 'file',
          'text-accent': variant === 'accent',
          'text-xs': size === 'sm',
          'text-sm': size === 'md',
        },
        className
      )}
    >
      {variant === 'file' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-file" />}
      {variant === 'stream' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-text-tertiary" />}
      {variant === 'official' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-accent" />}
      {variant === 'local' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-text-tertiary" />}
      {variant === 'accent' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-accent" />}
      {variant === 'default' && <span className="inline-block w-1.5 h-1.5 rounded-full bg-text-muted" />}
      {children}
    </span>
  );
}

export function SourceBadge({ source, hasFile }: { source: 'netease' | 'file' | 'other'; hasFile: boolean }) {
  if (hasFile) {
    return <Badge variant="file">文件</Badge>;
  }
  if (source === 'netease') {
    return <Badge variant="stream">流媒体·仅讲解</Badge>;
  }
  return null;
}

export function RecordSourceBadge({ source }: { source: 'official' | 'local' }) {
  if (source === 'official') {
    return <Badge variant="official">官方记录</Badge>;
  }
  return <Badge variant="local">本应用记下的</Badge>;
}
