'use client';

import { clsx } from 'clsx';
import type { ButtonHTMLAttributes, ReactNode } from 'react';

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'primary' | 'secondary' | 'ghost' | 'outline';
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
        'inline-flex items-center justify-center gap-2 rounded-lg font-medium transition-colors',
        'focus:ring-2 focus:ring-accent/30 focus:ring-offset-2 focus:ring-offset-bg-base',
        {
          'bg-accent text-bg-base hover:bg-accent-hover': variant === 'primary',
          'bg-bg-surface text-text-primary hover:bg-bg-hover': variant === 'secondary',
          'bg-transparent text-text-secondary hover:text-text-primary hover:bg-bg-hover': variant === 'ghost',
          'border border-border-default bg-transparent text-text-primary hover:bg-bg-hover': variant === 'outline',
          'px-3 py-1.5 text-sm': size === 'sm',
          'px-4 py-2 text-sm': size === 'md',
          'px-5 py-2.5 text-base': size === 'lg',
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
