'use client';

import { useDecksStore } from '@/store/decks';
import { useAppStore } from '@/store/app';
import { Cover } from '@/components/ui/Cover';
import { Badge } from '@/components/ui/Badge';
import { Button } from '@/components/ui/Button';
import { PlayerBarNotice } from './PlayerBarNotice';

export function FileEngineBar() {
  const deckA = useDecksStore((s) => s.deckA);
  const deckB = useDecksStore((s) => s.deckB);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const closeParallelLives = useAppStore((s) => s.closeParallelLives);
  const openParallelLives = useAppStore((s) => s.openParallelLives);
  const overlayView = useAppStore((s) => s.overlayView);

  const activeDeck = deckA.isPlaying ? 'A' : deckB.isPlaying ? 'B' : deckA.track ? 'A' : 'B';
  const activeTrack = activeDeck === 'A' ? deckA.track : deckB.track;
  const hasTransition = deckA.track && deckB.track;
  const parallelOpen = overlayView === 'parallel-lives';

  const handleSaveAfterHours = () => {
    setCurrentView('after-hours');
    closeParallelLives();
  };

  return (
    <div
      className="bg-bg-elevated border-t border-border-subtle"
      data-player-bar="after-hours"
    >
      <PlayerBarNotice />
      <div className="h-20 flex items-center px-4 gap-4">
      <div className="flex items-center gap-3 flex-1 min-w-0">
        {activeTrack ? (
          <>
            <Cover
              src={activeTrack.coverUrl}
              alt={activeTrack.title}
              size="lg"
              title={activeTrack.title}
            />
            <div className="min-w-0">
              <div className="text-xs text-text-secondary mb-0.5">
                已放到 {activeDeck} 盘
              </div>
              <div className="font-medium text-text-primary truncate">
                {hasTransition ? (
                  <>
                    {deckA.track?.title}
                    <span className="text-text-tertiary mx-2">→</span>
                    {deckB.track?.title}
                  </>
                ) : (
                  activeTrack.title
                )}
              </div>
              <div className="text-sm text-text-secondary truncate flex items-center gap-2">
                <span>主输出仍走 {activeDeck} 盘</span>
                <Badge variant="file">文件</Badge>
              </div>
            </div>
          </>
        ) : (
          <div className="text-text-secondary text-sm">
            在 After Hours 里加载文件到双盘
          </div>
        )}
      </div>

      <div className="flex items-center gap-2 flex-shrink-0">
        <Button
          variant={parallelOpen ? 'primary' : 'ghost'}
          size="sm"
          onClick={() => {
            if (parallelOpen) {
              closeParallelLives();
              return;
            }
            if (activeTrack) openParallelLives(activeTrack.id);
          }}
          disabled={!activeTrack}
        >
          Parallel Lives
        </Button>
        <Button
          variant="primary"
          size="sm"
          onClick={handleSaveAfterHours}
        >
          保存这次练习
        </Button>
      </div>
      </div>
    </div>
  );
}
