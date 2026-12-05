'use client';

import { useEffect, useCallback, useRef, useState } from 'react';
import {
  getApiClient,
  ApiRequestError,
  PRACTICE_DESK_NOT_READY_NEXT_STEP,
  PRACTICE_DESK_RETRY_LABEL,
  STREAM_REJECTED_NEXT_STEP,
} from '@/api';
import { useDecksStore } from '@/store/decks';
import { useAppStore } from '@/store/app';
import type { DeckState, Track } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { Badge } from '@/components/ui/Badge';
import { Button } from '@/components/ui/Button';
import { JogWheel } from './components/JogWheel';
import { DeckWaveform } from './components/DeckWaveform';
import { HotCuePads, TransportButtons } from './components/HotCuePads';
import { MixerPanel } from './components/MixerPanel';
import { Fader } from './components/Fader';

type ViewState = 'empty' | 'one' | 'both';

export function AfterHoursView() {
  const deckA = useDecksStore((s) => s.deckA);
  const deckB = useDecksStore((s) => s.deckB);
  const mixer = useDecksStore((s) => s.mixer);
  const syncEnabled = useDecksStore((s) => s.syncEnabled);
  const updateDeck = useDecksStore((s) => s.updateDeck);
  const updateMixer = useDecksStore((s) => s.updateMixer);
  const setSync = useDecksStore((s) => s.setSync);
  const triggerCue = useDecksStore((s) => s.triggerCue);
  const setCuePoint = useDecksStore((s) => s.setCuePoint);

  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const openTeachStructure = useAppStore((s) => s.openTeachStructure);
  const setEngineSwitching = useAppStore((s) => s.setEngineSwitching);

  const [libraryTracks, setLibraryTracks] = useState<Track[]>([]);
  const [moduleHint, setModuleHint] = useState<string | null>(null);
  const pickingRef = useRef(false);
  const [picking, setPicking] = useState(false);
  /** null = still checking readiness on entry */
  const [deskReady, setDeskReady] = useState<boolean | null>(null);
  const [retryingDesk, setRetryingDesk] = useState(false);

  const checkPracticeDeskReady = useCallback(async () => {
    const api = getApiClient();
    try {
      return await api.readiness.fileEngineReachable();
    } catch {
      return false;
    }
  }, []);

  const retryPracticeDesk = useCallback(async () => {
    setRetryingDesk(true);
    try {
      const reachable = await checkPracticeDeskReady();
      setDeskReady(reachable);
      if (reachable) {
        setModuleHint(null);
        try {
          const assets = await getApiClient().library.listAssets();
          setLibraryTracks(assets.filter((t) => t.fileConfirmed));
        } catch {
          setLibraryTracks([]);
        }
      }
    } finally {
      setRetryingDesk(false);
    }
  }, [checkPracticeDeskReady]);

  useEffect(() => {
    setActiveEngine('file');

    const api = getApiClient();
    const unsubA = api.fileEngine.subscribeDeckState('A', (state) => {
      useDecksStore.setState({ deckA: state });
    });
    const unsubB = api.fileEngine.subscribeDeckState('B', (state) => {
      useDecksStore.setState({ deckB: state });
    });
    const unsubMixer = api.fileEngine.subscribeMixerState((state) => {
      useDecksStore.setState({ mixer: state });
    });

    (async () => {
      const reachable = await checkPracticeDeskReady();
      setDeskReady(reachable);
      if (!reachable) return;
      try {
        const assets = await api.library.listAssets();
        setLibraryTracks(assets.filter((t) => t.fileConfirmed));
      } catch {
        setLibraryTracks([]);
      }
    })();

    return () => {
      unsubA();
      unsubB();
      unsubMixer();
    };
  }, [setActiveEngine, checkPracticeDeskReady]);

  const viewState: ViewState = !deckA.track && !deckB.track
    ? 'empty'
    : deckA.track && deckB.track
    ? 'both'
    : 'one';

  const loadOwnedFile = async (deck: 'A' | 'B', track: Track) => {
    if (
      !track.fileConfirmed ||
      (track.source === 'netease' && !track.filePath)
    ) {
      setModuleHint(STREAM_REJECTED_NEXT_STEP);
      return;
    }
    const fileId = track.filePath || track.id;
    const api = getApiClient();
    setEngineSwitching(true, '正在加载文件到盘…');
    try {
      // Exact Wesley paths: hand-off/to-file → engine/decks/:deck/load
      await api.playback.handoffToFile(fileId);
      await api.fileEngine.loadToDeck(deck, fileId, false);
      setActiveEngine('file');
      setModuleHint(null);
    } catch (error) {
      if (error instanceof ApiRequestError && error.isStreamRejected()) {
        setModuleHint(STREAM_REJECTED_NEXT_STEP);
      } else if (error instanceof ApiRequestError && error.code === 'UNREACHABLE') {
        setDeskReady(false);
        setModuleHint(null);
      } else {
        setModuleHint('上盘失败。确认文件仍在本机可读，请再试一次。');
      }
    } finally {
      setEngineSwitching(false, null);
    }
  };

  const handleImportFiles = async (deck: 'A' | 'B' = 'A') => {
    if (pickingRef.current) return;
    pickingRef.current = true;
    setPicking(true);
    const api = getApiClient();
    let tokens: string[] = [];
    try {
      tokens = await api.library.pickAndImportFiles();
    } catch {
      setModuleHint('文件选择没有打开。再点一次「文件」。');
      pickingRef.current = false;
      setPicking(false);
      return;
    }
    try {
      if (tokens.length === 0) {
        // Cancelled, or this page is not inside the desktop shell.
        const assets = await api.library.listAssets();
        setLibraryTracks(assets.filter((t) => t.fileConfirmed));
        if (assets.length === 0) {
          setModuleHint(
            '添加文件需要桌面壳的文件选择器，或先由 aloud-core 导入本机 / 已挂载目录。'
          );
        }
        return;
      }
      const assets = await api.library.listAssets();
      setLibraryTracks(assets.filter((t) => t.fileConfirmed));
      const pickedName = fileNameFromToken(tokens[0]);
      const chosen =
        assets.find((track) => track.filename && track.filename === pickedName) ??
        assets[0];
      if (chosen) await loadOwnedFile(deck, chosen);
    } catch {
      setModuleHint('导入失败。确认 aloud-core 文件库可用。');
    } finally {
      pickingRef.current = false;
      setPicking(false);
    }
  };

  const handlePlayPause = async (deck: 'A' | 'B') => {
    const api = getApiClient();
    const deckState = deck === 'A' ? deckA : deckB;
    if (deckState.isPlaying) {
      await api.fileEngine.pauseDeck(deck);
    } else {
      await api.fileEngine.playDeck(deck);
    }
  };

  const handleSeek = async (deck: 'A' | 'B', position: number) => {
    const api = getApiClient();
    await api.fileEngine.seekDeck(deck, position);
  };

  const handleScratch = useCallback((deck: 'A' | 'B', delta: number) => {
    const deckState = deck === 'A' ? deckA : deckB;
    if (!deckState.track) return;
    const displacementMs = delta * deckState.track.duration * 100;
    void getApiClient().fileEngine.jog(deck, displacementMs, true);
    const newPosition = Math.max(0, Math.min(
      deckState.track.duration,
      deckState.position + delta * deckState.track.duration * 0.1
    ));
    updateDeck(deck, { position: newPosition });
  }, [deckA, deckB, updateDeck]);

  const handleNudge = async (deck: 'A' | 'B', direction: 'forward' | 'backward') => {
    const api = getApiClient();
    await api.fileEngine.nudge(deck, direction);
  };

  const handleTriggerCue = async (deck: 'A' | 'B', cueId: number) => {
    triggerCue(deck, cueId);
    await getApiClient().fileEngine.triggerCue(deck, cueId);
  };

  const handleSetCue = async (deck: 'A' | 'B', cueId: number) => {
    const deckState = deck === 'A' ? deckA : deckB;
    setCuePoint(deck, {
      id: cueId,
      position: deckState.position,
      color: ['#ef4444', '#f97316', '#eab308', '#22c55e', '#3b82f6', '#8b5cf6', '#ec4899', '#14b8a6'][cueId - 1],
    });
    await getApiClient().fileEngine.setCue(deck, cueId, deckState.position);
  };

  const handleMixerChange = async (
    deck: 'A' | 'B',
    key: string,
    value: number | boolean
  ) => {
    const channelKey = deck === 'A' ? 'deckA' : 'deckB';
    updateMixer({
      [channelKey]: { ...mixer[channelKey], [key]: value },
    });
    const api = getApiClient();
    if (key === 'volume' && typeof value === 'number') {
      await api.fileEngine.setDeckVolume(deck, value);
    } else if (key === 'eqHigh' && typeof value === 'number') {
      await api.fileEngine.setEq(deck, 'high', value);
    } else if (key === 'eqMid' && typeof value === 'number') {
      await api.fileEngine.setEq(deck, 'mid', value);
    } else if (key === 'eqLow' && typeof value === 'number') {
      await api.fileEngine.setEq(deck, 'low', value);
    } else if (key === 'filter' && typeof value === 'number') {
      await api.fileEngine.setFilter(deck, value);
    }
  };

  if (deskReady === null) {
    return (
      <div className="flex-1 flex flex-col h-full overflow-hidden">
        <header className="flex-shrink-0 p-6">
          <h1 className="text-2xl font-semibold text-text-primary mb-1">After Hours</h1>
        </header>
      </div>
    );
  }

  if (!deskReady) {
    return (
      <PracticeDeskNotReady
        retrying={retryingDesk}
        onRetry={() => void retryPracticeDesk()}
      />
    );
  }

  if (viewState === 'empty') {
    return (
      <EmptyState
        libraryTracks={libraryTracks}
        moduleHint={moduleHint}
        onImport={() => handleImportFiles('A')}
        picking={picking}
        onLoadTrack={(track) => loadOwnedFile('A', track)}
        openTeachStructure={openTeachStructure}
      />
    );
  }

  if (viewState === 'one') {
    const activeDeck = deckA.track ? 'A' : 'B';
    const activeTrack = deckA.track || deckB.track;
    const otherDeck = activeDeck === 'A' ? 'B' : 'A';

    return (
      <OneFileState
        deck={activeDeck}
        track={activeTrack!}
        libraryTracks={libraryTracks}
        moduleHint={moduleHint}
        onLoadOther={(track) => loadOwnedFile(otherDeck, track)}
        onImport={() => handleImportFiles(otherDeck)}
        picking={picking}
        openTeachStructure={openTeachStructure}
      />
    );
  }

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden bg-workbench">
      <TopBar currentStep={1} />
      {moduleHint && (
        <p className="flex-shrink-0 px-4 py-2 text-sm text-text-muted">{moduleHint}</p>
      )}

      <div className="flex-shrink-0 flex h-16 border-b border-border-subtle">
        <DeckWaveform
          deck="A"
          waveform={deckA.waveformData}
          beatGrid={deckA.gridData}
          cuePoints={deckA.cuePoints}
          position={deckA.position}
          duration={deckA.track?.duration || 0}
          bpm={deckA.bpm}
          musicalKey={deckA.track?.key || ''}
          onClick={(pos) => handleSeek('A', pos)}
          className="flex-1 bg-deck-a/10"
        />
        <DeckWaveform
          deck="B"
          waveform={deckB.waveformData}
          beatGrid={deckB.gridData}
          cuePoints={deckB.cuePoints}
          position={deckB.position}
          duration={deckB.track?.duration || 0}
          bpm={deckB.bpm}
          musicalKey={deckB.track?.key || ''}
          onClick={(pos) => handleSeek('B', pos)}
          className="flex-1 bg-deck-b/10"
        />
      </div>

      <div className="flex-1 flex overflow-hidden">
        <DeckColumn
          deck="A"
          deckState={deckA}
          syncEnabled={syncEnabled.A}
          picking={picking}
          onPickFile={() => void handleImportFiles('A')}
          onPlayPause={() => handlePlayPause('A')}
          onScratch={(delta) => handleScratch('A', delta)}
          onNudge={(dir) => handleNudge('A', dir)}
          onTriggerCue={(id) => handleTriggerCue('A', id)}
          onSetCue={(id) => handleSetCue('A', id)}
          onPitch={(pitch) => {
            updateDeck('A', { pitch });
            void getApiClient().fileEngine.setPitch('A', pitch);
          }}
          onSync={() => {
            const next = !syncEnabled.A;
            setSync('A', next);
            void getApiClient().fileEngine.setSync('A', next);
          }}
        />

        <MixerPanel
          deckA={mixer.deckA}
          deckB={mixer.deckB}
          crossfader={mixer.crossfader}
          cueMix={mixer.cueMix}
          onDeckAChange={(k, v) => handleMixerChange('A', k, v)}
          onDeckBChange={(k, v) => handleMixerChange('B', k, v)}
          onCrossfaderChange={(v) => {
            updateMixer({ crossfader: v });
            void getApiClient().fileEngine.setCrossfader(v);
          }}
          onCueMixChange={(v) => {
            updateMixer({ cueMix: v });
            void getApiClient().fileEngine.setCueMix(v);
          }}
          className="w-48 border-x border-border-subtle"
        />

        <DeckColumn
          deck="B"
          deckState={deckB}
          syncEnabled={syncEnabled.B}
          picking={picking}
          onPickFile={() => void handleImportFiles('B')}
          onPlayPause={() => handlePlayPause('B')}
          onScratch={(delta) => handleScratch('B', delta)}
          onNudge={(dir) => handleNudge('B', dir)}
          onTriggerCue={(id) => handleTriggerCue('B', id)}
          onSetCue={(id) => handleSetCue('B', id)}
          onPitch={(pitch) => {
            updateDeck('B', { pitch });
            void getApiClient().fileEngine.setPitch('B', pitch);
          }}
          onSync={() => {
            const next = !syncEnabled.B;
            setSync('B', next);
            void getApiClient().fileEngine.setSync('B', next);
          }}
        />
      </div>
    </div>
  );
}

function fileNameFromToken(token: string): string {
  const trimmed = token.trim().replace(/[/\\]+$/, '');
  const cut = Math.max(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\'));
  const name = cut >= 0 ? trimmed.slice(cut + 1) : trimmed;
  try {
    return decodeURIComponent(name);
  } catch {
    return name;
  }
}

const TOP_BAR_STEPS = ['听结构', '对拍起歌', '按乐句切换', '用 EQ 切低音让路'] as const;

function TopBar({ currentStep = 1 }: { currentStep?: number }) {
  return (
    <header className="flex-shrink-0 p-4 border-b border-border-subtle flex items-center gap-4">
      <div className="flex items-center gap-2 text-sm">
        {TOP_BAR_STEPS.map((step, index) => (
          <span key={step} className="flex items-center gap-2">
            {index > 0 && <span className="text-text-secondary">→</span>}
            <span
              className={
                index === currentStep
                  ? 'px-2 py-0.5 rounded border border-border-default text-text-primary font-medium'
                  : 'text-text-secondary'
              }
            >
              {step}
            </span>
          </span>
        ))}
      </div>
    </header>
  );
}

function DeckColumn({
  deck,
  deckState,
  syncEnabled,
  picking,
  onPickFile,
  onPlayPause,
  onScratch,
  onNudge,
  onTriggerCue,
  onSetCue,
  onPitch,
  onSync,
}: {
  deck: 'A' | 'B';
  deckState: DeckState;
  syncEnabled: boolean;
  picking: boolean;
  onPickFile: () => void;
  onPlayPause: () => void;
  onScratch: (delta: number) => void;
  onNudge: (direction: 'forward' | 'backward') => void;
  onTriggerCue: (cueId: number) => void;
  onSetCue: (cueId: number) => void;
  onPitch: (pitch: number) => void;
  onSync: () => void;
}) {
  const color = deck === 'A' ? 'var(--deck-a)' : 'var(--deck-b)';
  const tempoFader = (
    <Fader
      value={deckState.pitch}
      min={-8}
      max={8}
      onChange={onPitch}
      orientation="vertical"
      label="速度"
      height={160}
      width={22}
    />
  );

  return (
    <div className="flex-1 flex flex-col p-4 gap-4 min-w-0">
      <div className="flex items-start gap-4">
        <div
          className="text-sm font-medium px-2 py-1 rounded"
          style={{ backgroundColor: `${color}20`, color }}
        >
          {deck} 盘
        </div>
        {deckState.track && (
          <>
            <div className="flex-1 min-w-0">
              <div className="font-medium text-text-primary truncate">
                {deckState.track.title}
              </div>
              <div className="text-sm text-text-secondary">
                {deckState.track.artist}
              </div>
            </div>
            <button
              type="button"
              data-deck-file={deck}
              onClick={onPickFile}
              disabled={picking}
              aria-label={`${deck} 盘 文件`}
              className="shrink-0 rounded px-1 py-0.5 hover:bg-white/[0.06] disabled:opacity-50"
            >
              <Badge variant="file">文件</Badge>
            </button>
          </>
        )}
      </div>

      <div className="flex-1 flex items-center justify-center gap-4">
        {deck === 'B' && tempoFader}
        <JogWheel
          deck={deck}
          position={deckState.position}
          duration={deckState.track?.duration || 0}
          isPlaying={deckState.isPlaying}
          coverUrl={deckState.track?.coverUrl}
          coverTitle={deckState.track?.title}
          onScratch={onScratch}
          onNudge={onNudge}
          className="w-48 h-48"
        />
        {deck === 'A' && tempoFader}
      </div>

      <div className="relative w-48 mx-auto">
        <HotCuePads
          cuePoints={deckState.cuePoints}
          activeCues={deckState.activeCues}
          onTrigger={onTriggerCue}
          onSet={onSetCue}
        />
        {deck === 'B' && deckState.track && (
          <div className="absolute -top-8 right-0 px-2 py-1 rounded bg-bg-elevated border border-border-subtle text-[11px] text-text-primary shadow-lg whitespace-nowrap">
            对上拍后再起 B 盘
          </div>
        )}
      </div>

      <TransportButtons
        isPlaying={deckState.isPlaying}
        onPlay={onPlayPause}
        onCue={() => onTriggerCue(1)}
        onSync={onSync}
        syncEnabled={syncEnabled}
        className="justify-center"
      />
    </div>
  );
}

/** Iris: one line + next step beside the After Hours entry — no modal, no jargon. */
function PracticeDeskNotReady({
  retrying,
  onRetry,
}: {
  retrying: boolean;
  onRetry: () => void;
}) {
  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden">
      <header className="flex-shrink-0 p-6">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <h1 className="text-2xl font-semibold text-text-primary">After Hours</h1>
          <p className="text-sm text-text-secondary">
            {PRACTICE_DESK_NOT_READY_NEXT_STEP}
          </p>
          <Button
            variant="secondary"
            size="sm"
            onClick={onRetry}
            disabled={retrying}
          >
            {PRACTICE_DESK_RETRY_LABEL}
          </Button>
        </div>
      </header>
    </div>
  );
}

function EmptyState({
  libraryTracks,
  moduleHint,
  onImport,
  onLoadTrack,
  openTeachStructure,
  picking,
}: {
  libraryTracks: Track[];
  moduleHint: string | null;
  onImport: () => void;
  onLoadTrack: (track: Track) => void;
  openTeachStructure: (track: Track) => void;
  picking: boolean;
}) {
  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden">
      <header className="flex-shrink-0 p-6">
        <h1 className="text-2xl font-semibold text-text-primary mb-1">After Hours</h1>
        <p className="text-sm text-text-secondary">
          添加文件到 A 盘，开始练习。双盘对拍需要你拥有的文件，流媒体不能上盘。
        </p>
      </header>

      <div className="flex-1 flex items-center justify-center px-6">
        <div className="w-full max-w-lg space-y-4">
          {moduleHint && (
            <p className="text-sm text-text-muted">{moduleHint}</p>
          )}

          <div className="flex items-center justify-between gap-4 py-4 border-b border-border-subtle">
            <div>
              <div className="font-medium text-text-primary mb-1">添加文件</div>
              <p className="text-sm text-text-secondary">
                从 Quiet Room 找一首有文件的歌，或添加本地 / 云盘文件到 A 盘。
              </p>
            </div>
            <Button variant="file" onClick={onImport} disabled={picking}>
              添加文件
            </Button>
          </div>

          {libraryTracks.length > 0 && (
            <div className="space-y-2 py-2">
              <div className="text-sm font-medium text-text-secondary">文件库</div>
              {libraryTracks.slice(0, 6).map((track) => (
                <button
                  key={track.id}
                  type="button"
                  onClick={() => onLoadTrack(track)}
                  className="w-full flex items-center gap-3 p-2 rounded-lg hover:bg-bg-hover text-left"
                >
                  <div className="flex-1 min-w-0">
                    <div className="text-sm text-text-primary truncate">{track.title}</div>
                    <div className="text-xs text-text-secondary truncate">{track.artist}</div>
                  </div>
                  <Badge variant="file">放到 A 盘</Badge>
                </button>
              ))}
            </div>
          )}

          <div className="flex items-center justify-between gap-4 py-4 border-b border-border-subtle">
            <div>
              <div className="font-medium text-text-primary mb-1">听结构</div>
              <p className="text-sm text-text-secondary">
                先按讲解听段落。双盘仍锁定，等你有文件再展开。
              </p>
            </div>
            <Button
              variant="secondary"
              onClick={() =>
                openTeachStructure({
                  id: '',
                  title: '当前曲',
                  artist: '',
                  duration: 0,
                  source: 'netease',
                  hasFile: false,
                  fileConfirmed: false,
                })
              }
            >
              听结构
            </Button>
          </div>

          <p className="text-xs text-text-muted pt-2">
            双盘需要你拥有的文件。未上文件前不展开 jog / 混音台。
          </p>
        </div>
      </div>
    </div>
  );
}

function OneFileState({
  deck,
  track,
  libraryTracks,
  moduleHint,
  onLoadOther,
  onImport,
  openTeachStructure,
  picking,
}: {
  deck: 'A' | 'B';
  track: Track;
  libraryTracks: Track[];
  moduleHint: string | null;
  onLoadOther: (track: Track) => void;
  onImport: () => void;
  openTeachStructure: (track: Track) => void;
  picking: boolean;
}) {
  const otherDeck = deck === 'A' ? 'B' : 'A';
  const deckColor = deck === 'A' ? 'var(--deck-a)' : 'var(--deck-b)';
  const candidates = libraryTracks.filter((t) => t.id !== track.id);

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden">
      <header className="flex-shrink-0 p-6">
        <h1 className="text-2xl font-semibold text-text-primary mb-1">After Hours</h1>
        <p className="text-sm text-text-secondary">
          已放到 {deck} 盘。两路都有文件后，再展开可对拍的双盘。
        </p>
      </header>

      <div className="flex-1 flex gap-8 p-6">
        <div className="w-80 flex-shrink-0">
          <div className="relative aspect-square rounded-lg overflow-hidden mb-4">
            <Cover
              src={track.coverUrl}
              alt={track.title}
              size="xl"
              className="w-full h-full"
            />
            <div className="absolute bottom-2 left-2">
              <div className="text-xs text-white bg-black/60 px-2 py-1 rounded">
                {track.title}
              </div>
            </div>
          </div>

          <div
            className="text-sm font-medium px-2 py-1 rounded inline-block mb-2"
            style={{
              backgroundColor: `color-mix(in srgb, ${deckColor} 20%, transparent)`,
              color: deckColor,
            }}
          >
            {deck} 盘
          </div>

          <h2 className="text-2xl font-semibold text-text-primary">{track.title}</h2>
          <p className="text-text-secondary mb-2">{track.artist} · 文件</p>
        </div>

        <div className="flex-1">
          <p className="text-text-secondary mb-4">
            只有一路有文件时，先补上另一路，不开始残缺的对拍。
          </p>

          {moduleHint && (
            <p className="text-sm text-text-muted mb-4">{moduleHint}</p>
          )}

          <div className="flex items-center gap-2 mb-6">
            <button
              type="button"
              data-deck-file={otherDeck}
              onClick={onImport}
              disabled={picking}
              aria-label={`${otherDeck} 盘 文件`}
              className="shrink-0 rounded px-1 py-0.5 hover:bg-white/[0.06] disabled:opacity-50"
            >
              <Badge variant="file">文件</Badge>
            </button>
            <Button variant="file" onClick={onImport} disabled={picking}>
              添加文件后才能放到 {otherDeck} 盘
            </Button>
          </div>

          {candidates.length > 0 && (
            <div className="space-y-2 mb-6">
              {candidates.slice(0, 4).map((item) => (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => onLoadOther(item)}
                  className="w-full flex items-center justify-between gap-3 p-2 rounded-lg hover:bg-bg-hover text-left"
                >
                  <span className="text-sm text-text-primary truncate">
                    {item.title} · {item.artist}
                  </span>
                  <span className="text-xs text-text-muted">放到 {otherDeck} 盘</span>
                </button>
              ))}
            </div>
          )}

          <Button variant="secondary" onClick={() => openTeachStructure(track)}>
            听结构
          </Button>
        </div>
      </div>
    </div>
  );
}
