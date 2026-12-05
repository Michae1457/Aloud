'use client';

import { useAppStore } from '@/store/app';
import { useDecksStore } from '@/store/decks';
import { OfficialPlayerBar } from './OfficialPlayerBar';
import { FileEngineBar } from './FileEngineBar';

/** Official and file bars never mount together — one playback layer only. */
export function PlaybackRouter() {
  const activeEngine = useAppStore((s) => s.activeEngine);
  const officialLoggedIn = useAppStore((s) => s.officialLoggedIn);
  const shellPhase = useAppStore((s) => s.shellPhase);
  const currentView = useAppStore((s) => s.currentView);
  const deckA = useDecksStore((s) => s.deckA.track);
  const deckB = useDecksStore((s) => s.deckB.track);
  const fileSession = Boolean(deckA || deckB);

  // Unlogged listening surfaces show the idle official shell unless a file
  // session is already on a deck. After Hours keeps the file bar. No hand-off.
  if (shellPhase === 'main' && !officialLoggedIn) {
    if (currentView === 'after-hours' || fileSession) return <FileEngineBar />;
    return <OfficialPlayerBar />;
  }

  return activeEngine === 'official' ? <OfficialPlayerBar /> : <FileEngineBar />;
}
