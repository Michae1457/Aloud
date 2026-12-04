'use client';

import { useEffect, useState, type ReactNode } from 'react';
import { initApiClient, getApiClient } from '@/api';
import { useAppStore } from '@/store/app';

/**
 * Resolves module base URLs (incl. Tauri get_core_url) and syncs playback layer
 * before the shell mounts. Official vs file bars stay mutually exclusive.
 */
export function ApiBootstrap({ children }: { children: ReactNode }) {
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const setActiveEngine = useAppStore((s) => s.setActiveEngine);
  const setEngineSwitching = useAppStore((s) => s.setEngineSwitching);

  useEffect(() => {
    let cancelled = false;
    let unsubLayer: (() => void) | undefined;
    let unsubSwitch: (() => void) | undefined;

    (async () => {
      try {
        await initApiClient();
        if (cancelled) return;
        const api = getApiClient();

        unsubLayer = api.playback.subscribeLayer((layer) => {
          if (layer.activeLayer === 'file') {
            setActiveEngine('file');
          } else if (layer.activeLayer === 'official') {
            setActiveEngine('official');
          }
        });

        unsubSwitch = api.playback.subscribeEngineSwitching((hint, switching) => {
          setEngineSwitching(switching, hint);
        });

        try {
          const engine = await api.fileEngine.getRawEngineState();
          if (engine?.layer === 'file' || engine?.fileSounding) {
            setActiveEngine('file');
          }
        } catch {
          // file engine optional at boot
        }

        setReady(true);
      } catch (err) {
        if (!cancelled) {
          setError(
            err instanceof Error
              ? err.message
              : '无法初始化本机模块连接'
          );
          // Still mark ready so the shell can show on-canvas empty states.
          try {
            await initApiClient();
          } catch {
            // ignore
          }
          setReady(true);
        }
      }
    })();

    return () => {
      cancelled = true;
      unsubLayer?.();
      unsubSwitch?.();
    };
  }, [setActiveEngine, setEngineSwitching]);

  if (!ready) {
    return (
      <div className="flex h-screen w-screen items-center justify-center bg-bg-base text-text-secondary text-sm">
        连接本机模块…
      </div>
    );
  }

  return (
    <>
      {error && (
        <div className="absolute top-0 inset-x-0 z-[100] px-4 py-2 text-center text-xs text-text-secondary bg-bg-elevated border-b border-border-subtle">
          {error} · 界面仍可打开；各面在模块可达时再拉真实数据。
        </div>
      )}
      {children}
    </>
  );
}
