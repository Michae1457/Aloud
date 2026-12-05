'use client';

import { useState, useEffect } from 'react';
import { clsx } from 'clsx';
import {
  getApiClient,
  ApiRequestError,
  STREAM_REJECTED_NEXT_STEP,
  officialShellFeedback,
} from '@/api';
import { markPracticeLive } from '@/lib/practiceHandoff';
import { useAppStore } from '@/store/app';
import { usePlaybackStore } from '@/store/playback';
import { useDecksStore } from '@/store/decks';
import type { TrackVersion } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { Button } from '@/components/ui/Button';
import { OfficialLibraryGate } from '@/features/startup/OfficialLibraryGate';

const PANEL_DESCRIPTION = '在这首歌里换版本，收听不中断。';
const EMPTY_VERSIONS = '暂无其他版本。';

export function ParallelLivesPanel() {
  const parallelLivesTrackId = useAppStore((s) => s.parallelLivesTrackId);
  const closeParallelLives = useAppStore((s) => s.closeParallelLives);
  const activeEngine = useAppStore((s) => s.activeEngine);
  const currentView = useAppStore((s) => s.currentView);
  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const setEngineSwitching = useAppStore((s) => s.setEngineSwitching);
  const setPlayerNotice = useAppStore((s) => s.setPlayerNotice);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const officialLoggedIn = useAppStore((s) => s.officialLoggedIn);
  const currentTrack = usePlaybackStore((s) => s.state.currentTrack);
  const deckA = useDecksStore((s) => s.deckA);
  const deckB = useDecksStore((s) => s.deckB);

  const [versions, setVersions] = useState<TrackVersion[]>([]);
  const [loading, setLoading] = useState(true);
  const [hint, setHint] = useState<string | null>(null);
  const [confirmingPreview, setConfirmingPreview] = useState<TrackVersion | null>(null);
  const [loadToDeckVersion, setLoadToDeckVersion] = useState<TrackVersion | null>(null);

  const floating = currentView === 'after-hours';

  useEffect(() => {
    if (!officialLoggedIn || !parallelLivesTrackId) return;

    const loadVersions = async () => {
      setLoading(true);
      setHint(null);
      try {
        const api = getApiClient();
        const reachable = await api.readiness.listenReachable();
        if (!reachable) {
          // Empty list only — no implementation / API notes in the panel.
          setVersions([]);
          return;
        }
        // Exact Nolan: GET /v1/listen/parallel-lives?recordingId= or ?workId=
        // Optional layer / deckA / deckB. Never official-import or catalog search.
        const query: { recordingId?: string; workId?: string } = {
          recordingId: parallelLivesTrackId,
        };
        if (activeEngine === 'file' && parallelLivesTrackId) {
          try {
            const stats = await api.parallelLives.getStats({
              fileId: parallelLivesTrackId,
            });
            if (stats.workId) query.workId = stats.workId;
          } catch {
            // stats optional — still query by recordingId
          }
        }
        const data = await api.parallelLives.getVersions(query, {
          layer: activeEngine,
          deckA: deckA.track?.filePath || deckA.track?.id,
          deckB: deckB.track?.filePath || deckB.track?.id,
        });
        setVersions(data);
      } catch {
        setVersions([]);
        setHint('加载对照失败。');
      } finally {
        setLoading(false);
      }
    };

    loadVersions();
  }, [officialLoggedIn, parallelLivesTrackId, activeEngine, deckA.track, deckB.track]);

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
    try {
      const api = getApiClient();
      // Playback goes through Hayden shell; version list stays /v1/listen only.
      await api.parallelLives.switchToVersion(version.id);
    } catch (error) {
      const feedback = officialShellFeedback(error);
      if (feedback) {
        setPlayerNotice(feedback.message, feedback.action ?? null);
        return;
      }
      setHint('切换失败。');
    }
  };

  const handlePreviewLeaveDeck = async (listen: boolean) => {
    if (!confirmingPreview) return;

    if (listen) {
      const api = getApiClient();
      if (activeEngine === 'file') {
        setEngineSwitching(true, '已离开双盘，回到干净播放壳试听流媒体版本。A、B 盘仍保留。');
        try {
          // Exact: /v1/practice/sessions/:id/preserve then hand-off/to-official
          await api.fileEngine.preserveSession();
        } catch {
          // keep going — preserve is best-effort
        }
        setActiveEngine('official');
        setTimeout(() => setEngineSwitching(false), 2000);
      }
      try {
        await api.parallelLives.previewVersion(confirmingPreview.id);
      } catch (error) {
        const feedback = officialShellFeedback(error);
        if (feedback) {
          setPlayerNotice(feedback.message, feedback.action ?? null);
        } else {
          setHint('试听失败。');
        }
      }
    }
    setConfirmingPreview(null);
  };

  const handleLoadToDeck = async (deck: 'A' | 'B') => {
    if (!loadToDeckVersion) return;
    const api = getApiClient();
    try {
      // fileId from /v1/listen/recordings → /v1/engine/decks/:deck/load
      await api.parallelLives.loadVersionToDeck(loadToDeckVersion.id, deck);
      markPracticeLive();
      setActiveEngine('file');
      setCurrentView('after-hours');
      closeParallelLives();
    } catch (error) {
      if (error instanceof ApiRequestError && error.isStreamRejected()) {
        setHint(STREAM_REJECTED_NEXT_STEP);
      } else if (error instanceof ApiRequestError && error.code === 'LISTEN_FIELD_GAP') {
        setHint('上盘失败。');
      } else {
        setHint('上盘失败。');
      }
    }
    setLoadToDeckVersion(null);
  };

  const handleReturnToAfterHours = async () => {
    const api = getApiClient();
    setEngineSwitching(true, '回到 After Hours…');
    try {
      await api.player.stop();
    } catch {
      // Official output may already be idle.
    }
    useAppStore.setState({ practicePreserved: false });
    setActiveEngine('file');
    setCurrentView('after-hours');
    closeParallelLives();
    try {
      await api.fileEngine.resumeSession();
    } catch {
      // still on the desk
    }
    setEngineSwitching(false, null);
  };

  if (!parallelLivesTrackId) return null;

  if (!officialLoggedIn) {
    const unlogged = (
      <>
        <header
          className={clsx(
            'flex items-center justify-between gap-3',
            floating ? 'px-3.5 pt-3.5 pb-2' : 'px-[22px] pt-5 pb-0'
          )}
        >
          <h2
            className={clsx(
              'font-[560] text-text-primary',
              floating ? 'text-sm' : 'text-[16px] tracking-[-0.02em]'
            )}
          >
            Parallel Lives
          </h2>
          <button
            type="button"
            onClick={closeParallelLives}
            className="p-1 text-text-secondary hover:text-text-primary"
            aria-label="关闭"
          >
            <CloseIcon />
          </button>
        </header>
        <div className={floating ? 'px-3.5 pt-2 pb-4' : 'px-[22px] pt-6 pb-8'}>
          <OfficialLibraryGate />
        </div>
      </>
    );

    if (floating) {
      return (
        <div className="pl-float pl-float-login" data-overlay="parallel-lives">
          {unlogged}
        </div>
      );
    }

    return (
      <div
        className="pl-panel-unlogged flex h-full w-[380px] flex-shrink-0 flex-col"
        data-overlay="parallel-lives"
      >
        {unlogged}
      </div>
    );
  }

  const showConfirmFooter = Boolean(confirmingPreview || loadToDeckVersion);
  const empty = !loading && versions.length === 0;

  const body = (
    <>
      <header
        className={clsx(
          'flex items-center justify-between gap-3',
          floating ? 'px-3.5 pt-3.5 pb-2' : 'p-4 border-b border-border-subtle'
        )}
      >
        <h2 className="font-medium text-text-primary">Parallel Lives</h2>
        <button
          type="button"
          onClick={closeParallelLives}
          className="text-text-secondary hover:text-text-primary p-1"
        >
          <CloseIcon />
        </button>
      </header>

      <div className={clsx(floating ? 'px-3.5 pb-2' : 'p-4 border-b border-border-subtle')}>
        <p className="text-sm text-text-secondary">{PANEL_DESCRIPTION}</p>
        {hint && <p className="text-xs text-text-muted mt-2">{hint}</p>}
      </div>

      <div
        className={clsx(
          'overflow-auto',
          floating ? 'flex-1 min-h-0 px-3.5 pb-3' : 'flex-1 p-4',
          empty && floating && 'pl-float-empty !px-6'
        )}
      >
        {loading ? (
          <div className="flex items-center justify-center py-8">
            <div className="animate-spin w-5 h-5 border-2 border-accent border-t-transparent rounded-full" />
          </div>
        ) : empty ? (
          <div
            className={clsx(
              floating
                ? ''
                : 'h-full min-h-[200px] flex items-center justify-center text-text-tertiary text-sm'
            )}
          >
            {EMPTY_VERSIONS}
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
        <div className={clsx(floating ? 'px-3.5 pb-3' : 'p-4 border-t border-border-subtle')}>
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
        <div
          className={clsx(
            'space-y-3',
            floating ? 'px-3.5 pb-3 border-t border-border-subtle pt-3' : 'p-4 border-t border-border-subtle'
          )}
        >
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
        <div
          className={clsx(
            'space-y-3',
            floating ? 'px-3.5 pb-3 border-t border-border-subtle pt-3' : 'p-4 border-t border-border-subtle'
          )}
        >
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
    </>
  );

  if (floating) {
    return (
      <div className="pl-float" data-overlay="parallel-lives">
        {body}
      </div>
    );
  }

  return (
    <div
      className="w-[380px] h-full bg-bg-elevated border-l border-border-subtle flex flex-col flex-shrink-0"
      data-overlay="parallel-lives"
    >
      {body}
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

  const metaParts: string[] = [];
  if (version.versionLabel) metaParts.push(version.versionLabel);
  if (version.year) metaParts.push(String(version.year));
  if (version.source === 'netease') metaParts.push('网易云');

  return (
    <div className="py-1">
      <div className="flex items-start gap-3">
        {version.coverUrl ? (
          <Cover src={version.coverUrl} alt={version.title || ''} size="md" />
        ) : null}
        <div className="flex-1 min-w-0">
          {version.title && (
            <div className="font-medium text-text-primary truncate text-sm">
              {version.title}
            </div>
          )}
          {metaParts.length > 0 && (
            <div className="text-xs text-text-secondary">{metaParts.join(' · ')}</div>
          )}
        </div>
        {canAct ? (
          <Button variant="ghost" size="sm" onClick={onAction}>
            {getActionLabel()}
          </Button>
        ) : (
          <span
            className={clsx('text-xs', isPlaying ? 'text-accent' : 'text-text-muted')}
          >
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
