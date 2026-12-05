'use client';

import { useState, useEffect } from 'react';
import { clsx } from 'clsx';
import {
  getApiClient,
  ApiRequestError,
  STREAM_REJECTED_NEXT_STEP,
} from '@/api';
import { markPracticeLive } from '@/lib/practiceHandoff';
import { useAppStore } from '@/store/app';
import type { TrackStructure, PartnerTrack } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { Badge } from '@/components/ui/Badge';
import { Button } from '@/components/ui/Button';

export function TeachStructureOverlay() {
  const teachTrack = useAppStore((s) => s.teachTrack);
  const closeTeachStructure = useAppStore((s) => s.closeTeachStructure);
  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const setEngineSwitching = useAppStore((s) => s.setEngineSwitching);

  const [structure, setStructure] = useState<TrackStructure | null>(null);
  const [partners, setPartners] = useState<PartnerTrack[]>([]);
  const [activeSection, setActiveSection] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [partnerHint, setPartnerHint] = useState<string | null>(null);

  useEffect(() => {
    if (!teachTrack) return;

    const loadData = async () => {
      setLoading(true);
      setPartnerHint(null);
      try {
        const api = getApiClient();
        const fileId = teachTrack.filePath || teachTrack.id;
        const [structureData, partnersData] = await Promise.all([
          api.structure.getStructure(teachTrack.id || 'stream'),
          api.structure.getPartners(fileId),
        ]);
        // Nolan stats (optional enrichment): GET /v1/listen/stats?fileId=
        let listenCount: number | null = null;
        try {
          const stats = await api.parallelLives.getStats({ fileId });
          listenCount = stats.listenCount;
        } catch {
          listenCount = null;
        }
        setStructure(structureData);
        setPartners(
          listenCount && listenCount > 0
            ? partnersData.map((p) => ({
                ...p,
                matchReason: `${p.matchReason} · 有效收听 ${listenCount}`,
              }))
            : partnersData
        );
        if (partnersData.length === 0) {
          setPartnerHint(
            '合拍搭档来自文件库与练习引擎。有本地文件并启动 file-engine 后会在这里出现。'
          );
        }
      } catch {
        setStructure(null);
        setPartners([]);
        setPartnerHint('讲解层搭档暂不可用。');
      } finally {
        setLoading(false);
      }
    };

    loadData();
  }, [teachTrack]);

  const handleLoadToDeck = async () => {
    if (!teachTrack?.fileConfirmed) return;
    const api = getApiClient();
    const fileId = teachTrack.filePath || teachTrack.id;
    setEngineSwitching(true, '正在切到文件引擎…');
    try {
      await api.playback.handoffToFile(fileId);
      await api.fileEngine.loadToDeck('A', fileId, true);
      markPracticeLive();
      setActiveEngine('file');
      setCurrentView('after-hours');
      closeTeachStructure();
    } catch (error) {
      const hint =
        error instanceof ApiRequestError && error.isStreamRejected()
          ? STREAM_REJECTED_NEXT_STEP
          : '上盘失败。确认是用户拥有的文件，且 file-engine 已启动。';
      setEngineSwitching(false, hint);
      setTimeout(() => setEngineSwitching(false, null), 2000);
      return;
    }
    setEngineSwitching(false, null);
  };

  const handleListenStructure = () => {
    // Static structure only — no seek unless official structure fields exist.
  };

  const handleImportFiles = async () => {
    const api = getApiClient();
    try {
      const tokens = await api.library.pickAndImportFiles();
      if (tokens.length === 0) {
        setPartnerHint(
          '添加本地或云盘文件需要桌面壳文件选择，或由 aloud-core 导入后再上双盘。'
        );
      }
    } catch {
      setPartnerHint('导入失败。');
    }
  };

  if (!teachTrack) return null;

  return (
    <div className="absolute inset-0 bg-bg-base/95 backdrop-blur-sm z-50 overflow-auto">
      <div className="max-w-4xl mx-auto p-8">
        <header className="flex items-start justify-between mb-8">
          <div>
            <h1 className="text-2xl font-semibold text-text-primary mb-1">Quiet Room</h1>
            <p className="text-sm text-text-secondary">
              讲解层叠在干净播放壳上，不是工作台，也不露出灰掉的双盘控件。
            </p>
          </div>
          <button
            onClick={closeTeachStructure}
            className="text-text-secondary hover:text-text-primary p-2"
          >
            <CloseIcon />
          </button>
        </header>

        <div className="flex gap-8">
          <div className="w-72 flex-shrink-0">
            <div className="relative aspect-square rounded-lg overflow-hidden mb-4">
              <Cover
                src={teachTrack.coverUrl}
                alt={teachTrack.title}
                size="xl"
                className="w-full h-full"
              />
              <div className="absolute bottom-2 left-2">
                <div className="text-xs text-white bg-black/60 px-2 py-1 rounded">
                  {teachTrack.title || '当前曲'}
                </div>
              </div>
            </div>

            <h2 className="text-2xl font-semibold text-text-primary">
              {teachTrack.title || '先听结构'}
            </h2>
            <p className="text-text-secondary mb-2">{teachTrack.artist}</p>
            <p className="text-text-muted text-sm mb-4">歌不停，不弹窗</p>
          </div>

          <div className="flex-1">
            <div className="bg-bg-surface rounded-lg p-6 mb-6">
              <h3 className="text-lg font-medium text-text-primary mb-2">先听结构</h3>
              <p className="text-sm text-text-secondary mb-4">
                把这首歌听清楚，再决定要不要上双盘。完整双盘需要你拥有的文件，网易云流媒体这一版不能在双盘上练。
              </p>

              {loading ? (
                <div className="flex items-center justify-center py-8">
                  <div className="animate-spin w-6 h-6 border-2 border-accent border-t-transparent rounded-full" />
                </div>
              ) : structure ? (
                <div className="space-y-2">
                  {structure.sections.map((section) => (
                    <button
                      key={section.id}
                      type="button"
                      onClick={() => setActiveSection(section.id)}
                      className={clsx(
                        'w-full flex items-center gap-3 p-3 rounded-lg transition-colors text-left',
                        activeSection === section.id
                          ? 'bg-accent-muted'
                          : 'hover:bg-bg-hover'
                      )}
                    >
                      <span className={clsx(
                        'flex-1 font-medium',
                        activeSection === section.id ? 'text-accent' : 'text-text-primary'
                      )}>
                        {section.label}
                      </span>
                    </button>
                  ))}
                </div>
              ) : (
                <p className="text-text-muted text-sm">结构数据暂不可用</p>
              )}

              <p className="text-xs text-text-muted mt-4">
                点段落可对照听结构；精确跳转依赖官方结构字段，第一版不做假 seek。
              </p>
            </div>

            <div className="flex flex-wrap gap-3 mb-6">
              {teachTrack.fileConfirmed ? (
                <Button variant="primary" onClick={() => void handleLoadToDeck()}>
                  放到 A 盘练
                </Button>
              ) : (
                <Button variant="primary" onClick={() => void handleImportFiles()}>
                  添加本地或云盘文件，再上双盘
                </Button>
              )}
              <Button variant="secondary" onClick={handleListenStructure}>
                先按讲解听
              </Button>
            </div>
          </div>

          <div className="w-64 flex-shrink-0">
            <h3 className="text-sm font-medium text-text-secondary mb-3">可能合拍的搭档</h3>
            {partnerHint && (
              <p className="text-xs text-text-muted mb-3">{partnerHint}</p>
            )}
            <div className="space-y-3">
              {partners.map((partner) => (
                <div key={partner.track.id} className="p-3 rounded-lg bg-bg-surface">
                  <div className="flex items-start gap-3 mb-2">
                    <Cover
                      src={partner.track.coverUrl}
                      alt={partner.track.title}
                      size="sm"
                    />
                    <div className="min-w-0 flex-1">
                      <div className="font-medium text-text-primary truncate text-sm">
                        {partner.track.title}
                      </div>
                      <div className="text-xs text-text-secondary">
                        {partner.track.artist}
                      </div>
                    </div>
                    {partner.canLoadToDeck ? (
                      <Badge variant="file">文件</Badge>
                    ) : (
                      <Badge variant="stream">流媒体·仅讲解</Badge>
                    )}
                  </div>
                  <p className="text-xs text-text-muted">{partner.matchReason}</p>
                  {!partner.canLoadToDeck && (
                    <p className="text-xs text-text-muted mt-1">
                      添加文件后才能放到 B 盘
                    </p>
                  )}
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

function CloseIcon() {
  return (
    <svg width="20" height="20" viewBox="0 0 20 20" fill="currentColor">
      <path d="M15.8 4.2a.9.9 0 0 0-1.3 0L10 8.7 5.5 4.2a.9.9 0 1 0-1.3 1.3L8.7 10l-4.5 4.5a.9.9 0 1 0 1.3 1.3l4.5-4.5 4.5 4.5a.9.9 0 1 0 1.3-1.3L11.3 10l4.5-4.5a.9.9 0 0 0 0-1.3z" />
    </svg>
  );
}
