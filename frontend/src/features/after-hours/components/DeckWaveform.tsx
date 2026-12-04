'use client';

import { useRef, useEffect, useCallback } from 'react';
import { clsx } from 'clsx';
import type { WaveformData, BeatGridData, CuePoint } from '@/types';

interface DeckWaveformProps {
  deck: 'A' | 'B';
  waveform?: WaveformData;
  beatGrid?: BeatGridData;
  cuePoints: CuePoint[];
  position: number;
  duration: number;
  bpm: number;
  musicalKey: string;
  onClick?: (position: number) => void;
  className?: string;
}

export function DeckWaveform({
  deck,
  waveform,
  beatGrid,
  cuePoints,
  position,
  duration,
  bpm,
  musicalKey,
  onClick,
  className,
}: DeckWaveformProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const deckColor = deck === 'A' ? '#3b82f6' : '#f97316';

  const draw = useCallback(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;

    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();

    canvas.width = rect.width * dpr;
    canvas.height = rect.height * dpr;
    ctx.scale(dpr, dpr);

    const width = rect.width;
    const height = rect.height;
    const centerY = height / 2;
    const progress = duration > 0 ? position / duration : 0;

    ctx.clearRect(0, 0, width, height);

    if (beatGrid && beatGrid.beats.length > 0) {
      ctx.strokeStyle = 'rgba(255,255,255,0.1)';
      ctx.lineWidth = 1;
      beatGrid.beats.forEach((beat, i) => {
        const x = (beat / duration) * width;
        ctx.beginPath();
        ctx.moveTo(x, 0);
        ctx.lineTo(x, height);
        ctx.stroke();
      });
    }

    if (waveform && waveform.peaks.length > 0) {
      const barWidth = 2;
      const gap = 1;
      const numBars = Math.floor(width / (barWidth + gap));
      const samplesPerBar = Math.floor(waveform.peaks.length / numBars);

      for (let i = 0; i < numBars; i++) {
        const startSample = i * samplesPerBar;
        const endSample = Math.min(startSample + samplesPerBar, waveform.peaks.length);

        let maxPeak = 0;
        for (let j = startSample; j < endSample; j++) {
          maxPeak = Math.max(maxPeak, waveform.peaks[j]);
        }

        const x = i * (barWidth + gap);
        const barHeight = Math.max(2, maxPeak * (height * 0.7));
        const barProgress = x / width;

        if (barProgress < progress) {
          ctx.fillStyle = deckColor;
        } else {
          ctx.fillStyle = 'rgba(255,255,255,0.3)';
        }

        ctx.fillRect(x, centerY - barHeight / 2, barWidth, barHeight);
      }
    } else {
      ctx.fillStyle = 'rgba(255,255,255,0.2)';
      for (let x = 0; x < width; x += 3) {
        const h = 4 + Math.random() * 20;
        ctx.fillRect(x, centerY - h / 2, 2, h);
      }
    }

    cuePoints.forEach((cue) => {
      if (cue.position > 0) {
        const x = (cue.position / duration) * width;
        ctx.fillStyle = cue.color;
        ctx.beginPath();
        ctx.moveTo(x, 0);
        ctx.lineTo(x + 6, 0);
        ctx.lineTo(x, 10);
        ctx.closePath();
        ctx.fill();
      }
    });

    const playheadX = progress * width;
    ctx.strokeStyle = '#ffffff';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(playheadX, 0);
    ctx.lineTo(playheadX, height);
    ctx.stroke();
  }, [waveform, beatGrid, cuePoints, position, duration, deckColor]);

  useEffect(() => {
    draw();
  }, [draw]);

  useEffect(() => {
    const handleResize = () => draw();
    window.addEventListener('resize', handleResize);
    return () => window.removeEventListener('resize', handleResize);
  }, [draw]);

  const handleClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (!onClick || duration === 0) return;
    const rect = canvasRef.current?.getBoundingClientRect();
    if (!rect) return;
    const x = e.clientX - rect.left;
    const newPosition = (x / rect.width) * duration;
    onClick(newPosition);
  };

  return (
    <div className={clsx('relative', className)}>
      <div className="absolute top-2 left-2 flex items-center gap-2 z-10">
        <span
          className="tabular-nums text-sm font-medium px-2 py-0.5 rounded"
          style={{ backgroundColor: `${deckColor}40`, color: deckColor }}
        >
          BPM {bpm.toFixed(1)}
        </span>
        <span className="text-sm text-text-secondary">
          调性 {musicalKey}
        </span>
      </div>

      <div className="absolute top-2 right-2 flex gap-1 z-10">
        {cuePoints.slice(0, 8).map((cue, i) => (
          <div
            key={cue.id}
            className="w-6 h-5 rounded text-xs flex items-center justify-center font-medium"
            style={{
              backgroundColor: cue.position > 0 ? cue.color : 'transparent',
              border: cue.position > 0 ? 'none' : '1px solid rgba(255,255,255,0.2)',
              color: cue.position > 0 ? 'white' : 'rgba(255,255,255,0.3)',
            }}
          >
            {i + 1}
          </div>
        ))}
      </div>

      <canvas
        ref={canvasRef}
        className="w-full h-full cursor-pointer"
        onClick={handleClick}
      />
    </div>
  );
}
