'use client';

import { useRef, useCallback, useState, useEffect } from 'react';
import { clsx } from 'clsx';

interface JogWheelProps {
  deck: 'A' | 'B';
  position: number;
  duration: number;
  isPlaying: boolean;
  coverUrl?: string;
  coverTitle?: string;
  onScratch: (delta: number) => void;
  onNudge: (direction: 'forward' | 'backward') => void;
  className?: string;
}

export function JogWheel({
  deck,
  position,
  duration,
  isPlaying,
  coverUrl,
  coverTitle,
  onScratch,
  className,
}: JogWheelProps) {
  const wheelRef = useRef<HTMLDivElement>(null);
  const platterRef = useRef<HTMLDivElement>(null);
  const needleRef = useRef<HTMLDivElement>(null);
  const [isDragging, setIsDragging] = useState(false);
  const lastAngleRef = useRef<number | null>(null);
  const rotationRef = useRef(0);

  const applyRotation = useCallback((degrees: number) => {
    rotationRef.current = degrees;
    const platter = platterRef.current;
    const needle = needleRef.current;
    const deckColor = deck === 'A' ? 'var(--deck-a)' : 'var(--deck-b)';
    if (platter) {
      platter.style.background = `conic-gradient(from ${degrees}deg, ${deckColor}20 0deg, transparent 90deg, ${deckColor}20 180deg, transparent 270deg)`;
      platter.style.transform = `rotate(${degrees}deg)`;
    }
    if (needle) {
      needle.style.transform = `translate(-50%, -50%) rotate(${degrees}deg) translateY(calc(-50% + 10px))`;
    }
  }, [deck]);

  useEffect(() => {
    if (!isDragging && isPlaying && duration > 0) {
      const rpm = 33.33;
      applyRotation((position / duration) * 360 * (duration / (60 / rpm)));
    }
  }, [position, duration, isPlaying, isDragging, applyRotation]);

  const getAngle = useCallback((clientX: number, clientY: number) => {
    const wheel = wheelRef.current;
    if (!wheel) return 0;

    const rect = wheel.getBoundingClientRect();
    const centerX = rect.left + rect.width / 2;
    const centerY = rect.top + rect.height / 2;
    return Math.atan2(clientY - centerY, clientX - centerX) * (180 / Math.PI);
  }, []);

  const handleStart = useCallback((clientX: number, clientY: number) => {
    setIsDragging(true);
    lastAngleRef.current = getAngle(clientX, clientY);
  }, [getAngle]);

  const handleMove = useCallback((clientX: number, clientY: number) => {
    if (!isDragging || lastAngleRef.current === null) return;

    const currentAngle = getAngle(clientX, clientY);
    let delta = currentAngle - lastAngleRef.current;

    if (delta > 180) delta -= 360;
    if (delta < -180) delta += 360;

    applyRotation(rotationRef.current + delta);
    onScratch(delta / 360);
    lastAngleRef.current = currentAngle;
  }, [isDragging, getAngle, onScratch, applyRotation]);

  const handleEnd = useCallback(() => {
    setIsDragging(false);
    lastAngleRef.current = null;
  }, []);

  useEffect(() => {
    if (!isDragging) return;

    const handleMouseMove = (e: MouseEvent) => handleMove(e.clientX, e.clientY);
    const handleMouseUp = () => handleEnd();
    const handleTouchMove = (e: TouchEvent) => {
      if (e.touches[0]) handleMove(e.touches[0].clientX, e.touches[0].clientY);
    };
    const handleTouchEnd = () => handleEnd();

    document.addEventListener('mousemove', handleMouseMove);
    document.addEventListener('mouseup', handleMouseUp);
    document.addEventListener('touchmove', handleTouchMove);
    document.addEventListener('touchend', handleTouchEnd);

    return () => {
      document.removeEventListener('mousemove', handleMouseMove);
      document.removeEventListener('mouseup', handleMouseUp);
      document.removeEventListener('touchmove', handleTouchMove);
      document.removeEventListener('touchend', handleTouchEnd);
    };
  }, [isDragging, handleMove, handleEnd]);

  const handleMouseDown = (e: React.MouseEvent) => {
    e.preventDefault();
    handleStart(e.clientX, e.clientY);
  };

  const handleTouchStart = (e: React.TouchEvent) => {
    if (e.touches[0]) {
      handleStart(e.touches[0].clientX, e.touches[0].clientY);
    }
  };

  const deckColor = deck === 'A' ? 'var(--deck-a)' : 'var(--deck-b)';

  return (
    <div
      ref={wheelRef}
      className={clsx(
        'jog-wheel relative aspect-square rounded-full cursor-grab select-none',
        isDragging && 'cursor-grabbing',
        className
      )}
      onMouseDown={handleMouseDown}
      onTouchStart={handleTouchStart}
      style={{
        background: `radial-gradient(circle at 30% 30%, #2a2a2a 0%, #1a1a1a 50%, #0a0a0a 100%)`,
        boxShadow: `inset 0 2px 4px rgba(255,255,255,0.05), 0 4px 12px rgba(0,0,0,0.5)`,
      }}
    >
      <div
        ref={platterRef}
        className="absolute inset-4 rounded-full"
        style={{
          transition: isDragging ? 'none' : 'transform 0.1s linear',
        }}
      />

      <div className="absolute inset-[22%] rounded-md overflow-hidden bg-bg-surface border border-white/5">
        {coverUrl ? (
          // Local/blob covers in the desktop shell.
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={coverUrl}
            alt={coverTitle || ''}
            className="w-full h-full object-cover"
            draggable={false}
          />
        ) : (
          <div className="w-full h-full grid grid-cols-2 gap-px opacity-40 p-1">
            {[0, 1, 2, 3].map((i) => (
              <div key={i} className="rounded-sm bg-bg-hover" />
            ))}
          </div>
        )}
      </div>

      <div className="absolute inset-0 flex items-center justify-center pointer-events-none">
        <div
          className="w-2.5 h-2.5 rounded-full"
          style={{
            backgroundColor: deckColor,
            boxShadow: `0 0 8px ${deckColor}`,
          }}
        />
      </div>

      <div
        ref={needleRef}
        className="absolute top-1/2 left-1/2 w-1.5 h-1.5 rounded-full pointer-events-none"
        style={{
          backgroundColor: 'var(--accent-primary)',
          boxShadow: '0 0 4px rgba(230,217,196,0.5)',
          transition: isDragging ? 'none' : 'transform 0.1s linear',
          transform: 'translate(-50%, -50%) translateY(calc(-50% + 10px))',
        }}
      />
    </div>
  );
}
