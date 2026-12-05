'use client';

import { useEffect, useRef, useState } from 'react';
import { usePlaybackStore } from '@/store/playback';
import { useAppStore } from '@/store/app';
import { useDecksStore } from '@/store/decks';
import { ApiRequestError, getApiClient, officialShellFeedback } from '@/api';
import { markPracticeLive } from '@/lib/practiceHandoff';
import { Fader } from '@/features/after-hours/components/Fader';
import type { Track } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { Button } from '@/components/ui/Button';
import { Badge } from '@/components/ui/Badge';
import { formatPlaybackTime } from '@/lib/formatTime';
import { PlayerBarNotice } from './PlayerBarNotice';
import { Waveform } from './Waveform';

type ScrobbleSession = {
  track: Track;
  startedAt: string;
  startedPos: number;
};

export function OfficialPlayerBar() {
  const state = usePlaybackStore((s) => s.state);
  const setState = usePlaybackStore((s) => s.setState);
  const openParallelLives = useAppStore((s) => s.openParallelLives);
  const openTeachStructure = useAppStore((s) => s.openTeachStructure);
  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const setPlayerNotice = useAppStore((s) => s.setPlayerNotice);
  const officialLoggedIn = useAppStore((s) => s.officialLoggedIn);
  const enteredViaBypass = useAppStore((s) => s.enteredViaBypass);
  const deckA = useDecksStore((s) => s.deckA);
  const deckB = useDecksStore((s) => s.deckB);
  const scrobbleRef = useRef<ScrobbleSession | null>(null);

  const hasAfterHoursSession = Boolean(deckA.track || deckB.track);

  const runOfficial = async (action: () => Promise<void>) => {
    setPlayerNotice(null);
    try {
      await action();
    } catch (error) {
      const feedback = officialShellFeedback(error);
      setPlayerNotice(
        feedback?.message ?? commandNotice(error),
        feedback?.action ?? null
      );
    }
  };

  useEffect(() => {
    const api = getApiClient();
    const unsubscribe = api.player.subscribeState(setState);
    return unsubscribe;
  }, [setState]);

  // Space → clear official stop (ncm-cli stop + socket-scoped mpv teardown).
  // Pause stays on the transport button; quiet stop must not leave leftovers.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.code !== 'Space' && event.key !== ' ') return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return;
      }
      const current = usePlaybackStore.getState().state.currentTrack;
      if (!current) return;
      event.preventDefault();
      void runOfficial(async () => {
        await getApiClient().player.stop();
      });
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [setPlayerNotice]);

  // Nolan: POST /v1/listen/events/scrobble from official shell; failure must not interrupt.
  // Unlogged bypass does not write listening history.
  useEffect(() => {
    if (!officialLoggedIn) {
      scrobbleRef.current = null;
      return;
    }
    const position = usePlaybackStore.getState().state.position;
    const flush = (endedPos: number) => {
      const session = scrobbleRef.current;
      if (!session) return;
      scrobbleRef.current = null;
      const heardMs = Math.max(
        0,
        Math.round((endedPos - session.startedPos) * 1000)
      );
      if (heardMs < 1000) return;
      void getApiClient().listen.scrobble({
        title: session.track.title,
        artist: session.track.artist,
        officialId: session.track.sourceId,
        encryptedId: session.track.id,
        startedAt: session.startedAt,
        endedAt: new Date().toISOString(),
        heardMs,
        durationMs: Math.round(session.track.duration * 1000),
        engine: 'official_shell',
      });
    };

    const track = state.currentTrack;
    const prev = scrobbleRef.current;
    if (state.isPlaying && track) {
      if (!prev || prev.track.id !== track.id) {
        if (prev) flush(position);
        scrobbleRef.current = {
          track,
          startedAt: new Date().toISOString(),
          startedPos: position,
        };
      }
    } else if (prev) {
      flush(position);
    }
  }, [officialLoggedIn, state.isPlaying, state.currentTrack]);

  const handlePlayPause = () =>
    runOfficial(async () => {
      const api = getApiClient();
      if (state.isPlaying) {
        await api.player.pause();
      } else {
        await api.player.play();
      }
    });

  const handleVolume = (volume: number) =>
    runOfficial(() => getApiClient().player.setVolume(volume));

  const handleSeek = (position: number) =>
    runOfficial(() => getApiClient().player.seek(position));

  const handlePrev = () =>
    runOfficial(() => getApiClient().player.previous());

  const handleNext = () => runOfficial(() => getApiClient().player.next());

  const handlePutOnDeckA = async () => {
    if (!state.currentTrack) return;
    const api = getApiClient();
    try {
      const resolved = await api.library.resolveSource(state.currentTrack.id);
      const assetId = resolved.localAsset?.id;
      if (!assetId || !resolved.canHandoffToFile) {
        openTeachStructure(state.currentTrack);
        return;
      }
      await api.playback.handoffToFile(assetId);
      await api.fileEngine.loadToDeck('A', assetId, true);
      markPracticeLive();
      setActiveEngine('file');
      setCurrentView('after-hours');
    } catch (error) {
      const feedback = officialShellFeedback(error);
      if (feedback) {
        setPlayerNotice(feedback.message, feedback.action ?? null);
        return;
      }
      openTeachStructure(state.currentTrack);
    }
  };

  const handleReturnToAfterHours = async () => {
    const api = getApiClient();
    try {
      await api.player.stop();
    } catch {
      // Official output may already be idle.
    }
    // The desk effect must not resume a second time; this handler resumes
    // after the official bar has unmounted.
    useAppStore.setState({ practicePreserved: false });
    setActiveEngine('file');
    setCurrentView('after-hours');
    try {
      await api.fileEngine.resumeSession();
    } catch {
      // navigate anyway
    }
  };

  if (!officialLoggedIn && (enteredViaBypass || !state.currentTrack)) {
    return (
      <div data-player-bar="official">
        <PlayerBarNotice />
        <IdleOfficialBar />
      </div>
    );
  }

  if (!state.currentTrack) {
    return (
      <div
        className="bg-bg-elevated border-t border-border-subtle"
        data-player-bar="official"
      >
        <PlayerBarNotice />
        <div className="h-20 flex items-center justify-center">
          <span className="text-text-muted text-sm">选择一首歌开始播放</span>
        </div>
      </div>
    );
  }

  const { currentTrack, isPlaying, position, duration } = state;

  return (
    <div
      className="bg-bg-elevated border-t border-border-subtle"
      data-player-bar="official"
    >
      <PlayerBarNotice />
      <div className="h-20 flex items-center px-4 gap-4">
        <div className="flex items-center gap-3 w-64 flex-shrink-0">
          <Cover
            src={currentTrack.coverUrl}
            alt={currentTrack.title}
            size="lg"
            title={currentTrack.title}
          />
          <div className="min-w-0">
            <div className="text-xs text-text-secondary mb-0.5">正在听</div>
            <div className="font-medium text-text-primary truncate">
              {currentTrack.title}
            </div>
            <div className="text-sm text-text-secondary truncate flex items-center gap-2">
              <span>{currentTrack.artist}</span>
              {currentTrack.fileConfirmed ? (
                <Badge variant="file">文件</Badge>
              ) : (
                <Badge variant="stream">流媒体·仅讲解</Badge>
              )}
            </div>
          </div>
        </div>

        <div className="flex-1 flex flex-col items-center justify-center gap-1.5 min-w-0 px-2">
          <div className="flex items-center gap-3">
            <button
              onClick={handlePrev}
              className="w-8 h-8 flex items-center justify-center text-text-secondary hover:text-text-primary transition-colors"
            >
              <PrevIcon />
            </button>
            <button
              onClick={handlePlayPause}
              className="w-10 h-10 flex items-center justify-center rounded-full bg-accent text-accent-fg hover:bg-accent-hover transition-colors"
            >
              {isPlaying ? <PauseIcon /> : <PlayIcon />}
            </button>
            <button
              onClick={handleNext}
              className="w-8 h-8 flex items-center justify-center text-text-secondary hover:text-text-primary transition-colors"
            >
              <NextIcon />
            </button>
          </div>
          <div className="w-full max-w-xl flex items-center gap-3">
            <span className="tabular-nums text-xs text-text-primary/80 w-10 text-right">
              {formatPlaybackTime(position)}
            </span>
            <div className="flex-1 relative">
              <Waveform
                position={position}
                duration={duration}
                height={28}
                color="#5a5a62"
                progressColor="var(--accent-primary)"
                onClick={handleSeek}
              />
            </div>
            <span className="tabular-nums text-xs text-text-primary/80 w-10">
              {formatPlaybackTime(duration)}
            </span>
          </div>
        </div>

        <div className="flex items-center gap-2 flex-shrink-0">
          <VolumeControl volume={state.volume} onVolume={(v) => void handleVolume(v)} />
          <Button
            variant="ghost"
            size="sm"
            onClick={() => openParallelLives(currentTrack.id)}
          >
            Parallel Lives
          </Button>
          {hasAfterHoursSession && (
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void handleReturnToAfterHours()}
            >
              回到 After Hours
            </Button>
          )}
          {currentTrack.fileConfirmed ? (
            <Button variant="primary" size="sm" onClick={() => void handlePutOnDeckA()}>
              放到 A 盘练
            </Button>
          ) : (
            <Button
              variant="primary"
              size="sm"
              onClick={() => openTeachStructure(currentTrack)}
            >
              听结构
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}

function IdleOfficialBar() {
  return (
    <footer className="idle-bar" aria-label="播放">
      <div className="idle-bar-now">
        <div className="idle-bar-cover" />
      </div>
      <div className="idle-bar-transport">
        <div className="idle-bar-row">
          <button type="button" className="idle-bar-btn" aria-label="上一首" tabIndex={-1}>
            <PrevIcon />
          </button>
          <button type="button" className="idle-bar-btn idle-bar-play" aria-label="播放" tabIndex={-1}>
            <PlayIcon />
          </button>
          <button type="button" className="idle-bar-btn" aria-label="下一首" tabIndex={-1}>
            <NextIcon />
          </button>
        </div>
        <div className="idle-bar-wave-row">
          <span className="idle-bar-time">0:00</span>
          <div className="idle-bar-wave" />
          <span className="idle-bar-time is-end">0:00</span>
        </div>
      </div>
      <div />
    </footer>
  );
}

function commandNotice(error: unknown): string {
  if (error instanceof ApiRequestError && error.code === 'UNREACHABLE') {
    return '连不上本机播放服务。确认应用已启动后再试一次。';
  }
  return '播放没有开始。再试一次。';
}

function VolumeControl({
  volume,
  onVolume,
}: {
  volume: number;
  onVolume: (volume: number) => void;
}) {
  const [draft, setDraft] = useState<number | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const shown = draft ?? Math.min(1, Math.max(0, volume || 0));

  return (
    <div className="flex items-center gap-1.5 text-text-secondary" role="group" aria-label="音量">
      <span className="text-xs">音量</span>
      <Fader
        orientation="horizontal"
        value={shown}
        min={0}
        max={1}
        width={16}
        height={84}
        onChange={(next) => {
          setDraft(next);
          if (timer.current) clearTimeout(timer.current);
          timer.current = setTimeout(() => onVolume(next), 120);
        }}
      />
    </div>
  );
}

function PlayIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
      <path d="M4 2.5v11l9-5.5-9-5.5z" />
    </svg>
  );
}

function PauseIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
      <path d="M4 2h3v12H4V2zm5 0h3v12H9V2z" />
    </svg>
  );
}

function PrevIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
      <path d="M3 2h2v12H3V2zm3 6l8-6v12l-8-6z" />
    </svg>
  );
}

function NextIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
      <path d="M11 2h2v12h-2V2zM2 2l8 6-8 6V2z" />
    </svg>
  );
}
