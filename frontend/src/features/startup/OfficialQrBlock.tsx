'use client';

import { COPY } from './copy';

export function OfficialQrBlock({
  qrDataUrl,
  caption,
  loginUrl,
  align = 'center',
  className = '',
  onOpen,
  onImageError,
}: {
  qrDataUrl: string;
  caption: string;
  loginUrl: string | null;
  align?: 'center' | 'start';
  className?: string;
  onOpen: () => void;
  onImageError: () => void;
}) {
  return (
    <div
      className={`official-qr ${align === 'start' ? 'is-start' : ''} ${className}`.trim()}
    >
      <div className="official-qr-frame">
        {/* Data URL from /v1/auth/login/start — not a bundled placeholder. */}
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img
          src={qrDataUrl}
          alt="官方登录二维码"
          draggable={false}
          referrerPolicy="no-referrer"
          onError={onImageError}
        />
      </div>
      <p className="official-qr-caption">{caption}</p>
      {loginUrl ? (
        <button type="button" className="official-qr-open" onClick={onOpen}>
          {COPY.openPage}
        </button>
      ) : null}
    </div>
  );
}
