'use client';

import { clsx } from 'clsx';
import type { ButtonHTMLAttributes, ReactNode } from 'react';

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'primary' | 'secondary' | 'ghost' | 'file' | 'text';
  size?: 'sm' | 'md' | 'lg';
  children: ReactNode;
}

export function Button({
  variant = 'secondary',
  size = 'md',
  children,
  className,
  disabled,
  ...props
}: ButtonProps) {
  return (
    <button
      className={clsx(
        'inline-flex items-center justify-center gap-2 font-medium transition-colors rounded-md',
        {
          /* Solid theme, no stroke — design notes */
          'bg-accent text-accent-fg hover:bg-accent-hover border-0': variant === 'primary',
          /* ~6% white fill secondary */
          'bg-white/[0.06] text-text-primary hover:bg-white/[0.1]': variant === 'secondary',
          'bg-transparent text-text-secondary hover:text-text-primary hover:bg-white/[0.04]': variant === 'ghost',
          /* File ops use file green wash, not hollow green outline */
          'bg-file/15 text-file hover:bg-file/25': variant === 'file',
          /* Weak actions: pure text */
          'bg-transparent text-text-secondary hover:text-text-primary px-0': variant === 'text',
          'px-3 py-1.5 text-sm': size === 'sm' && variant !== 'text',
          'px-4 py-2 text-sm': size === 'md' && variant !== 'text',
          'px-5 py-2.5 text-base': size === 'lg' && variant !== 'text',
          'text-sm': variant === 'text' && size === 'sm',
          'opacity-50 cursor-not-allowed': disabled,
        },
        className
      )}
      disabled={disabled}
      {...props}
    >
      {children}
    </button>
  );
}
