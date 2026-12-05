'use client';

import { useCallback, useEffect, useRef, useState } from 'react';
import { clsx } from 'clsx';
import { useAppStore } from '@/store/app';
import type { Theme } from '@/types';
import { Button } from '@/components/ui/Button';
import {
  AUTH_CORE_NOT_RUNNING,
  AUTH_LOGIN_UNAVAILABLE,
  AUTH_QR_LOAD_FAILED,
  AUTH_STATUS_UNAVAILABLE,
  getApiClient,
  officialAuthErrorMessage,
} from '@/api';
import type { AuthStatusDto, LoginStateDto } from '@/api/contracts';

const THEMES: { id: Theme; label: string; color: string }[] = [
  { id: 'ivory', label: '象牙（默认）', color: '#e6d9c4' },
  { id: 'clay', label: '陶土', color: '#b26549' },
  { id: 'sage', label: '灰绿', color: '#7c8c71' },
];

interface SettingsPanelProps {
  isOpen: boolean;
  onClose: () => void;
}

export function SettingsPanel({ isOpen, onClose }: SettingsPanelProps) {
  const theme = useAppStore((s) => s.theme);
  const setTheme = useAppStore((s) => s.setTheme);

  const [status, setStatus] = useState<AuthStatusDto | null>(null);
  const [statusPhase, setStatusPhase] = useState<'loading' | 'ready' | 'error'>(
    'loading'
  );
  const [loginState, setLoginState] = useState<LoginStateDto | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [coreDown, setCoreDown] = useState(false);

  const pollRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const closedRef = useRef(false);

  const stopPolling = useCallback(() => {
    if (pollRef.current) {
      clearInterval(pollRef.current);
      pollRef.current = null;
    }
  }, []);

  const probeCoreDown = useCallback(async (): Promise<boolean> => {
    try {
      const reachable = await getApiClient().readiness.coreReachable();
      if (!closedRef.current) setCoreDown(!reachable);
      return !reachable;
    } catch {
      if (!closedRef.current) setCoreDown(true);
      return true;
    }
  }, []);

  const refreshStatus = useCallback(async () => {
    try {
      const next = await getApiClient().auth.getStatus();
      if (closedRef.current) return;
      setStatus(next);
      setStatusPhase('ready');
      setError(null);
      setCoreDown(false);
      if (next.loggedIn) {
        setLoginState(null);
        stopPolling();
      }
    } catch (err) {
      if (closedRef.current) return;
      setStatus(null);
      setStatusPhase('error');
      if (await probeCoreDown()) {
        setError(AUTH_CORE_NOT_RUNNING);
        return;
      }
      setError(officialAuthErrorMessage(err, AUTH_STATUS_UNAVAILABLE));
    }
  }, [probeCoreDown, stopPolling]);

  const handleLoginState = useCallback(
    (state: LoginStateDto) => {
      if (closedRef.current) return;
      setLoginState(state);
      if (state.state === 'success') {
        stopPolling();
        setBusy(false);
        setError(null);
        void refreshStatus();
      } else if (state.state === 'failed') {
        stopPolling();
        setBusy(false);
        setError(state.message);
      } else if (state.state === 'cancelled') {
        stopPolling();
        setBusy(false);
        setError('登录已取消');
      }
    },
    [refreshStatus, stopPolling]
  );

  const pollWait = useCallback(async () => {
    try {
      const state = await getApiClient().auth.waitLogin();
      handleLoginState(state);
    } catch (err) {
      if (closedRef.current) return;
      stopPolling();
      setBusy(false);
      setLoginState(null);
      setError(officialAuthErrorMessage(err, '登录等待失败，请重试'));
    }
  }, [handleLoginState, stopPolling]);

  useEffect(() => {
    if (!isOpen) {
      closedRef.current = true;
      stopPolling();
      return;
    }

    closedRef.current = false;
    let unsub: (() => void) | undefined;

    void (async () => {
      // Reset login UI when opening (async so we avoid sync setState-in-effect lint).
      setLoginState(null);
      setBusy(false);
      setError(null);
      setCoreDown(false);
      setStatusPhase('loading');

      try {
        const next = await getApiClient().auth.getStatus();
        if (closedRef.current) return;
        setStatus(next);
        setStatusPhase('ready');
        setError(null);
        setCoreDown(false);
        if (next.loggedIn) setLoginState(null);
      } catch (err) {
        if (closedRef.current) return;
        setStatus(null);
        setStatusPhase('error');
        if (await probeCoreDown()) {
          setError(AUTH_CORE_NOT_RUNNING);
        } else {
          setError(officialAuthErrorMessage(err, AUTH_STATUS_UNAVAILABLE));
        }
      }

      try {
        unsub = getApiClient().auth.subscribeStatus((next) => {
          if (closedRef.current) return;
          setStatus(next);
          setStatusPhase('ready');
          setCoreDown(false);
          if (next.loggedIn) {
            setLoginState(null);
            stopPolling();
          }
        });
      } catch {
        // HTTP status above is enough when WS is unavailable
      }
    })();

    return () => {
      closedRef.current = true;
      stopPolling();
      unsub?.();
    };
  }, [isOpen, probeCoreDown, stopPolling]);

  const handleStartLogin = async () => {
    setBusy(true);
    setError(null);
    stopPolling();
    try {
      const state = await getApiClient().auth.startLogin();
      handleLoginState(state);
      if (state.state === 'qrPending' || state.state === 'qrScanned') {
        setBusy(false);
        pollRef.current = setInterval(() => {
          void pollWait();
        }, 1500);
      } else {
        setBusy(false);
      }
    } catch (err) {
      stopPolling();
      setBusy(false);
      setLoginState(null);
      if (await probeCoreDown()) {
        setError(AUTH_CORE_NOT_RUNNING);
      } else {
        setError(officialAuthErrorMessage(err, AUTH_LOGIN_UNAVAILABLE));
      }
    }
  };

  const handleLogout = async () => {
    setBusy(true);
    setError(null);
    stopPolling();
    try {
      await getApiClient().auth.logout();
      setLoginState(null);
      await refreshStatus();
      setBusy(false);
    } catch (err) {
      setBusy(false);
      setError(err instanceof Error ? err.message : '退出登录失败');
    }
  };

  if (!isOpen) return null;

  const loggedIn = Boolean(status?.loggedIn);
  const nickname =
    status?.user?.nickname || status?.nickname || status?.displayName || null;
  const qrPending = loginState?.state === 'qrPending' ? loginState : null;
  const credentialsBlocked = status?.credentialsConfigured === false;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50">
      <div className="bg-bg-elevated rounded-lg p-6 w-96 max-h-[80vh] overflow-auto">
        <div className="flex items-center justify-between mb-6">
          <h2 className="text-lg font-medium text-text-primary">设置</h2>
          <button
            onClick={onClose}
            className="text-text-secondary hover:text-text-primary p-1"
          >
            <CloseIcon />
          </button>
        </div>

        <section className="mb-6">
          <h3 className="text-sm font-medium text-text-secondary mb-3">主题</h3>
          <div className="space-y-2">
            {THEMES.map((t) => (
              <button
                key={t.id}
                onClick={() => setTheme(t.id)}
                className={clsx(
                  'w-full flex items-center gap-3 p-3 rounded-lg transition-colors text-left',
                  theme === t.id
                    ? 'bg-accent-muted'
                    : 'hover:bg-bg-hover'
                )}
              >
                <div
                  className="w-6 h-6 rounded-full"
                  style={{ backgroundColor: t.color }}
                />
                <span className={clsx(
                  theme === t.id ? 'text-accent' : 'text-text-primary'
                )}>
                  {t.label}
                </span>
              </button>
            ))}
          </div>
        </section>

        <section className="mb-6">
          <h3 className="text-sm font-medium text-text-secondary mb-3">曲库来源</h3>
          <div className="space-y-2">
            <div className="p-3 rounded-lg bg-bg-surface space-y-3">
              <div className="flex items-center justify-between gap-3">
                <span className="text-text-primary">网易云音乐</span>
                <span
                  className={clsx(
                    'text-xs',
                    loggedIn ? 'text-accent' : 'text-text-muted'
                  )}
                >
                  {loggedIn
                    ? nickname
                      ? `已登录 · ${nickname}`
                      : '已登录'
                    : statusPhase === 'ready'
                      ? '未登录'
                      : coreDown
                        ? AUTH_CORE_NOT_RUNNING
                        : statusPhase === 'error'
                          ? '未能读取'
                          : '正在读取…'}
                </span>
              </div>

              {error && <p className="text-xs text-text-muted">{error}</p>}

              {credentialsBlocked && (
                <p className="text-xs text-text-muted">
                  官方凭证未配置，无法开始登录。
                </p>
              )}

              {qrPending && (
                <div className="space-y-2">
                  {qrPending.qrDataUrl ? (
                    // Data URL from /v1/auth — plain img avoids next/image remote config.
                    // eslint-disable-next-line @next/next/no-img-element
                    <img
                      src={qrPending.qrDataUrl}
                      alt="官方登录二维码"
                      className="w-44 h-44 mx-auto bg-white rounded"
                      onError={() => setError(AUTH_QR_LOAD_FAILED)}
                    />
                  ) : (
                    <p className="text-xs text-text-muted text-center">
                      {AUTH_QR_LOAD_FAILED}
                    </p>
                  )}
                  <p className="text-xs text-text-muted text-center">
                    使用网易云音乐 App 扫码登录
                  </p>
                  {qrPending.loginUrl && (
                    <p className="text-xs text-center">
                      <a
                        href={qrPending.loginUrl}
                        target="_blank"
                        rel="noreferrer"
                        className="text-accent hover:underline"
                      >
                        打开登录链接
                      </a>
                    </p>
                  )}
                </div>
              )}

              {loginState?.state === 'qrScanned' && (
                <p className="text-xs text-text-muted text-center">
                  已扫码，请在手机上确认…
                </p>
              )}

              <div className="flex flex-wrap gap-2">
                {loggedIn ? (
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={busy}
                    onClick={() => void handleLogout()}
                  >
                    退出登录
                  </Button>
                ) : (
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={busy || credentialsBlocked}
                    onClick={() => void handleStartLogin()}
                  >
                    {qrPending ? '刷新二维码' : '扫码登录'}
                  </Button>
                )}
              </div>
            </div>
            <div className="flex items-center justify-between p-3 rounded-lg bg-bg-surface opacity-50">
              <span className="text-text-secondary">Spotify</span>
              <span className="text-xs text-text-muted">预留</span>
            </div>
            <div className="flex items-center justify-between p-3 rounded-lg bg-bg-surface opacity-50">
              <span className="text-text-secondary">Apple Music</span>
              <span className="text-xs text-text-muted">预留</span>
            </div>
            <div className="flex items-center justify-between p-3 rounded-lg bg-bg-surface opacity-50">
              <span className="text-text-secondary">QQ 音乐</span>
              <span className="text-xs text-text-muted">预留</span>
            </div>
          </div>
        </section>

        <section>
          <h3 className="text-sm font-medium text-text-secondary mb-3">本地文件库</h3>
          <div className="p-3 rounded-lg bg-bg-surface">
            <p className="text-sm text-text-muted mb-2">
              扫描本地音乐文件，与流媒体曲库匹配
            </p>
            <Button variant="secondary" size="sm" disabled>
              添加文件夹
            </Button>
          </div>
        </section>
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
