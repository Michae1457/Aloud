'use client';

import { useState, useEffect, useCallback, type ReactNode } from 'react';
import { clsx } from 'clsx';
import {
  getApiClient,
  ApiRequestError,
  LOGIN_EXPIRED_NOTICE,
  OFFICIAL_TRACK_UNPLAYABLE_NOTICE,
  QUOTA_EXCEEDED_NOTICE,
  STREAM_REJECTED_NEXT_STEP,
} from '@/api';
import { officialTrackToUi } from '@/api/mappers';
import type { OfficialPlaylistDto, TrackLyricsResponseDto } from '@/api/contracts';
import { usePlaybackStore } from '@/store/playback';
import { useAppStore } from '@/store/app';
import type { Track, QueueItem, SearchResult } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { SourceBadge } from '@/components/ui/Badge';
import { Button } from '@/components/ui/Button';
import { TrackItem } from '@/components/ui/TrackItem';
import { SearchBar } from './SearchBar';
import { OfficialLibraryGate } from '@/features/startup/OfficialLibraryGate';
import { markPracticeLive } from '@/lib/practiceHandoff';
import {
  enqueueOfficialTrack,
  formatLyricText,
  isOfficialTrackPlayable,
  noteOfficialFailure,
  playOfficialTrack,
} from '@/lib/officialShell';

type Panel = 'listen' | 'search' | 'playlists' | 'playlist' | 'daily';
type AuthGate = 'unknown' | 'in' | 'out';

const SEARCH_DEBOUNCE_MS = 300;

export function QuietRoomView() {
  const playbackState = usePlaybackStore((s) => s.state);
  const queue = usePlaybackStore((s) => s.queue);
  const setQueue = usePlaybackStore((s) => s.setQueue);
  const openParallelLives = useAppStore((s) => s.openParallelLives);
  const openTeachStructure = useAppStore((s) => s.openTeachStructure);
  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const setEngineSwitching = useAppStore((s) => s.setEngineSwitching);
  const openSettings = useAppStore((s) => s.openSettings);
  const settingsOpen = useAppStore((s) => s.settingsOpen);
  const setPlayerNotice = useAppStore((s) => s.setPlayerNotice);
  const officialLoggedIn = useAppStore((s) => s.officialLoggedIn);
  const overlayView = useAppStore((s) => s.overlayView);

  const [auth, setAuth] = useState<AuthGate>('unknown');
  const [quotaStopped, setQuotaStopped] = useState(false);
  const [query, setQuery] = useState('');
  const [panel, setPanel] = useState<Panel>('listen');
  const [searchResults, setSearchResults] = useState<SearchResult | null>(null);
  const [searchPhase, setSearchPhase] = useState<'idle' | 'wait' | 'done' | 'error'>('idle');
  const [playlists, setPlaylists] = useState<OfficialPlaylistDto[] | null>(null);
  const [playlistTracks, setPlaylistTracks] = useState<Track[] | null>(null);
  const [playlistTitle, setPlaylistTitle] = useState('');
  const [openPlaylistId, setOpenPlaylistId] = useState<string | null>(null);
  const [dailyTracks, setDailyTracks] = useState<Track[] | null>(null);
  const [listLoading, setListLoading] = useState(false);
  const [lyricsOpen, setLyricsOpen] = useState(false);

  const { currentTrack } = playbackState;
  const blocked = quotaStopped || !officialLoggedIn || auth !== 'in';

  useEffect(() => {
    if (!officialLoggedIn) return;
    const api = getApiClient();
    return api.queue.subscribeQueue(setQueue);
  }, [officialLoggedIn, setQueue]);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const status = await getApiClient().auth.getStatus();
        if (cancelled) return;
        applyLogin(Boolean(status?.loggedIn), setAuth);
      } catch {
        if (!cancelled) setAuth((current) => (current === 'unknown' ? 'out' : current));
      }
    })();

    let unsub = () => {};
    try {
      unsub = getApiClient().auth.subscribeStatus((status) => {
        if (!cancelled) applyLogin(Boolean(status.loggedIn), setAuth);
      });
    } catch {
      // HTTP status above is enough when the socket is down.
    }
    return () => {
      cancelled = true;
      unsub();
    };
  }, [settingsOpen]);

  useEffect(() => {
    if (panel !== 'search') return;
    const q = query.trim();
    if (!q || blocked) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void (async () => {
        try {
          const results = await getApiClient().search.search(q);
          if (cancelled) return;
          setSearchResults(results);
          setSearchPhase('done');
        } catch (error) {
          if (cancelled) return;
          rememberFailure(error, setQuotaStopped, setAuth);
          setSearchResults(null);
          setSearchPhase('error');
        }
      })();
    }, SEARCH_DEBOUNCE_MS);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [panel, query, blocked]);

  useEffect(() => {
    if (panel !== 'playlists' || blocked) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void (async () => {
        setListLoading(true);
        try {
          const dto = await getApiClient().search.listPlaylists();
          if (!cancelled) setPlaylists(dto.playlists);
        } catch (error) {
          if (!cancelled) {
            rememberFailure(error, setQuotaStopped, setAuth);
            setPlaylists(null);
          }
        } finally {
          if (!cancelled) setListLoading(false);
        }
      })();
    }, 0);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [panel, blocked]);

  useEffect(() => {
    if (panel !== 'playlist' || !openPlaylistId || blocked) return;
    let cancelled = false;
    const playlistId = openPlaylistId;
    const timer = window.setTimeout(() => {
      void (async () => {
        setListLoading(true);
        try {
          const dto = await getApiClient().search.getPlaylistTracks(playlistId);
          if (!cancelled) {
            setPlaylistTracks(dto.tracks.map((track) => officialTrackToUi(track)));
          }
        } catch (error) {
          if (!cancelled) {
            rememberFailure(error, setQuotaStopped, setAuth);
            setPlaylistTracks(null);
          }
        } finally {
          if (!cancelled) setListLoading(false);
        }
      })();
    }, 0);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [panel, openPlaylistId, blocked]);

  useEffect(() => {
    if (panel !== 'daily' || blocked) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void (async () => {
        setListLoading(true);
        try {
          const dto = await getApiClient().search.dailyRecommend();
          if (!cancelled) {
            setDailyTracks(dto.tracks.map((track) => officialTrackToUi(track)));
          }
        } catch (error) {
          if (!cancelled) {
            rememberFailure(error, setQuotaStopped, setAuth);
            setDailyTracks(null);
          }
        } finally {
          if (!cancelled) setListLoading(false);
        }
      })();
    }, 0);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [panel, blocked]);

  const onLyricsFailure = useCallback((error: unknown) => {
    rememberFailure(error, setQuotaStopped, setAuth);
  }, []);

  const onQueryChange = useCallback((value: string) => {
    setQuery(value);
    if (!value.trim()) {
      setSearchResults(null);
      setSearchPhase('idle');
      setPanel((current) => (current === 'search' ? 'listen' : current));
      return;
    }
    setSearchPhase('wait');
    setSearchResults(null);
    setPanel('search');
  }, []);

  const leaveSearch = () => {
    setQuery('');
    setSearchResults(null);
    setSearchPhase('idle');
  };

  const togglePlaylists = () => {
    setPanel((current) =>
      current === 'playlists' || current === 'playlist' ? 'listen' : 'playlists'
    );
    leaveSearch();
  };

  const toggleDaily = () => {
    setPanel((current) => (current === 'daily' ? 'listen' : 'daily'));
    leaveSearch();
  };

  const openPlaylist = (playlist: OfficialPlaylistDto) => {
    setOpenPlaylistId(playlist.id);
    setPlaylistTitle(playlist.name);
    setPlaylistTracks(null);
    setPanel('playlist');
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
      markPracticeLive();
      setActiveEngine('file');
      setCurrentView('after-hours');
    } catch (error) {
      const hint =
        error instanceof ApiRequestError && error.isStreamRejected()
          ? STREAM_REJECTED_NEXT_STEP
          : '切到文件引擎失败。确认文件库与 file-engine 已启动。';
      setEngineSwitching(false, hint);
      setTimeout(() => setEngineSwitching(false, null), 2400);
    }
  };

  const runTransport = async (track: Track, action: 'play' | 'queue') => {
    // List playable=false is advisory — still attempt official play/queue.
    if (quotaStopped) {
      setPlayerNotice(QUOTA_EXCEEDED_NOTICE, null);
      return;
    }
    if (auth !== 'in') {
      setPlayerNotice(LOGIN_EXPIRED_NOTICE, 'relogin');
      return;
    }
    const result =
      action === 'play' ? await playOfficialTrack(track) : await enqueueOfficialTrack(track);
    if (result === 'quota') setQuotaStopped(true);
    if (result === 'relogin') setAuth('out');
  };

  if (!officialLoggedIn) {
    return (
      <div
        className="flex h-full flex-1 flex-col overflow-hidden"
        data-surface="quiet-room-unlogged"
      >
        <header className="flex-shrink-0 px-7 pt-[18px] pb-1.5">
          <h1 className="text-[20px] font-[560] leading-none tracking-[-0.03em] text-text-primary">
            Quiet Room
          </h1>
        </header>
        <div className="flex min-h-0 flex-1 flex-col justify-center overflow-auto px-7 py-5">
          {overlayView === 'parallel-lives' ? null : <OfficialLibraryGate />}
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-1 flex-col overflow-hidden">
      <header className="flex flex-shrink-0 items-center justify-between gap-6 px-6 pb-4 pt-6">
        <h1 className="shrink-0 text-2xl font-semibold text-text-primary">Quiet Room</h1>
        <div className="flex min-w-0 items-center justify-end gap-5">
          <HeaderTextButton
            active={panel === 'playlists' || panel === 'playlist'}
            onClick={togglePlaylists}
          >
            歌单
          </HeaderTextButton>
          <HeaderTextButton active={panel === 'daily'} onClick={toggleDaily}>
            每日推荐
          </HeaderTextButton>
          <SearchBar value={query} onSearch={onQueryChange} className="w-72 shrink-0" />
        </div>
      </header>

      <div className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
        {panel === 'listen' ? (
          <div className="flex min-h-full items-center px-6 py-8">
            <ListeningStage
              track={currentTrack}
              queue={queue}
              auth={auth}
              quotaStopped={quotaStopped}
              lyricsOpen={lyricsOpen && Boolean(currentTrack)}
              onToggleLyrics={() => setLyricsOpen((open) => !open)}
              onOpenParallelLives={() => currentTrack && openParallelLives(currentTrack.id)}
              onOpenTeach={() => currentTrack && openTeachStructure(currentTrack)}
              onLoadToDeckA={() => void handleLoadToDeckA(currentTrack)}
              onPlay={(track) => void runTransport(track, 'play')}
              onLyricsFailure={onLyricsFailure}
            />
          </div>
        ) : (
          <div className="px-6 pb-6" data-quiet-panel={panel}>
            <CatalogBody
              panel={panel}
              auth={auth}
              quotaStopped={quotaStopped}
              searchPhase={searchPhase}
              searchResults={searchResults}
              playlists={playlists}
              playlistTitle={playlistTitle}
              playlistTracks={playlistTracks}
              dailyTracks={dailyTracks}
              listLoading={listLoading}
              onOpenSettings={openSettings}
              onBackToPlaylists={() => setPanel('playlists')}
              onOpenPlaylist={openPlaylist}
              onPlay={(track) => void runTransport(track, 'play')}
              onEnqueue={(track) => void runTransport(track, 'queue')}
              onTeach={openTeachStructure}
              onLoadToDeck={(track) => void handleLoadToDeckA(track)}
            />
          </div>
        )}
      </div>
    </div>
  );
}

function applyLogin(loggedIn: boolean, setAuth: (auth: AuthGate) => void) {
  setAuth(loggedIn ? 'in' : 'out');
  if (!loggedIn) return;
  const { playerNotice, playerNoticeAction, setPlayerNotice } = useAppStore.getState();
  if (playerNoticeAction === 'relogin' || playerNotice === LOGIN_EXPIRED_NOTICE) {
    setPlayerNotice(null, null);
  }
}

function rememberFailure(
  error: unknown,
  setQuotaStopped: (value: boolean) => void,
  setAuth: (auth: AuthGate) => void
) {
  const kind = noteOfficialFailure(error);
  if (kind === 'quota') setQuotaStopped(true);
  if (kind === 'relogin') setAuth('out');
}

function HeaderTextButton({
  active,
  onClick,
  children,
}: {
  active: boolean;
  onClick: () => void;
  children: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-pressed={active}
      className={clsx(
        'whitespace-nowrap text-sm transition-colors',
        active ? 'font-medium text-text-primary' : 'text-text-secondary hover:text-text-primary'
      )}
    >
      {children}
    </button>
  );
}

function CatalogBody({
  panel,
  auth,
  quotaStopped,
  searchPhase,
  searchResults,
  playlists,
  playlistTitle,
  playlistTracks,
  dailyTracks,
  listLoading,
  onOpenSettings,
  onBackToPlaylists,
  onOpenPlaylist,
  onPlay,
  onEnqueue,
  onTeach,
  onLoadToDeck,
}: {
  panel: Exclude<Panel, 'listen'>;
  auth: AuthGate;
  quotaStopped: boolean;
  searchPhase: 'idle' | 'wait' | 'done' | 'error';
  searchResults: SearchResult | null;
  playlists: OfficialPlaylistDto[] | null;
  playlistTitle: string;
  playlistTracks: Track[] | null;
  dailyTracks: Track[] | null;
  listLoading: boolean;
  onOpenSettings: () => void;
  onBackToPlaylists: () => void;
  onOpenPlaylist: (playlist: OfficialPlaylistDto) => void;
  onPlay: (track: Track) => void;
  onEnqueue: (track: Track) => void;
  onTeach: (track: Track) => void;
  onLoadToDeck: (track: Track) => void;
}) {
  if (quotaStopped) {
    return (
      <p className="max-w-xl py-6 text-sm text-text-secondary">{QUOTA_EXCEEDED_NOTICE}</p>
    );
  }
  if (auth === 'unknown') {
    return <p className="py-6 text-sm text-text-muted">正在确认登录状态…</p>;
  }
  if (auth !== 'in') {
    return (
      <div className="max-w-md py-6">
        <p className="text-sm text-text-secondary">{LOGIN_EXPIRED_NOTICE}</p>
        <Button type="button" variant="text" size="sm" className="mt-3" onClick={onOpenSettings}>
          重新登录
        </Button>
      </div>
    );
  }

  return (
    <div>
      {panel === 'search' && (
        <SearchResults
          results={searchResults}
          phase={searchPhase}
          onPlay={onPlay}
          onEnqueue={onEnqueue}
          onTeach={onTeach}
          onLoadToDeck={onLoadToDeck}
        />
      )}
      {panel === 'playlists' && (
        <PlaylistList playlists={playlists} loading={listLoading} onOpen={onOpenPlaylist} />
      )}
      {panel === 'playlist' && (
        <TrackList
          title={playlistTitle || '歌单'}
          tracks={playlistTracks}
          loading={listLoading}
          empty="这个歌单里没有曲目。"
          onBack={onBackToPlaylists}
          onPlay={onPlay}
          onEnqueue={onEnqueue}
          onTeach={onTeach}
          onLoadToDeck={onLoadToDeck}
        />
      )}
      {panel === 'daily' && (
        <TrackList
          title="每日推荐"
          tracks={dailyTracks}
          loading={listLoading}
          empty="今天没有推荐。"
          onPlay={onPlay}
          onEnqueue={onEnqueue}
          onTeach={onTeach}
          onLoadToDeck={onLoadToDeck}
        />
      )}
    </div>
  );
}

function ListeningStage({
  track,
  queue,
  auth,
  quotaStopped,
  lyricsOpen,
  onToggleLyrics,
  onOpenParallelLives,
  onOpenTeach,
  onLoadToDeckA,
  onPlay,
  onLyricsFailure,
}: {
  track: Track | null;
  queue: QueueItem[];
  auth: AuthGate;
  quotaStopped: boolean;
  lyricsOpen: boolean;
  onToggleLyrics: () => void;
  onOpenParallelLives: () => void;
  onOpenTeach: () => void;
  onLoadToDeckA: () => void;
  onPlay: (track: Track) => void;
  onLyricsFailure: (error: unknown) => void;
}) {
  const lyricsVisible = lyricsOpen && track?.source === 'netease';
  return (
    <NowPlaying
      track={track}
      lyricsOpen={lyricsVisible}
      onToggleLyrics={onToggleLyrics}
      onOpenParallelLives={onOpenParallelLives}
      onOpenTeach={onOpenTeach}
      onLoadToDeckA={onLoadToDeckA}
    >
      {lyricsVisible && track ? (
        <LyricsPane
          key={track.id}
          trackId={track.id}
          auth={auth}
          quotaStopped={quotaStopped}
          onFailure={onLyricsFailure}
        />
      ) : null}
      <div className={lyricsVisible ? 'mt-8' : undefined}>
        <Queue items={queue} currentTrackId={track?.id} onPlay={onPlay} />
      </div>
    </NowPlaying>
  );
}

function NowPlaying({
  track,
  lyricsOpen,
  onToggleLyrics,
  onOpenParallelLives,
  onOpenTeach,
  onLoadToDeckA,
  children,
}: {
  track: Track | null;
  lyricsOpen: boolean;
  onToggleLyrics: () => void;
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
    void (async () => {
      try {
        const resolved = await getApiClient().library.resolveSource(track.id);
        if (cancelled) return;
        const pending = resolved.pendingMatches?.find((m) => !m.confirmed && !m.rejected);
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
    <div className="flex w-full min-w-0 items-end gap-[40px]" data-quiet-panel="listen">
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
              <Button type="button" variant="secondary" size="sm" onClick={onOpenParallelLives}>
                Parallel Lives
              </Button>
              {fileConfirmed ? (
                <Button type="button" variant="primary" size="sm" onClick={onLoadToDeckA}>
                  放到 A 盘练
                </Button>
              ) : (
                <Button type="button" variant="primary" size="sm" onClick={onOpenTeach}>
                  听结构
                </Button>
              )}
              {track.source === 'netease' && (
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  aria-pressed={lyricsOpen}
                  className={lyricsOpen ? 'bg-white/[0.12]' : undefined}
                  onClick={onToggleLyrics}
                >
                  歌词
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
                    type="button"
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
                    type="button"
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

        {children ? <div className={track ? 'mt-8' : undefined}>{children}</div> : null}
      </div>
    </div>
  );
}

function LyricsPane({
  trackId,
  auth,
  quotaStopped,
  onFailure,
}: {
  trackId: string;
  auth: AuthGate;
  quotaStopped: boolean;
  onFailure: (error: unknown) => void;
}) {
  const openSettings = useAppStore((s) => s.openSettings);
  const [lyrics, setLyrics] = useState<string | null>(null);
  const [translated, setTranslated] = useState<string | null>(null);
  const [phase, setPhase] = useState<'loading' | 'ready' | 'failed'>('loading');
  const catalogBlocked = quotaStopped || auth !== 'in';

  useEffect(() => {
    if (catalogBlocked) return;
    let cancelled = false;
    const timer = window.setTimeout(() => {
      void (async () => {
        try {
          const dto: TrackLyricsResponseDto = await getApiClient().search.getLyrics(trackId);
          if (cancelled) return;
          setLyrics(formatLyricText(dto.lyrics || ''));
          setTranslated(dto.translatedLyrics ? formatLyricText(dto.translatedLyrics) : null);
          setPhase('ready');
        } catch (error) {
          if (cancelled) return;
          onFailure(error);
          setLyrics(null);
          setTranslated(null);
          setPhase('failed');
        }
      })();
    }, 0);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [trackId, catalogBlocked, onFailure]);

  if (quotaStopped) {
    return <p className="text-sm text-text-secondary">{QUOTA_EXCEEDED_NOTICE}</p>;
  }
  if (auth !== 'in') {
    return (
      <div>
        <p className="text-sm text-text-secondary">{LOGIN_EXPIRED_NOTICE}</p>
        <Button type="button" variant="text" size="sm" className="mt-2" onClick={openSettings}>
          重新登录
        </Button>
      </div>
    );
  }
  if (phase === 'failed') return null;

  const text = lyrics?.trim() ? lyrics : '';
  return (
    <div
      className="max-h-36 overflow-y-auto whitespace-pre-wrap pr-2 text-sm leading-6 text-text-secondary"
      data-lyrics-pane="open"
    >
      {phase === 'loading' ? '正在读取歌词…' : text || '这首没有歌词。'}
      {translated ? (
        <div className="mt-3 whitespace-pre-wrap text-text-tertiary">{translated}</div>
      ) : null}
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
      <h3 className="mb-3 text-sm font-medium text-text-secondary">接下来</h3>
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
              onClick={() => {
                onPlay(item.track);
              }}
              size="sm"
            />
          ))}
          {items.length > 10 && (
            <div className="py-2 text-sm text-text-muted">还有 {items.length - 10} 首</div>
          )}
        </div>
      )}
    </div>
  );
}

function SearchResults({
  results,
  phase,
  onPlay,
  onEnqueue,
  onTeach,
  onLoadToDeck,
}: {
  results: SearchResult | null;
  phase: 'idle' | 'wait' | 'done' | 'error';
  onPlay: (track: Track) => void;
  onEnqueue: (track: Track) => void;
  onTeach: (track: Track) => void;
  onLoadToDeck: (track: Track) => void;
}) {
  if (phase === 'wait' || (phase === 'idle' && !results)) return <ListSpinner />;
  if (phase === 'error') return null;
  if (!results || results.tracks.length === 0) {
    return (
      <div className="py-6">
        <p className="mb-2 text-text-secondary">没有找到</p>
        <p className="text-sm text-text-muted">换个关键词再搜一次，搜索框还在上面。</p>
      </div>
    );
  }
  return (
    <TrackList
      title={`搜索结果 · ${results.total} 首`}
      tracks={results.tracks}
      loading={false}
      empty="没有找到"
      onPlay={onPlay}
      onEnqueue={onEnqueue}
      onTeach={onTeach}
      onLoadToDeck={onLoadToDeck}
    />
  );
}

function PlaylistList({
  playlists,
  loading,
  onOpen,
}: {
  playlists: OfficialPlaylistDto[] | null;
  loading: boolean;
  onOpen: (playlist: OfficialPlaylistDto) => void;
}) {
  if (loading && !playlists) return <ListSpinner />;
  if (!playlists || playlists.length === 0) {
    return <p className="py-6 text-sm text-text-secondary">还没有创建或收藏的歌单。</p>;
  }
  const created = playlists.filter((playlist) => playlist.kind === 'created');
  const collected = playlists.filter((playlist) => playlist.kind === 'collected');
  return (
    <div className="space-y-8">
      {created.length > 0 && (
        <PlaylistGroup title="我创建的" playlists={created} onOpen={onOpen} />
      )}
      {collected.length > 0 && (
        <PlaylistGroup title="我收藏的" playlists={collected} onOpen={onOpen} />
      )}
    </div>
  );
}

function PlaylistGroup({
  title,
  playlists,
  onOpen,
}: {
  title: string;
  playlists: OfficialPlaylistDto[];
  onOpen: (playlist: OfficialPlaylistDto) => void;
}) {
  return (
    <section>
      <h3 className="mb-3 text-sm font-medium text-text-secondary">{title}</h3>
      <div className="space-y-1">
        {playlists.map((playlist) => (
          <button
            key={playlist.id}
            type="button"
            onClick={() => onOpen(playlist)}
            className="group flex w-full items-center gap-3 rounded-lg p-3 text-left transition-colors hover:bg-bg-hover"
          >
            <Cover src={playlist.coverUrl} alt={playlist.name} size="md" title={playlist.name} />
            <div className="min-w-0">
              <div className="truncate font-medium text-text-primary">{playlist.name}</div>
              <div className="truncate text-sm text-text-secondary">
                {playlist.trackCount != null ? `${playlist.trackCount} 首` : '查看曲目'}
                {playlist.creator ? ` · ${playlist.creator}` : ''}
              </div>
            </div>
          </button>
        ))}
      </div>
    </section>
  );
}

function TrackList({
  title,
  tracks,
  loading,
  empty,
  onBack,
  onPlay,
  onEnqueue,
  onTeach,
  onLoadToDeck,
}: {
  title: string;
  tracks: Track[] | null;
  loading: boolean;
  empty: string;
  onBack?: () => void;
  onPlay: (track: Track) => void;
  onEnqueue: (track: Track) => void;
  onTeach: (track: Track) => void;
  onLoadToDeck: (track: Track) => void;
}) {
  return (
    <div>
      <div className="mb-3 flex items-center gap-3">
        {onBack && (
          <button
            type="button"
            onClick={onBack}
            className="text-sm text-text-secondary hover:text-text-primary"
          >
            返回
          </button>
        )}
        <h3 className="text-sm font-medium text-text-secondary">{title}</h3>
      </div>
      {loading && !tracks ? (
        <ListSpinner />
      ) : !tracks || tracks.length === 0 ? (
        <p className="py-4 text-sm text-text-secondary">{empty}</p>
      ) : (
        <div className="space-y-1">
          {tracks.map((track) => (
            <OfficialTrackRow
              key={track.id}
              track={track}
              onPlay={onPlay}
              onEnqueue={onEnqueue}
              onTeach={onTeach}
              onLoadToDeck={onLoadToDeck}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function OfficialTrackRow({
  track,
  onPlay,
  onEnqueue,
  onTeach,
  onLoadToDeck,
}: {
  track: Track;
  onPlay: (track: Track) => void;
  onEnqueue: (track: Track) => void;
  onTeach: (track: Track) => void;
  onLoadToDeck: (track: Track) => void;
}) {
  // Advisory list signal only — still offer play/queue so official play can be attempted.
  const listLooksPlayable = isOfficialTrackPlayable(track);
  return (
    <div
      className={clsx(
        'group flex items-center gap-3 rounded-lg p-3 transition-colors hover:bg-bg-hover',
        !listLooksPlayable && 'opacity-70'
      )}
    >
      <Cover src={track.coverUrl} alt={track.title} size="md" title={track.title} />
      <div className="min-w-0 flex-1">
        <div className="truncate font-medium text-text-primary">{track.title}</div>
        <div className="truncate text-sm text-text-secondary">{track.artist}</div>
        {!listLooksPlayable ? (
          <p className="mt-0.5 text-xs text-text-tertiary">{OFFICIAL_TRACK_UNPLAYABLE_NOTICE}</p>
        ) : null}
      </div>
      {listLooksPlayable ? (
        <SourceBadge source={track.source} hasFile={track.fileConfirmed} />
      ) : null}
      <div className="flex items-center gap-1 opacity-0 transition-opacity group-hover:opacity-100">
        <Button type="button" variant="ghost" size="sm" onClick={() => onPlay(track)}>
          播放
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={() => onEnqueue(track)}>
          添加
        </Button>
        {!track.fileConfirmed && (
          <Button type="button" variant="ghost" size="sm" onClick={() => onTeach(track)}>
            听结构
          </Button>
        )}
        {track.fileConfirmed && (
          <Button type="button" variant="ghost" size="sm" onClick={() => onLoadToDeck(track)}>
            放到 A 盘练
          </Button>
        )}
      </div>
    </div>
  );
}

function ListSpinner() {
  return (
    <div className="py-8">
      <div className="h-6 w-6 animate-spin rounded-full border-2 border-accent border-t-transparent" />
    </div>
  );
}
