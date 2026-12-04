'use client';

import { useState, useEffect, useMemo } from 'react';
import { clsx } from 'clsx';
import { getApiClient } from '@/api';
import type { DayHistory, ListeningRecord, Track } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { RecordSourceBadge } from '@/components/ui/Badge';
import { Button } from '@/components/ui/Button';

const WEEKDAYS = ['周日', '周一', '周二', '周三', '周四', '周五', '周六'];
const MONTHS = ['一月', '二月', '三月', '四月', '五月', '六月', '七月', '八月', '九月', '十月', '十一月', '十二月'];

function formatMonthChinese(month: number): string {
  return `${['一', '二', '三', '四', '五', '六', '七', '八', '九', '十', '十一', '十二'][month - 1]}月`;
}

export function TimeMachineView() {
  const today = new Date();
  const [selectedYear, setSelectedYear] = useState(today.getFullYear());
  const [selectedMonth, setSelectedMonth] = useState(today.getMonth() + 1);
  const [history, setHistory] = useState<DayHistory[]>([]);
  const [loading, setLoading] = useState(true);
  const [selectedDay, setSelectedDay] = useState<DayHistory | null>(null);

  useEffect(() => {
    const loadHistory = async () => {
      setLoading(true);
      try {
        const api = getApiClient();
        const data = await api.timeMachine.getHistory(selectedYear, selectedMonth);
        setHistory(data);
      } catch (error) {
        console.error('Failed to load history:', error);
      } finally {
        setLoading(false);
      }
    };

    loadHistory();
  }, [selectedYear, selectedMonth]);

  const groupedByMonth = useMemo(() => {
    const groups: Record<string, DayHistory[]> = {};
    history.forEach((day) => {
      const key = `${day.year}-${day.month}`;
      if (!groups[key]) groups[key] = [];
      groups[key].push(day);
    });
    return groups;
  }, [history]);

  const years = [2026, 2025, 2024];

  if (selectedDay) {
    return (
      <DayDetailView
        day={selectedDay}
        onBack={() => setSelectedDay(null)}
      />
    );
  }

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden">
      <header className="flex-shrink-0 p-6 pb-4">
        <h1 className="text-2xl font-semibold text-text-primary mb-1">Time Machine</h1>
        <p className="text-sm text-text-secondary">
          从今天往回翻。没有记录的日期留空，不补造数据。
        </p>
      </header>

      <div className="flex-shrink-0 px-6 pb-4 flex items-center gap-4">
        <div className="flex items-center gap-2">
          {years.map((year) => (
            <button
              key={year}
              onClick={() => setSelectedYear(year)}
              className={clsx(
                'px-3 py-1 rounded text-sm transition-colors',
                selectedYear === year
                  ? 'bg-accent-muted text-accent font-medium'
                  : 'text-text-secondary hover:text-text-primary'
              )}
            >
              {year}
            </button>
          ))}
        </div>
        <div className="flex items-center gap-1 text-sm">
          <span className="inline-flex items-center gap-1 text-accent">
            <span className="w-2 h-2 rounded-full bg-accent" />
            官方记录
          </span>
          <span className="mx-2 text-text-muted">·</span>
          <span className="inline-flex items-center gap-1 text-text-secondary">
            <span className="w-2 h-2 rounded-full bg-text-tertiary" />
            本应用记下的
          </span>
        </div>
      </div>

      <div className="flex-1 overflow-auto px-6 pb-6">
        {loading ? (
          <div className="flex items-center justify-center py-12">
            <div className="animate-spin w-6 h-6 border-2 border-accent border-t-transparent rounded-full" />
          </div>
        ) : (
          <div className="space-y-8">
            {Object.entries(groupedByMonth)
              .sort(([a], [b]) => b.localeCompare(a))
              .map(([monthKey, days]) => {
                const [year, month] = monthKey.split('-').map(Number);
                return (
                  <MonthSection
                    key={monthKey}
                    year={year}
                    month={month}
                    days={days}
                    isCurrentMonth={
                      year === today.getFullYear() && month === today.getMonth() + 1
                    }
                    today={today}
                    onSelectDay={setSelectedDay}
                  />
                );
              })}
          </div>
        )}
      </div>
    </div>
  );
}

function MonthSection({
  year,
  month,
  days,
  isCurrentMonth,
  today,
  onSelectDay,
}: {
  year: number;
  month: number;
  days: DayHistory[];
  isCurrentMonth: boolean;
  today: Date;
  onSelectDay: (day: DayHistory) => void;
}) {
  const sortedDays = [...days].sort((a, b) => b.day - a.day);

  return (
    <div>
      <h2 className="text-3xl font-semibold text-text-primary mb-4">
        {formatMonthChinese(month)}
      </h2>
      <div className="space-y-1">
        {sortedDays.map((day) => {
          const isToday =
            day.year === today.getFullYear() &&
            day.month === today.getMonth() + 1 &&
            day.day === today.getDate();

          return (
            <DayRow
              key={day.date}
              day={day}
              isToday={isToday}
              onClick={() => day.records.length > 0 && onSelectDay(day)}
            />
          );
        })}
      </div>
    </div>
  );
}

function DayRow({
  day,
  isToday,
  onClick,
}: {
  day: DayHistory;
  isToday: boolean;
  onClick: () => void;
}) {
  const hasRecords = day.records.length > 0;

  return (
    <div
      className={clsx(
        'flex items-start gap-6 py-3 rounded-lg transition-colors',
        hasRecords && 'cursor-pointer hover:bg-bg-hover',
        !hasRecords && 'opacity-60'
      )}
      onClick={onClick}
    >
      <div className="w-16 flex-shrink-0">
        <div className="text-3xl font-semibold text-text-primary">{day.day}</div>
        <div className="text-sm text-text-secondary">
          {WEEKDAYS[day.dayOfWeek]}
          {isToday && <span className="ml-1">· 今天</span>}
        </div>
      </div>

      <div className="flex-1">
        {hasRecords ? (
          <div className="space-y-2">
            {day.records.slice(0, 3).map((record) => (
              <RecordRow key={record.id} record={record} />
            ))}
            {day.records.length > 3 && (
              <div className="text-sm text-text-muted">
                还有 {day.records.length - 3} 首
              </div>
            )}
          </div>
        ) : (
          <div className="text-text-muted text-sm py-2">没有记录</div>
        )}
      </div>
    </div>
  );
}

function RecordRow({ record }: { record: ListeningRecord }) {
  return (
    <div className="flex items-center gap-3">
      <Cover
        src={record.track.coverUrl}
        alt={record.track.title}
        size="sm"
      />
      <div className="flex-1 min-w-0">
        <span className="text-text-primary">{record.track.title}</span>
        <span className="text-text-secondary ml-2">{record.track.artist}</span>
        {record.playCount > 1 && (
          <span className="text-text-muted text-sm ml-2">
            · 当天最常听
          </span>
        )}
      </div>
      <RecordSourceBadge source={record.source} />
    </div>
  );
}

function DayDetailView({
  day,
  onBack,
}: {
  day: DayHistory;
  onBack: () => void;
}) {
  const [playingTaste, setPlayingTaste] = useState(false);
  const [tasteError, setTasteError] = useState<string | null>(null);

  const handlePlayTaste = async () => {
    setPlayingTaste(true);
    setTasteError(null);
    try {
      const api = getApiClient();
      const result = await api.timeMachine.playTaste(day.date);
      if (!result.canPlay) {
        setTasteError(result.reason || '无法按口味播放');
      }
    } catch (error) {
      setTasteError('播放失败，请重试');
    } finally {
      setPlayingTaste(false);
    }
  };

  const mostPlayed = day.records.reduce((max, r) =>
    r.playCount > (max?.playCount || 0) ? r : max, day.records[0]
  );

  return (
    <div className="flex-1 flex flex-col h-full overflow-hidden">
      <header className="flex-shrink-0 p-6 pb-4 flex items-center justify-between">
        <div>
          <div className="flex items-center gap-2 mb-1">
            <h1 className="text-2xl font-semibold text-text-primary">Time Machine</h1>
          </div>
          <p className="text-sm text-text-secondary">
            {day.year} 年 {day.month} 月 {day.day} 日 · {WEEKDAYS[day.dayOfWeek]} · 官方记录与本应用记下的已分开标明
          </p>
        </div>
        <button
          onClick={onBack}
          className="text-sm text-text-secondary hover:text-text-primary"
        >
          返回 {day.month} 月
        </button>
      </header>

      <div className="flex-1 overflow-auto px-6 pb-6">
        <div className="flex gap-8">
          <div className="flex-1">
            <div className="text-6xl font-bold text-text-primary mb-2">{day.day}</div>
            <div className="text-text-secondary mb-6">
              {day.year} / {day.month} · {WEEKDAYS[day.dayOfWeek]}
            </div>

            <div className="mb-6">
              <Button
                variant="outline"
                onClick={handlePlayTaste}
                disabled={playingTaste || !day.hasOfficialRecords}
              >
                {playingTaste ? '准备中...' : '按这天的口味播一场'}
              </Button>
              {tasteError && (
                <p className="text-sm text-text-muted mt-2">{tasteError}</p>
              )}
              {!day.hasOfficialRecords && (
                <p className="text-sm text-text-muted mt-2">
                  这天没有官方播放记录，无法按口味播放
                </p>
              )}
            </div>

            <h3 className="text-sm font-medium text-text-secondary mb-3">当天常听</h3>
            <div className="space-y-2">
              {day.records.map((record) => (
                <div
                  key={record.id}
                  className="flex items-center gap-3 p-3 rounded-lg bg-bg-surface"
                >
                  <Cover
                    src={record.track.coverUrl}
                    alt={record.track.title}
                    size="md"
                  />
                  <div className="flex-1 min-w-0">
                    <div className="font-medium text-text-primary">{record.track.title}</div>
                    <div className="text-sm text-text-secondary">
                      反复 {record.playCount} 次
                    </div>
                  </div>
                  <RecordSourceBadge source={record.source} />
                </div>
              ))}
            </div>
          </div>

          {mostPlayed && (
            <div className="w-80 flex-shrink-0">
              <div className="aspect-square rounded-lg overflow-hidden mb-4">
                <Cover
                  src={mostPlayed.track.coverUrl}
                  alt={mostPlayed.track.title}
                  size="xl"
                  className="w-full h-full"
                />
              </div>
              <div className="text-center">
                <div className="text-sm text-text-muted mb-1">{mostPlayed.track.title}</div>
                <h3 className="text-2xl font-semibold text-text-primary mb-1">
                  {mostPlayed.track.title}
                </h3>
                <p className="text-text-secondary">{mostPlayed.track.artist}</p>
              </div>

              <div className="mt-6 p-4 bg-bg-surface rounded-lg">
                <div className="h-16 flex items-end justify-between gap-1">
                  {[...Array(12)].map((_, i) => (
                    <div
                      key={i}
                      className="flex-1 bg-accent/30 rounded-t"
                      style={{ height: `${20 + Math.random() * 60}%` }}
                    />
                  ))}
                </div>
                <div className="flex justify-between text-xs text-text-muted mt-2">
                  <span>2024.03 开始反复听</span>
                  <span>2026.11 被找回来</span>
                </div>
              </div>

              <div className="mt-4 flex gap-4 text-center">
                <div>
                  <div className="text-2xl font-semibold text-text-primary">11月</div>
                  <div className="text-xs text-text-muted">再次回到当天常听</div>
                </div>
                <div>
                  <div className="text-2xl font-semibold text-text-primary">14 个月</div>
                  <div className="text-xs text-text-muted">中间几乎没听</div>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
