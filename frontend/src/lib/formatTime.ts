/**
 * Format a duration for the global playback bar.
 * Always returns valid mm:ss (or h:mm:ss), with seconds in 0–59.
 * Never emits values like "4:83".
 */
export function formatPlaybackTime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) {
    return '0:00';
  }

  // Integer total seconds only — avoid fractional remainder tricks
  // (e.g. decimal-minutes * 100) that can produce seconds ≥ 60.
  const total = Math.floor(seconds + Number.EPSILON);
  const hours = Math.floor(total / 3600);
  const mins = Math.floor((total % 3600) / 60);
  const secs = total % 60;

  const ss = secs.toString().padStart(2, '0');
  if (hours > 0) {
    return `${hours}:${mins.toString().padStart(2, '0')}:${ss}`;
  }
  return `${mins}:${ss}`;
}
