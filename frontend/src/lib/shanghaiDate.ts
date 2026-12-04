/** Calendar helpers in Asia/Shanghai — Time Machine day boundaries follow listen. */

export type ShanghaiDateParts = {
  year: number;
  month: number;
  day: number;
  /** JS weekday: 0 = Sunday … 6 = Saturday */
  dayOfWeek: number;
  date: string;
};

export function getShanghaiDateParts(instant: Date = new Date()): ShanghaiDateParts {
  const parts = new Intl.DateTimeFormat('en-CA', {
    timeZone: 'Asia/Shanghai',
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
  }).formatToParts(instant);

  const year = Number(parts.find((p) => p.type === 'year')?.value);
  const month = Number(parts.find((p) => p.type === 'month')?.value);
  const day = Number(parts.find((p) => p.type === 'day')?.value);
  // Noon UTC avoids DST edge cases; Shanghai has no DST.
  const dayOfWeek = new Date(Date.UTC(year, month - 1, day, 4, 0, 0)).getUTCDay();

  return {
    year,
    month,
    day,
    dayOfWeek,
    date: `${year}-${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')}`,
  };
}

export function daysInMonth(year: number, month: number): number {
  return new Date(Date.UTC(year, month, 0)).getUTCDate();
}

export function shanghaiDayOfWeek(year: number, month: number, day: number): number {
  return new Date(Date.UTC(year, month - 1, day, 4, 0, 0)).getUTCDay();
}

export function previousMonth(year: number, month: number): { year: number; month: number } {
  if (month === 1) return { year: year - 1, month: 12 };
  return { year, month: month - 1 };
}

/** True if (y,m,d) is after Shanghai today. */
export function isAfterShanghaiToday(
  year: number,
  month: number,
  day: number,
  today: ShanghaiDateParts = getShanghaiDateParts()
): boolean {
  if (year !== today.year) return year > today.year;
  if (month !== today.month) return month > today.month;
  return day > today.day;
}
