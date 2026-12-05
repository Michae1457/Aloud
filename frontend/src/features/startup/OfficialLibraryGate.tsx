'use client';

import { useAppStore } from '@/store/app';
import { COPY } from './copy';
import { OfficialQrBlock } from './OfficialQrBlock';
import { useOfficialLogin } from './useOfficialLogin';

/**
 * In-surface official login. Stays on the current surface — no startup 「进入」 step,
 * no modal, and no second full-screen gate.
 */
export function OfficialLibraryGate() {
  const completeInShellLogin = useAppStore((s) => s.completeInShellLogin);
  const flow = useOfficialLogin({ onSuccess: completeInShellLogin });
  const authorizing = flow.phase === 'qr' || flow.phase === 'page';

  if (flow.phase === 'success') return null;

  return (
    <div className="library-gate" data-login-phase={flow.phase}>
      {authorizing && flow.qrDataUrl ? (
        <OfficialQrBlock
          align="start"
          qrDataUrl={flow.qrDataUrl}
          caption={flow.phase === 'page' ? COPY.qrPage : COPY.qrScan}
          loginUrl={flow.loginUrl}
          onOpen={flow.openPage}
          onImageError={flow.noteQrBroken}
        />
      ) : (
        <>
          <p>{COPY.inApp}</p>
          <button
            type="button"
            className="library-gate-btn"
            onClick={() => void flow.start()}
          >
            {COPY.ctaLogin}
          </button>
          {flow.phase === 'failed' && flow.detail ? (
            <p className="library-gate-fail" role="status">
              {flow.detail}
            </p>
          ) : null}
        </>
      )}
    </div>
  );
}
