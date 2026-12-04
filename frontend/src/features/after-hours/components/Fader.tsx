'use client';

import { useRef, useCallback, useState, useEffect } from 'react';
import { clsx } from 'clsx';

interface FaderProps {
  value: number;
  min?: number;
  max?: number;
  onChange: (value: number) => void;
  orientation?: 'vertical' | 'horizontal';
  label?: string;
  showValue?: boolean;
  height?: number;
  width?: number;
  className?: string;
}

export function Fader({
  value,
  min = 0,
  max = 1,
  onChange,
  orientation = 'vertical',
  label,
  showValue,
  height = 120,
  width = 32,
  className,
}: FaderProps) {
  const trackRef = useRef<HTMLDivElement>(null);
  const [isDragging, setIsDragging] = useState(false);

  const getValueFromPosition = useCallback((clientX: number, clientY: number) => {
    const track = trackRef.current;
    if (!track) return value;

    const rect = track.getBoundingClientRect();
    let ratio: number;

    if (orientation === 'vertical') {
      ratio = 1 - (clientY - rect.top) / rect.height;
    } else {
      ratio = (clientX - rect.left) / rect.width;
    }

    ratio = Math.max(0, Math.min(1, ratio));
    return min + ratio * (max - min);
  }, [min, max, orientation, value]);

  const handleStart = useCallback((clientX: number, clientY: number) => {
    setIsDragging(true);
    onChange(getValueFromPosition(clientX, clientY));
  }, [getValueFromPosition, onChange]);

  const handleMove = useCallback((clientX: number, clientY: number) => {
    if (!isDragging) return;
    onChange(getValueFromPosition(clientX, clientY));
  }, [isDragging, getValueFromPosition, onChange]);

  const handleEnd = useCallback(() => {
    setIsDragging(false);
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

  const normalizedValue = (value - min) / (max - min);
  const isVertical = orientation === 'vertical';

  return (
    <div className={clsx('flex flex-col items-center gap-1', className)}>
      {label && (
        <span className="text-xs text-text-secondary">{label}</span>
      )}
      <div
        ref={trackRef}
        className={clsx(
          'fader-track relative bg-bg-base rounded cursor-pointer',
          isVertical ? 'flex-col' : 'flex-row'
        )}
        style={{
          width: isVertical ? width : height,
          height: isVertical ? height : width,
        }}
        onMouseDown={handleMouseDown}
        onTouchStart={handleTouchStart}
      >
        <div
          className="absolute bg-accent/20 rounded"
          style={isVertical ? {
            bottom: 0,
            left: 0,
            right: 0,
            height: `${normalizedValue * 100}%`,
          } : {
            top: 0,
            bottom: 0,
            left: 0,
            width: `${normalizedValue * 100}%`,
          }}
        />

        <div
          className="absolute bg-text-primary rounded shadow-lg"
          style={isVertical ? {
            left: 2,
            right: 2,
            height: 20,
            bottom: `calc(${normalizedValue * 100}% - 10px)`,
          } : {
            top: 2,
            bottom: 2,
            width: 20,
            left: `calc(${normalizedValue * 100}% - 10px)`,
          }}
        >
          <div className="absolute inset-0 flex items-center justify-center">
            <div className={clsx(
              'bg-text-tertiary rounded-full',
              isVertical ? 'w-3 h-0.5' : 'w-0.5 h-3'
            )} />
          </div>
        </div>
      </div>
      {showValue && (
        <span className="tabular-nums text-xs text-text-muted">
          {Math.round(value * 100)}
        </span>
      )}
    </div>
  );
}

interface KnobProps {
  value: number;
  min?: number;
  max?: number;
  onChange: (value: number) => void;
  label?: string;
  size?: number;
  className?: string;
}

export function Knob({
  value,
  min = -1,
  max = 1,
  onChange,
  label,
  size = 40,
  className,
}: KnobProps) {
  const knobRef = useRef<HTMLDivElement>(null);
  const [isDragging, setIsDragging] = useState(false);
  const startYRef = useRef(0);
  const startValueRef = useRef(0);

  const handleStart = useCallback((clientY: number) => {
    setIsDragging(true);
    startYRef.current = clientY;
    startValueRef.current = value;
  }, [value]);

  const handleMove = useCallback((clientY: number) => {
    if (!isDragging) return;

    const delta = (startYRef.current - clientY) / 100;
    const range = max - min;
    const newValue = Math.max(min, Math.min(max, startValueRef.current + delta * range));
    onChange(newValue);
  }, [isDragging, min, max, onChange]);

  const handleEnd = useCallback(() => {
    setIsDragging(false);
  }, []);

  useEffect(() => {
    if (!isDragging) return;

    const handleMouseMove = (e: MouseEvent) => handleMove(e.clientY);
    const handleMouseUp = () => handleEnd();
    const handleTouchMove = (e: TouchEvent) => {
      if (e.touches[0]) handleMove(e.touches[0].clientY);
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
    handleStart(e.clientY);
  };

  const handleTouchStart = (e: React.TouchEvent) => {
    if (e.touches[0]) {
      handleStart(e.touches[0].clientY);
    }
  };

  const handleDoubleClick = () => {
    const center = (min + max) / 2;
    onChange(center);
  };

  const normalizedValue = (value - min) / (max - min);
  const angle = -135 + normalizedValue * 270;

  return (
    <div className={clsx('flex flex-col items-center gap-1', className)}>
      {label && (
        <span className="text-xs text-text-secondary">{label}</span>
      )}
      <div
        ref={knobRef}
        className="relative rounded-full cursor-pointer select-none"
        style={{
          width: size,
          height: size,
          background: 'linear-gradient(145deg, #1a1a1a 0%, #2a2a2a 100%)',
          boxShadow: 'inset 0 1px 2px rgba(0,0,0,0.5), 0 2px 4px rgba(0,0,0,0.3)',
        }}
        onMouseDown={handleMouseDown}
        onTouchStart={handleTouchStart}
        onDoubleClick={handleDoubleClick}
      >
        <div
          className="absolute w-1 h-3 bg-accent rounded-full"
          style={{
            top: 4,
            left: '50%',
            transformOrigin: `50% ${size / 2 - 4}px`,
            transform: `translateX(-50%) rotate(${angle}deg)`,
          }}
        />
      </div>
    </div>
  );
}
