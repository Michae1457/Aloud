'use client';

import { useAppStore } from '@/store/app';

interface LogoProps {
  variant?: 'wordmark' | 'mark' | 'mark-bare';
  size?: 'sm' | 'md' | 'lg';
  className?: string;
}

const THEME_COLORS = {
  ivory: '#d4c4a8',
  clay: '#c17d6a',
  sage: '#7a9b7a',
};

export function Logo({ variant = 'wordmark', size = 'md', className = '' }: LogoProps) {
  const theme = useAppStore((s) => s.theme);
  const color = THEME_COLORS[theme];

  const sizes = {
    sm: { wordmark: 'h-5', mark: 'h-8 w-8' },
    md: { wordmark: 'h-6', mark: 'h-10 w-10' },
    lg: { wordmark: 'h-8', mark: 'h-12 w-12' },
  };

  if (variant === 'wordmark') {
    return (
      <svg
        viewBox="0 0 100 24"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        className={`${sizes[size].wordmark} ${className}`}
      >
        <text
          x="0"
          y="18"
          fill={color}
          fontFamily="'Instrument Sans', system-ui, sans-serif"
          fontSize="20"
          fontWeight="500"
          letterSpacing="-0.02em"
        >
          Aloud
        </text>
      </svg>
    );
  }

  if (variant === 'mark-bare') {
    return (
      <svg
        viewBox="0 0 48 48"
        fill="none"
        xmlns="http://www.w3.org/2000/svg"
        className={`${sizes[size].mark} ${className}`}
      >
        <circle cx="24" cy="24" r="22" fill={color} />
        <text
          x="24"
          y="31"
          fill="#0a0a0a"
          fontFamily="'Instrument Sans', system-ui, sans-serif"
          fontSize="26"
          fontWeight="600"
          textAnchor="middle"
        >
          A
        </text>
      </svg>
    );
  }

  return (
    <svg
      viewBox="0 0 48 48"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      className={`${sizes[size].mark} ${className}`}
    >
      <rect width="48" height="48" rx="8" fill="#0a0a0a" />
      <circle cx="24" cy="24" r="18" fill={color} />
      <text
        x="24"
        y="30"
        fill="#0a0a0a"
        fontFamily="'Instrument Sans', system-ui, sans-serif"
        fontSize="22"
        fontWeight="600"
        textAnchor="middle"
      >
        A
      </text>
    </svg>
  );
}
