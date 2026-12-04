'use client';

import { useState, useEffect, useMemo } from 'react';
import { clsx } from 'clsx';
import {
  getApiClient,
  NO_OFFICIAL_PLAYABLE,
  NO_OFFICIAL_PLAYABLE_NEXT_STEP,
} from '@/api';
import type { DayHistory, ListeningRecord } from '@/types';
import type { ListenRelationshipDto } from '@/api/client';
import { Cover } from '@/components/ui/Cover';
import { RecordSourceBadge } from '@/components/ui/Badge';
import { Button } from '@/components/ui/Button';

const WEEKDAYS = ['周日', '周一', '周二', '周三', '周四', '周五', '周六'];

function formatMonthChinese(month: number): string {
  return `${['一', '二', '三', '四', '五', '六', '七', '八', '九', '十', '十一', '十二'][month - 1]}月`;
}

export function TimeMachineView() {
  const today = new Date();
  const [years, setYears] = useState<number[]>([today.getFullYear()]);
  const [selectedYear, setSelectedYear] = useState(today.getFullYear());
  const [selectedMonth, setSelectedMonth] = useState(today.getMonth() + 1);
  const [months, setMonths] = useState<
    Array<{ month: number; hasRecords: boolean }>
  >([]);
  const [history, setHistory] = useState<DayHistory[]>([]);
  const [loading, setLoading] = useState(true);
  const [selectedDay, setSelectedDay] = useState<DayHistory | null>(null);
  const [moduleHint, setModuleHint] = useState<string | null>(null);

  useEffect(() => {
    const loadYears = async () => {
      try {
        const api = getApiClient();
        const list = await api.timeMachine.getYears();
        if (list.length) {
          setYears(list);
          if (!list.includes(selectedYear)) {
            setSelectedYear(list[0]);
          }
        }
      } catch {
        // keep default year
      }
    };
    void loadYears();
  }, [selectedYear]);

  useEffect(() => {
    const loadMonths = async () => {
      try {
        const api = getApiClient();
        const list = await api.timeMachine.getMonths(selectedYear);
        setMonths(list);
        const withRecords = list.filter((m) => m.hasRecords).map((m) => m.month);
        if (withRecords.length && !withRecords.includes(selectedMonth)) {
          setSelectedMonth(withRecords[withRecords.length - 1]);
        }
      } catch {
        setMonths([]);
      }
    };
    void loadMonths();
    // selectedMonth intentionally omitted — only re-pick when year/months change
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selectedYear]);

  useEffect(() => {
    const loadHistory = async () => {
      setLoading(true);
      setModuleHint(null);
      try {
        const api = getApiClient();
        const reachable = await api.readiness.listenReachable();
        if (!reachable) {
          setHistory([]);
          setModuleHint(
            'Time Machine 模块暂不可达。启动 aloud-listen 后，这里会显示本机账本与官方记录。'
          );
          return;
        }
        // Exact Nolan path: GET /v1/listen/time-machine/days?year=&month=
        const data = await api.timeMachine.getHistory(selectedYear, selectedMonth);
        setHistory(data);
      } catch {
        setHistory([]);
        setModuleHint('加载听歌史失败。确认 aloud-listen 已启动。');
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

  if (selectedDay) {
    return (
      <DayDetailView
        key={selectedDay.date}
        day={selectedDay}
        onBack={() => setSelectedDay(null)}
        onRefreshDay={async (date) => {
          try {
            const detail = await getApiClient().timeMachine.getDayDetail(date);
            setSelectedDay(detail);
          } catch {
            // keep preview day
          }
        }}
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

      <div className="flex-shrink-0 px-6 pb-4 flex flex-col gap-3">
        <div className="flex items-center gap-4 flex-wrap">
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
        {months.length > 0 && (
          <div className="flex items-center gap-1 flex-wrap">
            {months.map(({ month, hasRecords }) => (
              <button
                key={month}
                type="button"
                onClick={() => setSelectedMonth(month)}
                className={clsx(
                  'px-2.5 py-1 rounded text-xs transition-colors',
                  selectedMonth === month
                    ? 'bg-accent-muted text-accent font-medium'
                    : hasRecords
                      ? 'text-text-secondary hover:text-text-primary'
                      : 'text-text-muted/60'
                )}
              >
                {formatMonthChinese(month)}
              </button>
            ))}
          </div>
        )}
      </div>

      <div className="flex-1 overflow-auto px-6 pb-6">
        {moduleHint && (
          <p className="text-sm text-text-muted mb-4">{moduleHint}</p>
        )}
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
            {!moduleHint && Object.keys(groupedByMonth).length === 0 && (
              <p className="text-sm text-text-muted">这个月还没有记录。</p>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

function MonthSection({
  month,
  days,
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
          <div className="text-text-muted text-sm py-2">
            {isToday ? '还没有这一天的记录' : '没有记录'}
          </div>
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

const PLAY_TASTE_LOCKED = NO_OFFICIAL_PLAYABLE_NEXT_STEP;

function DayDetailView({
  day,
  onBack,
  onRefreshDay,
}: {
  day: DayHistory;
  onBack: () => void;
  onRefreshDay: (date: string) => Promise<void>;
}) {
  const [playingTaste, setPlayingTaste] = useState(false);
  const [tasteOverride, setTasteOverride] = useState<{
    locked: boolean;
    message: string | null;
  } | null>(null);
  const [relationship, setRelationship] = useState<ListenRelationshipDto | null>(null);

  useEffect(() => {
    void onRefreshDay(day.date);
    // intentionally once on open
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [day.date]);

  const tasteLocked = tasteOverride?.locked ?? !day.hasOfficialRecords;
  const tasteMessage =
    tasteOverride?.message ??
    (!day.hasOfficialRecords ? PLAY_TASTE_LOCKED : null);

  const mostPlayed = day.records.reduce((max, r) =>
    r.playCount > (max?.playCount || 0) ? r : max, day.records[0]
  );

  useEffect(() => {
    if (!mostPlayed?.workId) return;
    let cancelled = false;
    (async () => {
      try {
        const api = getApiClient();
        const data = await api.timeMachine.getRelationship(
          mostPlayed.workId!,
          day.date
        );
        if (!cancelled) setRelationship(data);
      } catch {
        if (!cancelled) setRelationship(null);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [mostPlayed, day.date]);

  const handlePlayTaste = async () => {
    setPlayingTaste(true);
    setTasteOverride({ locked: false, message: null });
    try {
      const api = getApiClient();
      // Exact Nolan: POST .../play-taste → 409 NO_OFFICIAL_PLAYABLE on-canvas (no modal).
      const result = await api.timeMachine.playTaste(day.date);
      if (!result.canPlay) {
        setTasteOverride({
          locked: true,
          message:
            result.code === NO_OFFICIAL_PLAYABLE ||
            result.reason?.includes('干净壳')
              ? result.reason || PLAY_TASTE_LOCKED
              : result.reason || PLAY_TASTE_LOCKED,
        });
      } else {
        setTasteOverride({ locked: false, message: null });
      }
    } catch {
      setTasteOverride({ locked: false, message: '播放失败，请重试' });
    } finally {
      setPlayingTaste(false);
    }
  };

  const showLockedCopy = tasteLocked || !day.hasOfficialRecords;
  const points = relationship?.points || [];
  const maxCount = Math.max(
    1,
    ...points.map((p) => p.officialCount + p.localCount)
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
        <Button variant="text" size="sm" onClick={onBack}>
          返回 {day.month} 月
        </Button>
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
                variant="secondary"
                onClick={handlePlayTaste}
                disabled={playingTaste || !day.hasOfficialRecords}
              >
                {playingTaste ? '准备中...' : '按这天的口味播一场'}
              </Button>
              {showLockedCopy ? (
                <p className="text-sm text-text-muted mt-2">
                  {tasteMessage || PLAY_TASTE_LOCKED}
                </p>
              ) : (
                tasteMessage && (
                  <p className="text-sm text-text-muted mt-2">{tasteMessage}</p>
                )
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
                {points.length > 0 ? (
                  <>
                    <div className="h-16 flex items-end justify-between gap-1">
                      {points.slice(-12).map((point) => {
                        const total = point.officialCount + point.localCount;
                        const height = Math.max(8, Math.round((total / maxCount) * 100));
                        return (
                          <div
                            key={point.weekStart}
                            className="flex-1 bg-accent/30 rounded-t"
                            style={{ height: `${height}%` }}
                            title={`${point.weekStart}: ${total}`}
                          />
                        );
                      })}
                    </div>
                    <div className="flex justify-between text-xs text-text-muted mt-2">
                      <span>
                        {relationship?.phases.startedRepeating
                          ? `${relationship.phases.startedRepeating} 开始反复听`
                          : '次数起伏'}
                      </span>
                      <span>
                        {relationship?.phases.returned
                          ? `${relationship.phases.returned} 被找回来`
                          : ''}
                      </span>
                    </div>
                  </>
                ) : (
                  <p className="text-sm text-text-muted">
                    关系曲线数据不足时只展示已有次数，不编造阶段文案。
                  </p>
                )}
              </div>

              {(relationship?.phases.cooledOff || relationship?.phases.returned) && (
                <div className="mt-4 flex gap-4 text-center">
                  {relationship.phases.returned && (
                    <div>
                      <div className="text-2xl font-semibold text-text-primary">
                        {relationship.phases.returned.slice(0, 7)}
                      </div>
                      <div className="text-xs text-text-muted">再次回到当天常听</div>
                    </div>
                  )}
                  {relationship.phases.cooledOff && (
                    <div>
                      <div className="text-2xl font-semibold text-text-primary">
                        {relationship.phases.cooledOff.slice(0, 7)}
                      </div>
                      <div className="text-xs text-text-muted">中间冷掉的起点</div>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
