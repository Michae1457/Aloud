'use client';

import { clsx } from 'clsx';
import { Fader, Knob } from './Fader';
import { Button } from '@/components/ui/Button';

interface MixerPanelProps {
  deckA: {
    volume: number;
    eqHigh: number;
    eqMid: number;
    eqLow: number;
    filter: number;
    cue: boolean;
  };
  deckB: {
    volume: number;
    eqHigh: number;
    eqMid: number;
    eqLow: number;
    filter: number;
    cue: boolean;
  };
  crossfader: number;
  cueMix: number;
  onDeckAChange: (key: string, value: number | boolean) => void;
  onDeckBChange: (key: string, value: number | boolean) => void;
  onCrossfaderChange: (value: number) => void;
  onCueMixChange: (value: number) => void;
  className?: string;
}

export function MixerPanel({
  deckA,
  deckB,
  crossfader,
  cueMix,
  onDeckAChange,
  onDeckBChange,
  onCrossfaderChange,
  onCueMixChange,
  className,
}: MixerPanelProps) {
  return (
    <div className={clsx('flex flex-col items-center gap-4 py-4', className)}>
      <div className="text-xs text-text-secondary">混音台</div>

      <div className="flex gap-8">
        <ChannelStrip
          label="A"
          deck={deckA}
          onChange={onDeckAChange}
          color="var(--deck-a)"
        />

        <ChannelStrip
          label="B"
          deck={deckB}
          onChange={onDeckBChange}
          color="var(--deck-b)"
        />
      </div>

      <div className="flex flex-col items-center gap-2 mt-2 w-full px-2">
        <div className="flex gap-2">
          <Button variant="ghost" size="sm" className="text-xs text-text-secondary">
            Sync
          </Button>
          <Button variant="ghost" size="sm" className="text-xs text-text-secondary">
            Sync 关
          </Button>
        </div>

        <div className="w-full mt-2">
          <div className="flex items-center justify-between gap-2 mb-1">
            <span className="text-xs text-text-secondary">Cue Mix</span>
            <span className="text-xs text-text-secondary">左主输出 · 右预听</span>
          </div>
          <Fader
            value={cueMix}
            min={0}
            max={1}
            onChange={onCueMixChange}
            orientation="horizontal"
            height={80}
            width={24}
          />
        </div>

        <div className="w-full mt-3">
          <div className="text-xs text-text-secondary mb-1">交叉推子</div>
          <Fader
            value={crossfader}
            min={0}
            max={1}
            onChange={onCrossfaderChange}
            orientation="horizontal"
            height={120}
            width={24}
          />
        </div>
      </div>
    </div>
  );
}

interface ChannelStripProps {
  label: string;
  deck: {
    volume: number;
    eqHigh: number;
    eqMid: number;
    eqLow: number;
    filter: number;
    cue: boolean;
  };
  onChange: (key: string, value: number | boolean) => void;
  color: string;
}

function ChannelStrip({ label, deck, onChange, color }: ChannelStripProps) {
  return (
    <div className="flex flex-col items-center gap-3">
      <div className="text-sm font-medium" style={{ color }}>
        {label}
      </div>

      <Knob
        value={deck.eqHigh}
        min={-1}
        max={1}
        onChange={(v) => onChange('eqHigh', v)}
        label="增益"
        size={32}
      />

      <Knob
        value={deck.eqHigh}
        min={-1}
        max={1}
        onChange={(v) => onChange('eqHigh', v)}
        label="Hi"
        size={32}
      />

      <Knob
        value={deck.eqMid}
        min={-1}
        max={1}
        onChange={(v) => onChange('eqMid', v)}
        label="Mid"
        size={32}
      />

      <Knob
        value={deck.eqLow}
        min={-1}
        max={1}
        onChange={(v) => onChange('eqLow', v)}
        label="Low"
        size={32}
      />

      <Knob
        value={deck.filter}
        min={-1}
        max={1}
        onChange={(v) => onChange('filter', v)}
        label="滤波"
        size={32}
      />

      <button
        type="button"
        onClick={() => onChange('cue', !deck.cue)}
        className={clsx(
          'px-2 py-1 rounded text-xs transition-colors',
          deck.cue
            ? 'bg-accent text-accent-fg'
            : 'bg-bg-surface text-text-secondary hover:bg-bg-hover'
        )}
      >
        Cue
      </button>

      <Fader
        value={deck.volume}
        min={0}
        max={1}
        onChange={(v) => onChange('volume', v)}
        orientation="vertical"
        height={100}
        width={24}
      />
    </div>
  );
}
