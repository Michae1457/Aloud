'use client';

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  ApiRequestError,
  AUTH_CORE_NOT_RUNNING,
  AUTH_CREDENTIALS_MISSING_NOTICE,
  AUTH_KEYCHAIN_UNAVAILABLE_NOTICE,
  AUTH_QR_LOAD_FAILED,
  getApiClient,
  openExternalUrl,
} from '@/api';
import type { LoginStateDto } from '@/api/contracts';
import { COPY } from './copy';
import { isOfficialHttpUrl, isOfficialQrSource } from './officialQr';

export type OfficialLoginPhase = 'idle' | 'qr' | 'page' | 'failed' | 'success';

const POLL_MS = 1500;
const DEFAULT_TIMEOUT_MS = 5 * 60 * 1000;

/**
 * Official desktop login only: POST /v1/auth/login/start and GET /v1/auth/login/wait.
 * The QR image is the `qrDataUrl` from that contract. This hook never draws a code.
 */
export function useOfficialLogin(options?: { onSuccess?: () => void }) {
  const onSuccessRef = useRef(options?.onSuccess);
  useEffect(() => {
    onSuccessRef.current = options?.onSuccess;
  }, [options?.onSuccess]);

  const [phase, setPhase] = useState<OfficialLoginPhase>('idle');
  const [qrDataUrl, setQrDataUrl] = useState<string | null>(null);
  const [loginUrl, setLoginUrl] = useState<string | null>(null);
  const [detail, setDetail] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const mountedRef = useRef(true);
  const pollRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const popupRef = useRef<Window | null>(null);
  const expiresAtRef = useRef(0);
  const pageOpenedRef = useRef(false);
  const succeededRef = useRef(false);
  const generationRef = useRef(0);
  const startingRef = useRef(false);

  const stopPolling = useCallback(() => {
    if (pollRef.current) {
      clearInterval(pollRef.current);
      pollRef.current = null;
    }
  }, []);

  const fail = useCallback(
    (message: string) => {
      if (succeededRef.current) return;
      generationRef.current += 1;
      stopPolling();
      popupRef.current = null;
      pageOpenedRef.current = false;
      setQrDataUrl(null);
      setLoginUrl(null);
      setDetail(message);
      setPhase('failed');
      setBusy(false);
    },
    [stopPolling]
  );

  const succeed = useCallback(() => {
    if (succeededRef.current) return;
    succeededRef.current = true;
    generationRef.current += 1;
    stopPolling();
    popupRef.current = null;
    pageOpenedRef.current = false;
    setQrDataUrl(null);
    setLoginUrl(null);
    setDetail(null);
    setPhase('success');
    setBusy(false);
    onSuccessRef.current?.();
  }, [stopPolling]);

  const applyPending = useCallback(
    (state: Extract<LoginStateDto, { state: 'qrPending' }>) => {
      if (!isOfficialQrSource(state.qrDataUrl)) {
        fail(AUTH_QR_LOAD_FAILED);
        return;
      }
      const exp = Date.parse(state.expiresAt);
      expiresAtRef.current = Number.isFinite(exp)
        ? exp
        : Date.now() + DEFAULT_TIMEOUT_MS;
      setQrDataUrl(state.qrDataUrl);
      setLoginUrl(isOfficialHttpUrl(state.loginUrl) ? state.loginUrl : null);
      setDetail(null);
      setPhase(pageOpenedRef.current ? 'page' : 'qr');
      setBusy(false);
    },
    [fail]
  );

  const handleState = useCallback(
    (state: LoginStateDto) => {
      if (!mountedRef.current || succeededRef.current) return;
      if (state.state === 'success') {
        succeed();
        return;
      }
      if (state.state === 'failed' || state.state === 'cancelled') {
        fail(COPY.fail);
        return;
      }
      if (state.state === 'qrPending') {
        applyPending(state);
        return;
      }
      if (state.state === 'qrScanned') {
        setBusy(false);
      }
    },
    [applyPending, fail, succeed]
  );

  const pollOnce = useCallback(async () => {
    if (!mountedRef.current || succeededRef.current) return;
    const generation = generationRef.current;
    const popup = popupRef.current;
    if (popup?.closed) {
      try {
        const state = await getApiClient().auth.waitLogin();
        if (generation !== generationRef.current || !mountedRef.current) return;
        if (state.state === 'success') {
          succeed();
          return;
        }
      } catch {
        // The official page closed before the session completed.
      }
      if (generation === generationRef.current) fail(COPY.fail);
      return;
    }
    if (expiresAtRef.current && Date.now() > expiresAtRef.current) {
      fail(COPY.fail);
      return;
    }
    try {
      const state = await getApiClient().auth.waitLogin();
      if (generation !== generationRef.current || !mountedRef.current) return;
      handleState(state);
    } catch (error) {
      if (generation !== generationRef.current || !mountedRef.current) return;
      if (succeededRef.current) return;
      if (
        error instanceof ApiRequestError &&
        (error.code === 'AUTH_QR_EXPIRED' ||
          error.code === 'AUTH_LOGIN_CANCELLED' ||
          error.code === 'AUTH_NOT_LOGGED_IN' ||
          error.code === 'AUTH_SESSION_EXPIRED')
      ) {
        fail(COPY.fail);
        return;
      }
      if (
        error instanceof ApiRequestError &&
        (error.code === 'UNREACHABLE' || error.status === 0)
      ) {
        return;
      }
      fail(failureCopy(error, false));
    }
  }, [fail, handleState, succeed]);

  const startPolling = useCallback(() => {
    stopPolling();
    pollRef.current = setInterval(() => {
      void pollOnce();
    }, POLL_MS);
  }, [pollOnce, stopPolling]);

  const start = useCallback(async () => {
    if (startingRef.current) return;
    startingRef.current = true;
    succeededRef.current = false;
    pageOpenedRef.current = false;
    popupRef.current = null;
    generationRef.current += 1;
    const generation = generationRef.current;
    setBusy(true);
    setDetail(null);
    stopPolling();
    try {
      const reachable = await getApiClient().readiness.coreReachable();
      if (!mountedRef.current || generation !== generationRef.current) return;
      if (!reachable) {
        fail(AUTH_CORE_NOT_RUNNING);
        return;
      }
      const state = await getApiClient().auth.startLogin();
      if (!mountedRef.current || generation !== generationRef.current) return;
      handleState(state);
      if (succeededRef.current || generation !== generationRef.current) return;
      if (state.state === 'qrPending' || state.state === 'qrScanned') {
        if (!expiresAtRef.current) {
          expiresAtRef.current = Date.now() + DEFAULT_TIMEOUT_MS;
        }
        if (state.state === 'qrPending' && !isOfficialQrSource(state.qrDataUrl)) {
          return;
        }
        startPolling();
      }
    } catch (error) {
      if (!mountedRef.current || generation !== generationRef.current) return;
      let coreDown = false;
      try {
        coreDown = !(await getApiClient().readiness.coreReachable());
      } catch {
        coreDown = true;
      }
      if (!mountedRef.current || generation !== generationRef.current) return;
      fail(failureCopy(error, coreDown));
    } finally {
      startingRef.current = false;
    }
  }, [fail, handleState, startPolling, stopPolling]);

  const openPage = useCallback(() => {
    if (!loginUrl || !isOfficialHttpUrl(loginUrl)) return;
    // window.open must run in the click turn so the browser keeps the handle.
    const popup = window.open(loginUrl, 'aloud-official-login');
    if (popup) {
      try {
        popup.opener = null;
      } catch {
        // Some browsers reject opener clearing. `.closed` still works.
      }
      popupRef.current = popup;
      pageOpenedRef.current = true;
      setPhase('page');
      return;
    }
    popupRef.current = null;
    void openExternalUrl(loginUrl).then((opened) => {
      if (!mountedRef.current || succeededRef.current || !opened) return;
      pageOpenedRef.current = true;
      setPhase('page');
    });
  }, [loginUrl]);

  const noteQrBroken = useCallback(() => {
    fail(AUTH_QR_LOAD_FAILED);
  }, [fail]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      stopPolling();
    };
  }, [stopPolling]);

  return {
    phase,
    qrDataUrl,
    loginUrl,
    detail,
    busy,
    start,
    openPage,
    noteQrBroken,
  };
}

function failureCopy(error: unknown, coreDown: boolean): string {
  if (coreDown) return AUTH_CORE_NOT_RUNNING;
  if (error instanceof ApiRequestError) {
    if (error.code === 'AUTH_KEYCHAIN_UNAVAILABLE') {
      return AUTH_KEYCHAIN_UNAVAILABLE_NOTICE;
    }
    if (
      error.code === 'AUTH_CREDENTIALS_MISSING' ||
      error.code === 'AUTH_CREDENTIALS_INVALID'
    ) {
      return AUTH_CREDENTIALS_MISSING_NOTICE;
    }
    if (
      error.code === 'AUTH_QR_EXPIRED' ||
      error.code === 'AUTH_LOGIN_CANCELLED' ||
      error.code === 'AUTH_NOT_LOGGED_IN' ||
      error.code === 'AUTH_SESSION_EXPIRED'
    ) {
      return COPY.fail;
    }
  }
  return COPY.fail;
}
