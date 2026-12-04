'use client';

import { useState, useEffect } from 'react';
import { clsx } from 'clsx';
import { getApiClient } from '@/api';
import { useAppStore } from '@/store/app';
import { usePlaybackStore } from '@/store/playback';
import type { TrackVersion } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { Badge } from '@/components/ui/Badge';
import { Button } from '@/components/ui/Button';

export function ParallelLivesPanel() {
  const parallelLivesTrackId = useAppStore((s) => s.parallelLivesTrackId);
  const closeParallelLives = useAppStore((s) => s.closeParallelLives);
  const activeEngine = useAppStore((s) => s.activeEngine);
  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const setEngineSwitching = useAppStore((s) => s.setEngineSwitching);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const currentTrack = usePlaybackStore((s) => s.state.currentTrack);

  const [versions, setVersions] = useState<TrackVersion[]>([]);
  const [loading, setLoading] = useState(true);
  const [confirmingPreview, setConfirmingPreview] = useState<TrackVersion | null>(null);
  const [loadToDeckVersion, setLoadToDeckVersion] = useState<TrackVersion | null>(null);

  useEffect(() => {
    if (!parallelLivesTrackId) return;

    const loadVersions = async () => {
      setLoading(true);
      try {
        const api = getApiClient();
        const data = await api.parallelLives.getVersions(parallelLivesTrackId);
        setVersions(data);
      } catch (error) {
        console.error('Failed to load versions:', error);
      } finally {
        setLoading(false);
      }
    };

    loadVersions();
  }, [parallelLivesTrackId]);

  const handleVersionAction = (version: TrackVersion) => {
    switch (version.listenAction) {
      case 'switch_in_shell':
        handleSwitchInShell(version);
        break;
      case 'preview_leave_deck':
        setConfirmingPreview(version);
        break;
      case 'load_to_deck':
        setLoadToDeckVersion(version);
        break;
      case 'none':
        break;
    }
  };

  const handleSwitchInShell = async (version: TrackVersion) => {
    const api = getApiClient();
    await api.parallelLives.switchToVersion(version.id);
  };

  const handlePreviewLeaveDeck = async (listen: boolean) => {
    if (!confirmingPreview) return;

    if (listen) {
      if (activeEngine === 'file') {
        setEngineSwitching(true, '已离开双盘，回到干净播放壳试听流媒体版本。A、B 盘仍保留。');
        setActiveEngine('official');
        setTimeout(() => setEngineSwitching(false), 2000);
      }
      const api = getApiClient();
      await api.parallelLives.previewVersion(confirmingPreview.id);
    }
    setConfirmingPreview(null);
  };

  const handleLoadToDeck = async (deck: 'A' | 'B') => {
    if (!loadToDeckVersion) return;

    setActiveEngine('file');
    setCurrentView('after-hours');
    closeParallelLives();
    setLoadToDeckVersion(null);
  };

  const handleReturnToAfterHours = () => {
    setActiveEngine('file');
    setCurrentView('after-hours');
    closeParallelLives();
  };

  if (!parallelLivesTrackId) return null;

  return (
    <div className="w-80 h-full bg-bg-elevated border-l border-border-subtle flex flex-col">
      <header className="p-4 border-b border-border-subtle flex items-center justify-between">
        <h2 className="font-medium text-text-primary">Parallel Lives</h2>
        <button
          onClick={closeParallelLives}
          className="text-text-secondary hover:text-text-primary p-1"
        >
          <CloseIcon />
        </button>
      </header>

      <div className="p-4 border-b border-border-subtle">
        <p className="text-sm text-text-secondary">
          在同一个播放壳里切换。不另开一层，不打断收听。
        </p>
      </div>

      <div className="flex-1 overflow-auto p-4">
        {loading ? (
          <div className="flex items-center justify-center py-8">
            <div className="animate-spin w-5 h-5 border-2 border-accent border-t-transparent rounded-full" />
          </div>
        ) : versions.length === 0 ? (
          <div className="text-center py-8 text-text-muted text-sm">
            暂无其他版本
          </div>
        ) : (
          <div className="space-y-3">
            {versions.map((version) => (
              <VersionCard
                key={version.id}
                version={version}
                isPlaying={currentTrack?.id === version.trackId && version.versionType === 'studio'}
                onAction={() => handleVersionAction(version)}
              />
            ))}
          </div>
        )}
      </div>

      {activeEngine === 'official' && (
        <div className="p-4 border-t border-border-subtle">
          <Button
            variant="ghost"
            size="sm"
            className="w-full"
            onClick={handleReturnToAfterHours}
          >
            回到 After Hours
          </Button>
        </div>
      )}

      {confirmingPreview && (
        <PreviewConfirmModal
          version={confirmingPreview}
          onConfirm={() => handlePreviewLeaveDeck(true)}
          onCancel={() => handlePreviewLeaveDeck(false)}
        />
      )}

      {loadToDeckVersion && (
        <LoadToDeckModal
          version={loadToDeckVersion}
          onLoadA={() => handleLoadToDeck('A')}
          onLoadB={() => handleLoadToDeck('B')}
          onCancel={() => setLoadToDeckVersion(null)}
        />
      )}
    </div>
  );
}

function VersionCard({
  version,
  isPlaying,
  onAction,
}: {
  version: TrackVersion;
  isPlaying: boolean;
  onAction: () => void;
}) {
  const getActionLabel = () => {
    switch (version.listenAction) {
      case 'switch_in_shell':
        return isPlaying ? '正在听' : '切换';
      case 'preview_leave_deck':
        return '试听';
      case 'load_to_deck':
        return '文件';
      case 'none':
        return version.actionReason || '不可用';
    }
  };

  const canAct = version.listenAction !== 'none' && !isPlaying;

  return (
    <div className="p-3 rounded-lg bg-bg-surface">
      <div className="flex items-start gap-3">
        <Cover
          src={version.coverUrl}
          alt={version.title}
          size="md"
        />
        <div className="flex-1 min-w-0">
          <div className="font-medium text-text-primary truncate text-sm">
            {version.title}
          </div>
          <div className="text-xs text-text-secondary">
            {version.versionLabel}
            {version.year && ` · ${version.year}`}
            {version.source === 'netease' && ' · 网易云'}
          </div>
        </div>
        {canAct ? (
          <Button variant="ghost" size="sm" onClick={onAction}>
            {getActionLabel()}
          </Button>
        ) : (
          <span className={clsx(
            'text-xs',
            isPlaying ? 'text-accent' : 'text-text-muted'
          )}>
            {getActionLabel()}
          </span>
        )}
      </div>
      {version.listenAction === 'load_to_deck' && (
        <p className="text-xs text-text-muted mt-2">
          它已有对应文件，可直接上盘，不必离开工作台
        </p>
      )}
    </div>
  );
}

function PreviewConfirmModal({
  version,
  onConfirm,
  onCancel,
}: {
  version: TrackVersion;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="absolute inset-0 bg-black/50 flex items-center justify-center p-4">
      <div className="bg-bg-elevated rounded-lg p-4 max-w-xs">
        <h3 className="font-medium text-text-primary mb-2">
          试听这个版本会先离开双盘，回到干净播放壳试听流媒体版本。A、B 盘会保留。
        </h3>
        <div className="flex gap-2 mt-4">
          <Button variant="primary" size="sm" onClick={onConfirm}>
            试听并离开双盘
          </Button>
          <Button variant="ghost" size="sm" onClick={onCancel}>
            先不试听
          </Button>
        </div>
      </div>
    </div>
  );
}

function LoadToDeckModal({
  version,
  onLoadA,
  onLoadB,
  onCancel,
}: {
  version: TrackVersion;
  onLoadA: () => void;
  onLoadB: () => void;
  onCancel: () => void;
}) {
  return (
    <div className="absolute inset-0 bg-black/50 flex items-center justify-center p-4">
      <div className="bg-bg-elevated rounded-lg p-4 max-w-xs">
        <p className="text-sm text-text-secondary mb-3">
          放到哪一路？默认不覆盖正在练的 A 盘。
        </p>
        <div className="flex gap-2">
          <Button variant="outline" size="sm" onClick={onLoadA}>
            放到 A 盘
          </Button>
          <Button variant="primary" size="sm" onClick={onLoadB}>
            放到 B 盘
          </Button>
        </div>
        <button
          onClick={onCancel}
          className="text-xs text-text-muted mt-3 hover:text-text-secondary"
        >
          取消
        </button>
      </div>
    </div>
  );
}

function CloseIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
      <path d="M12.8 3.2a.7.7 0 0 0-1 0L8 7 4.2 3.2a.7.7 0 1 0-1 1L7 8l-3.8 3.8a.7.7 0 1 0 1 1L8 9l3.8 3.8a.7.7 0 1 0 1-1L9 8l3.8-3.8a.7.7 0 0 0 0-1z" />
    </svg>
  );
}
