'use client';

import { useState, useEffect } from 'react';
import { clsx } from 'clsx';
import { getApiClient } from '@/api';
import { useAppStore } from '@/store/app';
import { usePlaybackStore } from '@/store/playback';
import type { Track, TrackStructure, PartnerTrack } from '@/types';
import { Cover } from '@/components/ui/Cover';
import { Badge } from '@/components/ui/Badge';
import { Button } from '@/components/ui/Button';

function formatTime(seconds: number): string {
  const mins = Math.floor(seconds / 60);
  const secs = Math.floor(seconds % 60);
  return `${mins}:${secs.toString().padStart(2, '0')}`;
}

export function TeachStructureOverlay() {
  const teachTrack = useAppStore((s) => s.teachTrack);
  const closeTeachStructure = useAppStore((s) => s.closeTeachStructure);
  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const setCurrentView = useAppStore((s) => s.setCurrentView);
  const playbackState = usePlaybackStore((s) => s.state);

  const [structure, setStructure] = useState<TrackStructure | null>(null);
  const [partners, setPartners] = useState<PartnerTrack[]>([]);
  const [activeSection, setActiveSection] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    if (!teachTrack) return;

    const loadData = async () => {
      setLoading(true);
      try {
        const api = getApiClient();
        const [structureData, partnersData] = await Promise.all([
          api.structure.getStructure(teachTrack.id),
          api.structure.getPartners(teachTrack.id),
        ]);
        setStructure(structureData);
        setPartners(partnersData);
      } catch (error) {
        console.error('Failed to load structure:', error);
      } finally {
        setLoading(false);
      }
    };

    loadData();
  }, [teachTrack]);

  const handleLoadToDeck = async () => {
    if (!teachTrack?.fileConfirmed) return;
    setActiveEngine('file');
    setCurrentView('after-hours');
    closeTeachStructure();
  };

  const handleListenStructure = () => {
    // For stream-only, just starts guided listening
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
                  {teachTrack.title}
                </div>
              </div>
            </div>

            <h2 className="text-2xl font-semibold text-text-primary">{teachTrack.title}</h2>
            <p className="text-text-secondary mb-2">{teachTrack.artist}</p>
            <p className="text-text-muted text-sm mb-4">
              {teachTrack.fileConfirmed ? '歌不停，不弹窗' : '歌不停，不弹窗'}
            </p>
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
                  {structure.sections.map((section, index) => (
                    <button
                      key={section.id}
                      onClick={() => setActiveSection(section.id)}
                      className={clsx(
                        'w-full flex items-center gap-3 p-3 rounded-lg transition-colors text-left',
                        activeSection === section.id
                          ? 'bg-accent-muted'
                          : 'hover:bg-bg-hover'
                      )}
                    >
                      <span className="tabular-nums text-sm text-text-tertiary w-14">
                        {formatTime(section.startTime)}
                      </span>
                      <span className={clsx(
                        'flex-1 font-medium',
                        activeSection === section.id ? 'text-accent' : 'text-text-primary'
                      )}>
                        {section.label}
                      </span>
                      <span className="tabular-nums text-sm text-text-tertiary">
                        {formatTime(section.endTime - section.startTime)}
                      </span>
                    </button>
                  ))}
                </div>
              ) : (
                <p className="text-text-muted text-sm">结构数据暂不可用</p>
              )}

              <p className="text-xs text-text-muted mt-4">
                点段落即可单曲跳转，当前停在主歌，适合作为练习时的听结构起点。
              </p>
            </div>

            <div className="flex gap-3 mb-6">
              {teachTrack.fileConfirmed ? (
                <Button variant="primary" onClick={handleLoadToDeck}>
                  添加本地或云盘文件，再上双盘
                </Button>
              ) : (
                <Button variant="outline" onClick={handleListenStructure}>
                  按讲解听
                </Button>
              )}
            </div>
          </div>

          <div className="w-64 flex-shrink-0">
            <h3 className="text-sm font-medium text-text-secondary mb-3">可能合拍的搭档</h3>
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
                      <Badge variant="stream">流媒体仅讲解</Badge>
                    )}
                  </div>
                  <p className="text-xs text-text-muted">{partner.matchReason}</p>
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
