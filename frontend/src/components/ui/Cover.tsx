'use client';

import { clsx } from 'clsx';
import { useState } from 'react';

interface CoverProps {
  src?: string;
  alt: string;
  size?: 'xs' | 'sm' | 'md' | 'lg' | 'xl';
  className?: string;
  showTitle?: boolean;
  title?: string;
}

const SIZES = {
  xs: 'w-8 h-8',
  sm: 'w-10 h-10',
  md: 'w-12 h-12',
  lg: 'w-16 h-16',
  xl: 'w-48 h-48',
};

export function Cover({ src, alt, size = 'md', className, showTitle, title }: CoverProps) {
  const [error, setError] = useState(false);

  return (
    <div
      className={clsx(
        'relative flex-shrink-0 rounded overflow-hidden bg-bg-surface',
        SIZES[size],
        className
      )}
    >
      {src && !error ? (
        // Local/blob covers in the desktop shell; next/image is a poor fit here.
        // eslint-disable-next-line @next/next/no-img-element
        <img
          src={src}
          alt={alt}
          className="w-full h-full object-cover"
          onError={() => setError(true)}
        />
      ) : (
        <PlaceholderCover title={title || alt} />
      )}
      {showTitle && title && (
        <div className="absolute bottom-0 left-0 right-0 px-1 py-0.5 bg-black/60 text-xs text-white truncate">
          {title}
        </div>
      )}
    </div>
  );
}

function PlaceholderCover({ title }: { title: string }) {
  const colors = [
    ['#1e3a5f', '#2d5a87'],
    ['#3d5a4a', '#4a7058'],
    ['#5a3d4a', '#7a4a60'],
    ['#4a4a3d', '#686850'],
  ];
  const hash = title.split('').reduce((acc, char) => acc + char.charCodeAt(0), 0);
  const [bg1, bg2] = colors[hash % colors.length];

  return (
    <div
      className="w-full h-full flex items-center justify-center"
      style={{
        background: `linear-gradient(135deg, ${bg1} 0%, ${bg2} 100%)`,
      }}
    >
      <div className="grid grid-cols-2 gap-0.5 opacity-30">
        {[...Array(4)].map((_, i) => (
          <div
            key={i}
            className="w-6 h-6 rounded-sm"
            style={{ backgroundColor: i % 2 === 0 ? bg2 : bg1 }}
          />
        ))}
      </div>
    </div>
  );
}
