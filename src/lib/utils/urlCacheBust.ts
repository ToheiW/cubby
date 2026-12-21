/**
 * Appends a query cache-busting parameter to a file/asset URL while preserving
 * any existing query string and `#hash` fragment. Leaves `data:` and `blob:` URLs untouched.
 */
export function appendUrlCacheBustParam(
  url: string,
  paramName: string,
  value: string | number | null | undefined
): string {
  if (
    value === null ||
    value === undefined ||
    value === '' ||
    (typeof value === 'number' && value <= 0) ||
    url.startsWith('data:') ||
    url.startsWith('blob:')
  ) {
    return url;
  }
  const hashIndex = url.indexOf('#');
  const base = hashIndex >= 0 ? url.slice(0, hashIndex) : url;
  const hash = hashIndex >= 0 ? url.slice(hashIndex) : '';
  const separator = base.includes('?') ? '&' : '?';
  const encoded = typeof value === 'number' ? String(value) : encodeURIComponent(value);
  return `${base}${separator}${paramName}=${encoded}${hash}`;
}
