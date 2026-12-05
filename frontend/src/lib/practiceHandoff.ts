import { getApiClient } from '@/api';
import { useAppStore } from '@/store/app';
import { useDecksStore } from '@/store/decks';

/**
 * Inverse of 「回到 After Hours」 (official stop, then resumeSession).
 * Pause deck transport, preserve the practice session — the file engine
 * closes its output and drops the file layer — then stop official playback
 * so the core layer is not left on file. Official controls mount only after
 * this resolves.
 */
export async function quietFileLayerForOfficialBar(): Promise<boolean> {
  const api = getApiClient();
  const { deckA, deckB, updateDeck } = useDecksStore.getState();
  const pause = async (deck: 'A' | 'B', armed: boolean) => {
    if (!armed) return;
    try {
      await api.fileEngine.pauseDeck(deck);
    } catch {
      // No live transport yet. Preserve still closes the output.
    }
  };
  await pause('A', Boolean(deckA.track));
  await pause('B', Boolean(deckB.track));
  if (deckA.isPlaying) updateDeck('A', { isPlaying: false });
  if (deckB.isPlaying) updateDeck('B', { isPlaying: false });
  try {
    await api.fileEngine.preserveSession();
  } catch {
    return false;
  }
  try {
    await api.player.stop();
  } catch {
    // Official output was already idle. The file layer is the one that had to stop.
  }
  return true;
}

/** Snapshot the live practice without leaving After Hours, then reopen the desk. */
export async function savePracticeOnDesk(): Promise<void> {
  const api = getApiClient();
  const { setPlayerNotice } = useAppStore.getState();
  try {
    await api.fileEngine.preserveSession();
    const stillOnDesk =
      useAppStore.getState().currentView === 'after-hours' &&
      !useAppStore.getState().settingsOpen;
    if (stillOnDesk) {
      await api.fileEngine.resumeSession();
    }
    setPlayerNotice('这次练习已保存。', null);
  } catch {
    setPlayerNotice('这次练习没有保存。再试一次。', null);
  }
}

let generation = 0;

/**
 * Keep the file layer and the official bar from overlapping.
 * Call whenever the practice surface (After Hours, settings closed) changes.
 */
export function followPracticeSurface(onDesk: boolean): () => void {
  const gen = ++generation;
  void runSurface(gen, onDesk);
  return () => {
    generation += 1;
  };
}

async function runSurface(gen: number, onDesk: boolean): Promise<void> {
  if (gen !== generation) return;
  if (onDesk) {
    const preserved = useAppStore.getState().practicePreserved;
    useAppStore.setState({ fileLayerQuiet: false, activeEngine: 'file' });
    if (!preserved) return;
    try {
      await getApiClient().player.stop();
      await getApiClient().fileEngine.resumeSession();
    } catch {
      // The desk is visible again; play on a deck retries resume via the return path.
    }
    if (gen !== generation) return;
    useAppStore.setState({
      practicePreserved: false,
      activeEngine: 'file',
      fileLayerQuiet: false,
    });
    return;
  }

  if (useAppStore.getState().fileLayerQuiet) return;

  const quiet = await quietFileLayerForOfficialBar();
  const now = useAppStore.getState();
  const backOnDesk = now.currentView === 'after-hours' && !now.settingsOpen;
  if (backOnDesk) {
    try {
      await getApiClient().fileEngine.resumeSession();
    } catch {
      // Desk is visible; transport can be retried from the decks.
    }
    if (gen !== generation) return;
    useAppStore.setState({
      practicePreserved: false,
      activeEngine: 'file',
      fileLayerQuiet: false,
    });
    return;
  }
  if (gen !== generation) return;
  if (!quiet) {
    now.setPlayerNotice('练习还在响。再离开一次。', null);
    return;
  }
  useAppStore.setState({
    fileLayerQuiet: true,
    practicePreserved: true,
    activeEngine: 'official',
  });
}

/** A fresh file-layer load owns the desk. Do not also resume a preserved session. */
export function markPracticeLive(): void {
  useAppStore.setState({
    practicePreserved: false,
    fileLayerQuiet: false,
    activeEngine: 'file',
  });
}

export async function retryQuietFileLayer(): Promise<void> {
  const quiet = await quietFileLayerForOfficialBar();
  const now = useAppStore.getState();
  const backOnDesk = now.currentView === 'after-hours' && !now.settingsOpen;
  if (backOnDesk || !quiet) {
    if (!quiet) now.setPlayerNotice('练习还在响。再离开一次。', null);
    return;
  }
  useAppStore.setState({
    fileLayerQuiet: true,
    practicePreserved: true,
    activeEngine: 'official',
  });
}
