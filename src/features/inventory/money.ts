export function parseMinorUnits(value: string): number | null {
  const normalized = value.trim();
  if (normalized.length > 19 || !/^\d+(?:\.\d{1,2})?$/.test(normalized)) return null;

  const [whole, fraction = ''] = normalized.split('.');
  const minor = BigInt(whole) * 100n + BigInt(fraction.padEnd(2, '0'));
  return minor <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(minor) : null;
}

export function formatMinorUnits(value: number): string {
  if (!Number.isSafeInteger(value) || value < 0) throw new RangeError('Minor units must be a non-negative safe integer');
  const minor = BigInt(value);
  return `${minor / 100n}.${(minor % 100n).toString().padStart(2, '0')}`;
}

export function formatCurrencyMinorUnits(value: number, locale: string, currency: string): string {
  if (!Number.isSafeInteger(value) || value < 0) throw new RangeError('Minor units must be a non-negative safe integer');
  const minor = BigInt(value);
  const fraction = (minor % 100n).toString().padStart(2, '0');
  const formatter = new Intl.NumberFormat(locale, {
    style: 'currency',
    currency,
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  });
  return formatter.formatToParts(minor / 100n)
    .map(part => part.type === 'fraction' ? fraction : part.value)
    .join('');
}
