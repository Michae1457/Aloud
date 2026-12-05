/** True when `src` is an official login image payload, never a local placeholder. */
export function isOfficialQrSource(src: string | null | undefined): src is string {
  if (!src) return false;
  const value = src.trim();
  if (!value || value.includes('qr-placeholder')) return false;
  if (value.startsWith('data:image/')) return true;
  return isOfficialHttpUrl(value);
}

/** http(s) only. Official authorization links come from the login contract. */
export function isOfficialHttpUrl(src: string | null | undefined): src is string {
  if (!src) return false;
  try {
    const url = new URL(src.trim());
    return url.protocol === 'https:' || url.protocol === 'http:';
  } catch {
    return false;
  }
}
