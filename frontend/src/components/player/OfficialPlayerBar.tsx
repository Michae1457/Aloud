'use client';

import { useEffect, useRef, useState } from 'react';
import { usePlaybackStore } from '@/store/playback';
import { useAppStore } from '@/store/app';
import { useDecksStore } from '@/store/decks';
import { ApiRequestError, getApiClient, officialShellNotice } from '@/api';
import type { Track } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { Button } from '@/components/ui/Button';
import { Badge } from '@/components/ui/Badge';
import { formatPlaybackTime } from '@/lib/formatTime';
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
  const engineSwitchHint = useAppStore((s) => s.engineSwitchHint);
  const deckA = useDecksStore((s) => s.deckA);
  const deckB = useDecksStore((s) => s.deckB);
  const scrobbleRef = useRef<ScrobbleSession | null>(null);
  const [playbackNotice, setPlaybackNotice] = useState<string | null>(null);

  const hasAfterHoursSession = Boolean(deckA.track || deckB.track);

  const runOfficial = async (action: () => Promise<void>) => {
    setPlaybackNotice(null);
    try {
      await action();
    } catch (error) {
      setPlaybackNotice(commandNotice(error));
    }
  };

  useEffect(() => {
    const api = getApiClient();
    const unsubscribe = api.player.subscribeState(setState);
    return unsubscribe;
  }, [setState]);

  // Nolan: POST /v1/listen/events/scrobble from official shell; failure must not interrupt.
  useEffect(() => {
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
  }, [state.isPlaying, state.currentTrack]);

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

  const handleSeek = async (_position: number) => {
    // Hayden: do not call /v1/official-player/seek (console check pending).
    void _position;
    const { setEngineSwitching } = useAppStore.getState();
    setEngineSwitching(
      false,
      '干净壳精确跳转仍待官方控制台核对。先按讲解听，不调用 seek。'
    );
    setTimeout(() => setEngineSwitching(false, null), 2400);
  };

  const handlePrev = () => {
    // No previous-track API. Restart uses play when this track is already loaded.
    const track = state.currentTrack;
    if (!track) return;
    return runOfficial(() =>
      getApiClient().player.playTrack(track.id, track.sourceId)
    );
  };

  const handleNext = () =>
    runOfficial(async () => {
      // No next-track API in this set. If a queue item is already loaded, play it.
      const api = getApiClient();
      const queue = await api.queue.getQueue();
      const next = queue[0]?.track;
      if (!next) return;
      await api.player.playTrack(next.id, next.sourceId);
    });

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
      setActiveEngine('file');
      setCurrentView('after-hours');
    } catch (error) {
      const notice = officialShellNotice(error);
      if (notice) {
        setPlaybackNotice(notice);
        return;
      }
      openTeachStructure(state.currentTrack);
    }
  };

  const handleReturnToAfterHours = async () => {
    const api = getApiClient();
    try {
      await api.player.stop();
      await api.fileEngine.resumeSession();
    } catch {
      // navigate anyway
    }
    setActiveEngine('file');
    setCurrentView('after-hours');
  };

  if (!state.currentTrack) {
    return (
      <div className="bg-bg-elevated border-t border-border-subtle">
        {(playbackNotice || engineSwitchHint) && (
          <div className="px-4 py-1.5 text-center text-xs text-text-secondary border-b border-border-subtle">
            {playbackNotice || engineSwitchHint}
          </div>
        )}
        <div className="h-20 flex items-center justify-center">
          <span className="text-text-muted text-sm">选择一首歌开始播放</span>
        </div>
      </div>
    );
  }

  const { currentTrack, isPlaying, position, duration } = state;

  return (
    <div className="bg-bg-elevated border-t border-border-subtle">
      {(playbackNotice || engineSwitchHint) && (
        <div className="px-4 py-1.5 text-center text-xs text-text-secondary border-b border-border-subtle">
          {playbackNotice || engineSwitchHint}
        </div>
      )}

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

function commandNotice(error: unknown): string {
  return (
    officialShellNotice(error) ??
    (error instanceof ApiRequestError && error.code === 'UNREACHABLE'
      ? '连不上本机播放服务。确认应用已启动后再试一次。'
      : '播放没有开始。再试一次。')
  );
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
  const shown = draft ?? Math.round(Math.min(1, Math.max(0, volume || 0)) * 100);

  return (
    <label className="flex items-center gap-1.5 text-text-secondary">
      <span className="text-xs">音量</span>
      <input
        type="range"
        min={0}
        max={100}
        value={shown}
        aria-label="音量"
        className="w-16"
        onChange={(event) => {
          const next = Number(event.target.value);
          setDraft(next);
          if (timer.current) clearTimeout(timer.current);
          timer.current = setTimeout(() => onVolume(next / 100), 120);
        }}
        onPointerUp={() => setDraft(null)}
        onBlur={() => setDraft(null)}
      />
    </label>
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
