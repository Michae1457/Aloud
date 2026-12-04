'use client';

import { useState, useCallback } from 'react';
import { clsx } from 'clsx';

interface SearchBarProps {
  onSearch: (query: string) => void;
  placeholder?: string;
  className?: string;
}

export function SearchBar({ onSearch, placeholder = '搜索曲库', className }: SearchBarProps) {
  const [query, setQuery] = useState('');
  const [focused, setFocused] = useState(false);

  const handleChange = useCallback((e: React.ChangeEvent<HTMLInputElement>) => {
    const value = e.target.value;
    setQuery(value);
    onSearch(value);
  }, [onSearch]);

  const handleClear = () => {
    setQuery('');
    onSearch('');
  };

  return (
    <div
      className={clsx(
        'relative flex items-center gap-2 px-3 py-2 rounded-lg transition-colors',
        focused ? 'bg-bg-hover ring-1 ring-accent' : 'bg-bg-surface',
        className
      )}
    >
      <SearchIcon className="text-text-tertiary" />
      <input
        type="text"
        value={query}
        onChange={handleChange}
        onFocus={() => setFocused(true)}
        onBlur={() => setFocused(false)}
        placeholder={placeholder}
        className="flex-1 bg-transparent text-text-primary placeholder:text-text-muted text-sm outline-none"
      />
      {query && (
        <button
          onClick={handleClear}
          className="text-text-tertiary hover:text-text-secondary"
        >
          <ClearIcon />
        </button>
      )}
    </div>
  );
}

function SearchIcon({ className }: { className?: string }) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" className={className}>
      <path d="M11.742 10.344a6.5 6.5 0 1 0-1.397 1.398h-.001l3.85 3.85a1 1 0 0 0 1.415-1.414l-3.85-3.85zm-5.242.156a5 5 0 1 1 0-10 5 5 0 0 1 0 10z" />
    </svg>
  );
}

function ClearIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 14 14" fill="currentColor">
      <path d="M7 0a7 7 0 1 0 0 14A7 7 0 0 0 7 0zm2.8 9.1L8.1 7l1.7-2.1-.7-.7L7 5.9 4.9 4.2l-.7.7L5.9 7 4.2 9.1l.7.7L7 8.1l2.1 1.7.7-.7z" />
    </svg>
  );
}
