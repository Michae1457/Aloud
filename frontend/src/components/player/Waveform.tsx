'use client';

import { useRef, useEffect, useCallback } from 'react';
import type { WaveformData } from '@/types';

interface WaveformProps {
  data?: WaveformData;
  position: number;
  duration: number;
  color?: string;
  progressColor?: string;
  height?: number;
  onClick?: (position: number) => void;
  className?: string;
}

export function Waveform({
  data,
  position,
  duration,
  color = '#404040',
  progressColor = 'var(--accent-primary)',
  height = 40,
  onClick,
  className = '',
}: WaveformProps) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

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
    const h = rect.height;
    const centerY = h / 2;
    const progress = duration > 0 ? position / duration : 0;
    const progressX = progress * width;

    ctx.clearRect(0, 0, width, h);

    if (!data || data.peaks.length === 0) {
      ctx.fillStyle = color;
      for (let x = 0; x < width; x += 3) {
        const barHeight = 2 + Math.random() * 4;
        ctx.fillRect(x, centerY - barHeight / 2, 2, barHeight);
      }
      return;
    }

    const barWidth = 2;
    const gap = 1;
    const numBars = Math.floor(width / (barWidth + gap));
    const samplesPerBar = Math.floor(data.peaks.length / numBars);

    for (let i = 0; i < numBars; i++) {
      const startSample = i * samplesPerBar;
      const endSample = Math.min(startSample + samplesPerBar, data.peaks.length);
      
      let maxPeak = 0;
      for (let j = startSample; j < endSample; j++) {
        maxPeak = Math.max(maxPeak, data.peaks[j]);
      }

      const x = i * (barWidth + gap);
      const barHeight = Math.max(2, maxPeak * (h * 0.8));
      
      ctx.fillStyle = x < progressX ? progressColor : color;
      ctx.fillRect(x, centerY - barHeight / 2, barWidth, barHeight);
    }
  }, [data, position, duration, color, progressColor]);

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
    <canvas
      ref={canvasRef}
      className={`w-full cursor-pointer ${className}`}
      style={{ height }}
      onClick={handleClick}
    />
  );
}
