'use client';

import { useEffect } from 'react';
import { useAppStore } from '@/store/app';
import { COPY } from './copy';
import { OfficialQrBlock } from './OfficialQrBlock';
import { useOfficialLogin } from './useOfficialLogin';

export function StartupScreen() {
  const enterQuietRoomFromSession = useAppStore((s) => s.enterQuietRoomFromSession);
  const enterAfterHoursBypass = useAppStore((s) => s.enterAfterHoursBypass);
  const setStartupFlowActive = useAppStore((s) => s.setStartupFlowActive);
  const flow = useOfficialLogin();

  useEffect(() => {
    const root = document.documentElement;
    const previous = root.getAttribute('data-theme');
    root.setAttribute('data-theme', 'ivory');
    return () => {
      if (previous) root.setAttribute('data-theme', previous);
    };
  }, []);

  useEffect(() => {
    const active =
      flow.phase === 'qr' || flow.phase === 'page' || flow.phase === 'success';
    setStartupFlowActive(active);
  }, [flow.phase, setStartupFlowActive]);

  useEffect(() => () => setStartupFlowActive(false), [setStartupFlowActive]);

  const showLede = flow.phase === 'idle' || flow.phase === 'failed' || flow.phase === 'success';
  const showLoginButton = flow.phase === 'idle' || flow.phase === 'failed';
  const showBypass = flow.phase === 'idle' || flow.phase === 'failed';
  const authorizing = flow.phase === 'qr' || flow.phase === 'page';

  return (
    <section
      className="startup-screen"
      data-shell="startup"
      data-startup-state={flow.phase}
    >
      <div className="startup-grain" aria-hidden="true" />
      <div className="startup-col">
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img
          className="startup-mark"
          src="/logo/mark-ivory.svg"
          alt="Aloud 标志"
          width={96}
          height={96}
        />
        <div className="startup-wordmark">Aloud</div>
        {showLede ? (
          <p className="startup-lede">
            {flow.phase === 'success' ? COPY.ledeReady : COPY.ledeDefault}
          </p>
        ) : null}
        {showLoginButton ? (
          <button
            type="button"
            className="startup-cta"
            onClick={() => void flow.start()}
          >
            {COPY.ctaLogin}
          </button>
        ) : null}
        {flow.phase === 'success' ? (
          <button
            type="button"
            className="startup-cta"
            onClick={() => enterQuietRoomFromSession()}
          >
            {COPY.ctaEnter}
          </button>
        ) : null}
        {flow.phase === 'failed' && flow.detail ? (
          <p className="startup-fail" role="status">
            {flow.detail}
          </p>
        ) : null}
        {showBypass ? (
          <button
            type="button"
            className="startup-bypass"
            onClick={() => enterAfterHoursBypass()}
          >
            {COPY.bypass}
          </button>
        ) : null}
        {authorizing && flow.qrDataUrl ? (
          <OfficialQrBlock
            className="startup-qr"
            qrDataUrl={flow.qrDataUrl}
            caption={flow.phase === 'page' ? COPY.qrPage : COPY.qrScan}
            loginUrl={flow.loginUrl}
            onOpen={flow.openPage}
            onImageError={flow.noteQrBroken}
          />
        ) : null}
      </div>
    </section>
  );
}
