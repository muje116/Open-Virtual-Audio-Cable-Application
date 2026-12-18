export const METER_FLOOR_DBFS = -60;

/** Convert a finite peak amplitude in linear PCM to dBFS, with a visible silence floor. */
export function peakToDbfs(peak: number): number {
  if (!Number.isFinite(peak) || peak <= 0) return METER_FLOOR_DBFS;
  return Math.max(METER_FLOOR_DBFS, 20 * Math.log10(peak));
}

/** Convert dBFS to a linear amplitude width for the meter display. */
export function dbfsToMeterPercent(dbfs: number): number {
  if (!Number.isFinite(dbfs)) return 0;
  return Math.max(0, Math.min(100, 100 * 10 ** (Math.max(METER_FLOOR_DBFS, dbfs) / 20)));
}
