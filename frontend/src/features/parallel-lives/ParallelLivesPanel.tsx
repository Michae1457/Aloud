'use client';

import { useState, useEffect } from 'react';
import { clsx } from 'clsx';
import { getApiClient } from '@/api';
import { useAppStore } from '@/store/app';
import { usePlaybackStore } from '@/store/playback';
import { useDecksStore } from '@/store/decks';
import type { TrackVersion } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { Button } from '@/components/ui/Button';

export function ParallelLivesPanel() {
  const parallelLivesTrackId = useAppStore((s) => s.parallelLivesTrackId);
  const closeParallelLives = useAppStore((s) => s.closeParallelLives);
  const activeEngine = useAppStore((s) => s.activeEngine);
  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const setEngineSwitching = useAppStore((s) => s.setEngineSwitching);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const currentTrack = usePlaybackStore((s) => s.state.currentTrack);
  const deckA = useDecksStore((s) => s.deckA);
  const deckB = useDecksStore((s) => s.deckB);

  const [versions, setVersions] = useState<TrackVersion[]>([]);
  const [loading, setLoading] = useState(true);
  const [hint, setHint] = useState<string | null>(null);
  const [confirmingPreview, setConfirmingPreview] = useState<TrackVersion | null>(null);
  const [loadToDeckVersion, setLoadToDeckVersion] = useState<TrackVersion | null>(null);

  useEffect(() => {
    if (!parallelLivesTrackId) return;

    const loadVersions = async () => {
      setLoading(true);
      setHint(null);
      try {
        const api = getApiClient();
        const reachable = await api.readiness.listenReachable();
        if (!reachable) {
          setVersions([]);
          setHint(
            'Parallel Lives 依赖 aloud-listen。模块可达后会列出版本；官方检索仍需开放平台授权。'
          );
          return;
        }
        const data = await api.parallelLives.getVersions(parallelLivesTrackId, {
          layer: activeEngine,
          deckA: deckA.track?.filePath || deckA.track?.id,
          deckB: deckB.track?.filePath || deckB.track?.id,
        });
        setVersions(data);
        if (data.length === 0) {
          setHint('暂无其他版本，或官方目录尚未接入。');
        }
      } catch {
        setVersions([]);
        setHint('加载对照失败。');
      } finally {
        setLoading(false);
      }
    };

    loadVersions();
  }, [parallelLivesTrackId, activeEngine, deckA.track, deckB.track]);

  const handleVersionAction = (version: TrackVersion) => {
    switch (version.listenAction) {
      case 'switch_in_shell':
        void handleSwitchInShell(version);
        break;
      case 'preview_leave_deck':
        setLoadToDeckVersion(null);
        setConfirmingPreview(version);
        break;
      case 'load_to_deck':
        setConfirmingPreview(null);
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
      const api = getApiClient();
      if (activeEngine === 'file') {
        setEngineSwitching(true, '已离开双盘，回到干净播放壳试听流媒体版本。A、B 盘仍保留。');
        try {
          await api.fileEngine.preserveSession();
        } catch {
          // keep going — preserve is best-effort
        }
        setActiveEngine('official');
        setTimeout(() => setEngineSwitching(false), 2000);
      }
      await api.parallelLives.previewVersion(confirmingPreview.id);
    }
    setConfirmingPreview(null);
  };

  const handleLoadToDeck = async (deck: 'A' | 'B') => {
    if (!loadToDeckVersion) return;
    const api = getApiClient();
    try {
      await api.parallelLives.loadVersionToDeck(loadToDeckVersion.id, deck);
      setActiveEngine('file');
      setCurrentView('after-hours');
      closeParallelLives();
    } catch {
      setHint('上盘失败。确认该版本已有对应文件。');
    }
    setLoadToDeckVersion(null);
  };

  const handleReturnToAfterHours = async () => {
    const api = getApiClient();
    setEngineSwitching(true, '回到 After Hours…');
    try {
      await api.player.stop();
      await api.fileEngine.resumeSession();
    } catch {
      // still navigate
    }
    setActiveEngine('file');
    setCurrentView('after-hours');
    closeParallelLives();
    setEngineSwitching(false, null);
  };

  if (!parallelLivesTrackId) return null;

  const showConfirmFooter = Boolean(confirmingPreview || loadToDeckVersion);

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
        {hint && <p className="text-xs text-text-muted mt-2">{hint}</p>}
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
          <div className="space-y-4">
            {versions.map((version) => (
              <VersionRow
                key={version.id}
                version={version}
                isPlaying={currentTrack?.id === version.id}
                onAction={() => handleVersionAction(version)}
              />
            ))}
          </div>
        )}
      </div>

      {activeEngine === 'official' && !showConfirmFooter && (
        <div className="p-4 border-t border-border-subtle">
          <Button
            variant="ghost"
            size="sm"
            className="w-full"
            onClick={() => void handleReturnToAfterHours()}
          >
            回到 After Hours
          </Button>
        </div>
      )}

      {confirmingPreview && (
        <div className="p-4 border-t border-border-subtle space-y-3">
          <p className="text-sm text-text-secondary">
            试听这个版本会先离开双盘，回到干净播放；A、B 盘会保留。
          </p>
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" size="sm" onClick={() => handlePreviewLeaveDeck(true)}>
              试听并离开双盘
            </Button>
            <Button variant="ghost" size="sm" onClick={() => handlePreviewLeaveDeck(false)}>
              先不试听
            </Button>
          </div>
        </div>
      )}

      {loadToDeckVersion && (
        <div className="p-4 border-t border-border-subtle space-y-3">
          <p className="text-sm text-text-secondary">
            放到哪一路？默认不覆盖正在练的那一路。
          </p>
          <div className="flex flex-wrap gap-2">
            <Button
              variant="secondary"
              size="sm"
              onClick={() => handleLoadToDeck('A')}
              disabled={Boolean(deckA.track)}
            >
              放到 A 盘
            </Button>
            <Button
              variant="primary"
              size="sm"
              onClick={() => handleLoadToDeck('B')}
              disabled={Boolean(deckB.track)}
            >
              放到 B 盘
            </Button>
            <Button variant="ghost" size="sm" onClick={() => setLoadToDeckVersion(null)}>
              取消
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

function VersionRow({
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
        return version.actionReason || '这库里暂无';
    }
  };

  const canAct = version.listenAction !== 'none' && !isPlaying;

  return (
    <div className="py-1">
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
        <p className="text-xs text-text-muted mt-2 pl-[3.25rem]">
          它已有对应文件，可直接上盘，不必离开工作台
        </p>
      )}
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
