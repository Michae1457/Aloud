'use client';

import { useState } from 'react';
import { clsx } from 'clsx';
import { useAppStore, type View } from '@/store/app';
import type { Theme } from '@/types';
import { Button } from '@/components/ui/Button';

const THEMES: { id: Theme; label: string; color: string }[] = [
  { id: 'ivory', label: '象牙（默认）', color: '#d4c4a8' },
  { id: 'clay', label: '陶土', color: '#c17d6a' },
  { id: 'sage', label: '灰绿', color: '#7a9b7a' },
];

interface SettingsPanelProps {
  isOpen: boolean;
  onClose: () => void;
}

export function SettingsPanel({ isOpen, onClose }: SettingsPanelProps) {
  const theme = useAppStore((s) => s.theme);
  const setTheme = useAppStore((s) => s.setTheme);

  if (!isOpen) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div className="bg-bg-elevated rounded-lg p-6 w-96 max-h-[80vh] overflow-auto">
        <div className="flex items-center justify-between mb-6">
          <h2 className="text-lg font-medium text-text-primary">设置</h2>
          <button
            onClick={onClose}
            className="text-text-secondary hover:text-text-primary p-1"
          >
            <CloseIcon />
          </button>
        </div>

        <section className="mb-6">
          <h3 className="text-sm font-medium text-text-secondary mb-3">主题</h3>
          <div className="space-y-2">
            {THEMES.map((t) => (
              <button
                key={t.id}
                onClick={() => setTheme(t.id)}
                className={clsx(
                  'w-full flex items-center gap-3 p-3 rounded-lg transition-colors text-left',
                  theme === t.id
                    ? 'bg-accent-muted'
                    : 'hover:bg-bg-hover'
                )}
              >
                <div
                  className="w-6 h-6 rounded-full"
                  style={{ backgroundColor: t.color }}
                />
                <span className={clsx(
                  theme === t.id ? 'text-accent' : 'text-text-primary'
                )}>
                  {t.label}
                </span>
              </button>
            ))}
          </div>
        </section>

        <section className="mb-6">
          <h3 className="text-sm font-medium text-text-secondary mb-3">曲库来源</h3>
          <div className="space-y-2">
            <div className="flex items-center justify-between p-3 rounded-lg bg-bg-surface">
              <span className="text-text-primary">网易云音乐</span>
              <span className="text-xs text-accent">已连接</span>
            </div>
            <div className="flex items-center justify-between p-3 rounded-lg bg-bg-surface opacity-50">
              <span className="text-text-secondary">Spotify</span>
              <span className="text-xs text-text-muted">预留</span>
            </div>
            <div className="flex items-center justify-between p-3 rounded-lg bg-bg-surface opacity-50">
              <span className="text-text-secondary">Apple Music</span>
              <span className="text-xs text-text-muted">预留</span>
            </div>
            <div className="flex items-center justify-between p-3 rounded-lg bg-bg-surface opacity-50">
              <span className="text-text-secondary">QQ 音乐</span>
              <span className="text-xs text-text-muted">预留</span>
            </div>
          </div>
        </section>

        <section>
          <h3 className="text-sm font-medium text-text-secondary mb-3">本地文件库</h3>
          <div className="p-3 rounded-lg bg-bg-surface">
            <p className="text-sm text-text-muted mb-2">
              扫描本地音乐文件，与流媒体曲库匹配
            </p>
            <Button variant="outline" size="sm" disabled>
              添加文件夹
            </Button>
          </div>
        </section>
      </div>
    </div>
  );
}

function CloseIcon() {
  return (
    <svg width="20" height="20" viewBox="0 0 20 20" fill="currentColor">
      <path d="M15.8 4.2a.9.9 0 0 0-1.3 0L10 8.7 5.5 4.2a.9.9 0 1 0-1.3 1.3L8.7 10l-4.5 4.5a.9.9 0 1 0 1.3 1.3l4.5-4.5 4.5 4.5a.9.9 0 1 0 1.3-1.3L11.3 10l4.5-4.5a.9.9 0 0 0 0-1.3z" />
    </svg>
  );
}
