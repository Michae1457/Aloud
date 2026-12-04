'use client';

import { useState, useEffect, useCallback, type ReactNode } from 'react';
import {
  getApiClient,
  ApiRequestError,
  CATALOG_SEARCH_NEXT_STEP,
  CATALOG_SEARCH_PENDING,
  STREAM_REJECTED_NEXT_STEP,
  officialShellNotice,
} from '@/api';
import { usePlaybackStore } from '@/store/playback';
import { useAppStore } from '@/store/app';
import type { Track, QueueItem, SearchResult } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { SourceBadge } from '@/components/ui/Badge';
import { Button } from '@/components/ui/Button';
import { TrackItem } from '@/components/ui/TrackItem';
import { SearchBar } from './SearchBar';

export function QuietRoomView() {
  const playbackState = usePlaybackStore((s) => s.state);
  const queue = usePlaybackStore((s) => s.queue);
  const setQueue = usePlaybackStore((s) => s.setQueue);
  const openParallelLives = useAppStore((s) => s.openParallelLives);
  const openTeachStructure = useAppStore((s) => s.openTeachStructure);
  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const setEngineSwitching = useAppStore((s) => s.setEngineSwitching);

  const [searchQuery, setSearchQuery] = useState('');
  const [searchResults, setSearchResults] = useState<SearchResult | null>(null);
  const [isSearching, setIsSearching] = useState(false);
  const [searchHint, setSearchHint] = useState<string | null>(null);
  const [playbackNotice, setPlaybackNotice] = useState<string | null>(null);

  useEffect(() => {
    const api = getApiClient();
    const unsubscribe = api.queue.subscribeQueue(setQueue);
    return unsubscribe;
  }, [setQueue]);

  const handleSearch = useCallback(async (query: string) => {
    setSearchQuery(query);
    setSearchHint(null);
    if (!query.trim()) {
      setSearchResults(null);
      return;
    }

    setIsSearching(true);
    try {
      const api = getApiClient();
      // Typed gap: do not call /v1/catalog/search until Hayden console check lands.
      const results = await api.search.search(query);
      setSearchResults(results);
      if (results.tracks.length === 0) {
        setSearchHint(CATALOG_SEARCH_NEXT_STEP);
      }
    } catch (error) {
      setSearchResults({ tracks: [], hasMore: false, total: 0 });
      if (
        error instanceof ApiRequestError &&
        error.code === CATALOG_SEARCH_PENDING
      ) {
        setSearchHint(error.message || CATALOG_SEARCH_NEXT_STEP);
      } else {
        setSearchHint(CATALOG_SEARCH_NEXT_STEP);
      }
    } finally {
      setIsSearching(false);
    }
  }, []);

  const handlePlayTrack = async (track: Track) => {
    setPlaybackNotice(null);
    try {
      await getApiClient().player.playTrack(track.id, track.sourceId);
    } catch (error) {
      setPlaybackNotice(
        officialShellNotice(error) ??
          (error instanceof ApiRequestError && error.code === 'UNREACHABLE'
            ? '连不上本机播放服务。确认应用已启动后再试一次。'
            : '这首没有开始播放。再试一次。')
      );
    }
  };

  const handleAddToQueue = async (track: Track) => {
    const api = getApiClient();
    await api.queue.addToQueue(track.id);
  };

  const handleLoadToDeckA = async (track?: Track | null) => {
    const api = getApiClient();
    const target = track || playbackState.currentTrack;
    if (!target) return;

    setEngineSwitching(true, '正在切到文件引擎…');
    try {
      let assetId = target.fileConfirmed ? target.filePath || target.id : null;
      if (!assetId || target.source === 'netease') {
        const resolved = await api.library.resolveSource(target.id);
        if (resolved.localAsset && resolved.canHandoffToFile) {
          assetId = resolved.localAsset.id;
        }
      }
      if (!assetId) {
        setEngineSwitching(false, '这首还没有确认的本地文件，先听结构或添加文件。');
        setTimeout(() => setEngineSwitching(false, null), 2400);
        openTeachStructure(target);
        return;
      }
      await api.playback.handoffToFile(assetId);
      await api.fileEngine.loadToDeck('A', assetId, true);
      setActiveEngine('file');
      setCurrentView('after-hours');
    } catch (error) {
      const hint =
        error instanceof ApiRequestError && error.isStreamRejected()
          ? STREAM_REJECTED_NEXT_STEP
          : '切到文件引擎失败。确认文件库与 file-engine 已启动。';
      setEngineSwitching(false, hint);
      setTimeout(() => setEngineSwitching(false, null), 2400);
      return;
    }
    setEngineSwitching(false, null);
  };

  const { currentTrack } = playbackState;

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden">
      <header className="flex-shrink-0 px-6 pt-6 pb-4 flex items-start justify-between gap-6">
        <h1 className="text-2xl font-semibold text-text-primary">Quiet Room</h1>
        <div className="flex-1 max-w-md">
          <SearchBar onSearch={handleSearch} />
          {searchHint && (
            <p className="text-sm text-text-muted mt-2">{searchHint}</p>
          )}
        </div>
      </header>
      {playbackNotice && (
        <p className="px-6 pb-2 text-sm text-text-muted">{playbackNotice}</p>
      )}

      <div className="flex-1 min-h-0 overflow-y-auto overflow-x-hidden">
        {searchQuery && searchResults ? (
          <div className="px-6 pb-6">
            <SearchResults
              results={searchResults}
              isSearching={isSearching}
              onPlay={handlePlayTrack}
              onAddToQueue={handleAddToQueue}
              openTeachStructure={openTeachStructure}
              onLoadToDeckA={(t) => handleLoadToDeckA(t)}
            />
          </div>
        ) : (
          <div className="flex min-h-full items-center px-6 py-8">
            <NowPlaying
              key={currentTrack?.id ?? 'empty'}
              track={currentTrack}
              onOpenParallelLives={() => currentTrack && openParallelLives(currentTrack.id)}
              onOpenTeach={() => currentTrack && openTeachStructure(currentTrack)}
              onLoadToDeckA={() => handleLoadToDeckA(currentTrack)}
            >
              <Queue
                items={queue}
                currentTrackId={currentTrack?.id}
                onPlay={handlePlayTrack}
              />
            </NowPlaying>
          </div>
        )}
      </div>
    </div>
  );
}

function NowPlaying({
  track,
  onOpenParallelLives,
  onOpenTeach,
  onLoadToDeckA,
  children,
}: {
  track: Track | null;
  onOpenParallelLives: () => void;
  onOpenTeach: () => void;
  onLoadToDeckA: () => void;
  children?: ReactNode;
}) {
  const [localFileConfirmed, setLocalFileConfirmed] = useState(false);
  const [localFileRejected, setLocalFileRejected] = useState(false);
  const [pendingMatchId, setPendingMatchId] = useState<string | null>(null);

  useEffect(() => {
    if (!track || track.source !== 'netease') return;
    let cancelled = false;
    (async () => {
      try {
        const api = getApiClient();
        const resolved = await api.library.resolveSource(track.id);
        if (cancelled) return;
        const pending = resolved.pendingMatches?.find(
          (m) => !m.confirmed && !m.rejected
        );
        setPendingMatchId(pending?.id || null);
        if (resolved.localAsset && resolved.canHandoffToFile) {
          setLocalFileConfirmed(true);
        }
      } catch {
        // leave defaults
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [track]);

  const fileConfirmed = track ? track.fileConfirmed || localFileConfirmed : false;
  const showFileMatchPrompt =
    !!track &&
    (track.hasFile || pendingMatchId) &&
    !track.fileConfirmed &&
    !localFileConfirmed &&
    !localFileRejected;

  return (
    <div className="flex w-full min-w-0 items-end gap-[40px]">
      <div className="w-[352px] flex-shrink-0">
        <div
          className="overflow-hidden rounded-lg bg-bg-surface"
          style={{ width: 352, height: 352 }}
        >
          {track ? (
            <Cover
              src={track.coverUrl}
              alt={track.title}
              size="xl"
              className="h-full w-full !h-full !w-full"
            />
          ) : (
            <div className="flex h-full w-full items-center justify-center">
              <span className="text-text-muted">选择一首歌开始播放</span>
            </div>
          )}
        </div>
      </div>

      <div className="min-w-0 flex-1">
        {track && (
          <div>
            <h2
              className="mb-2 font-semibold leading-tight text-text-primary"
              style={{ fontSize: 40 }}
            >
              {track.title}
            </h2>
            <div className="mb-5 text-text-secondary">
              <span>{track.artist}</span>
              {track.album && (
                <>
                  <span className="mx-1.5">·</span>
                  <span>{track.album}</span>
                </>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <SourceBadge source={track.source} hasFile={fileConfirmed} />
              <Button variant="secondary" size="sm" onClick={onOpenParallelLives}>
                Parallel Lives
              </Button>
              {fileConfirmed ? (
                <Button variant="primary" size="sm" onClick={onLoadToDeckA}>
                  放到 A 盘练
                </Button>
              ) : (
                <Button variant="primary" size="sm" onClick={onOpenTeach}>
                  听结构
                </Button>
              )}
            </div>

            {showFileMatchPrompt && (
              <div className="mt-4 rounded-lg bg-bg-surface p-3">
                <p className="mb-3 text-sm text-text-secondary">
                  这首可能对应你的这个文件，是这一首吗？
                </p>
                <div className="flex gap-2">
                  <Button
                    variant="primary"
                    size="sm"
                    onClick={async () => {
                      if (pendingMatchId) {
                        try {
                          await getApiClient().library.confirmMatch(pendingMatchId, true);
                        } catch {
                          // still allow local confirm for UI
                        }
                      }
                      setLocalFileConfirmed(true);
                    }}
                  >
                    就是这一首
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={async () => {
                      if (pendingMatchId) {
                        try {
                          await getApiClient().library.confirmMatch(pendingMatchId, false);
                        } catch {
                          // ignore
                        }
                      }
                      setLocalFileRejected(true);
                    }}
                  >
                    不是
                  </Button>
                </div>
              </div>
            )}
          </div>
        )}

        {children && (
          <div className={track ? 'mt-8' : undefined}>{children}</div>
        )}
      </div>
    </div>
  );
}

function Queue({
  items,
  currentTrackId,
  onPlay,
}: {
  items: QueueItem[];
  currentTrackId?: string;
  onPlay: (track: Track) => void;
}) {
  return (
    <div className="min-w-0">
      <h3 className="text-sm font-medium text-text-secondary mb-3">接下来</h3>
      {items.length === 0 ? (
        <div className="text-sm">
          <p className="text-text-muted">队列还是空的。</p>
          <p className="text-text-tertiary">搜索一首歌，点添加放进接下来。</p>
        </div>
      ) : (
        <div className="space-y-1">
          {items.slice(0, 10).map((item) => (
            <TrackItem
              key={item.id}
              track={item.track}
              isActive={item.track.id === currentTrackId}
              onClick={() => onPlay(item.track)}
              size="sm"
            />
          ))}
          {items.length > 10 && (
            <div className="text-text-muted text-sm py-2">
              还有 {items.length - 10} 首
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function SearchResults({
  results,
  isSearching,
  onPlay,
  onAddToQueue,
  openTeachStructure,
  onLoadToDeckA,
}: {
  results: SearchResult;
  isSearching: boolean;
  onPlay: (track: Track) => void;
  onAddToQueue: (track: Track) => void;
  openTeachStructure: (track: Track) => void;
  onLoadToDeckA: (track: Track) => void;
}) {
  if (isSearching) {
    return (
      <div className="flex items-center justify-center py-12">
        <div className="animate-spin w-6 h-6 border-2 border-accent border-t-transparent rounded-full" />
      </div>
    );
  }

  if (results.tracks.length === 0) {
    return (
      <div className="py-12 text-center">
        <p className="text-text-secondary mb-2">没有找到</p>
        <p className="text-text-muted text-sm">
          换个关键词再搜一次，搜索框还在上面。
        </p>
      </div>
    );
  }

  return (
    <div>
      <h3 className="text-sm font-medium text-text-secondary mb-3">
        搜索结果 · {results.total} 首
      </h3>
      <div className="space-y-1">
        {results.tracks.map((track) => (
          <div
            key={track.id}
            className="group flex items-center gap-3 p-3 rounded-lg hover:bg-bg-hover transition-colors"
          >
            <Cover
              src={track.coverUrl}
              alt={track.title}
              size="md"
              title={track.title}
            />
            <div className="flex-1 min-w-0">
              <div className="font-medium text-text-primary truncate">{track.title}</div>
              <div className="text-sm text-text-secondary truncate">{track.artist}</div>
            </div>
            <div className="flex items-center gap-2">
              <SourceBadge source={track.source} hasFile={track.fileConfirmed} />
            </div>
            <div className="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition-opacity">
              <Button variant="ghost" size="sm" onClick={() => onPlay(track)}>
                播放
              </Button>
              <Button variant="ghost" size="sm" onClick={() => onAddToQueue(track)}>
                添加
              </Button>
              {!track.fileConfirmed && (
                <Button variant="ghost" size="sm" onClick={() => openTeachStructure(track)}>
                  听结构
                </Button>
              )}
              {track.fileConfirmed && (
                <Button variant="ghost" size="sm" onClick={() => onLoadToDeckA(track)}>
                  放到 A 盘练
                </Button>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
