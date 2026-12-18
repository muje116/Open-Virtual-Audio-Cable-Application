import { describe, expect, it } from "vitest";
import { dbfsToMeterPercent, METER_FLOOR_DBFS, peakToDbfs } from "./audioMetrics";

describe("audio level display conversions", () => {
  it("converts linear peaks to dBFS", () => {
    expect(peakToDbfs(1)).toBe(0);
    expect(peakToDbfs(0.5)).toBeCloseTo(-6.0206, 3);
  });

  it("treats silence and non-finite peaks as the meter floor", () => {
    expect(peakToDbfs(0)).toBe(METER_FLOOR_DBFS);
    expect(peakToDbfs(-1)).toBe(METER_FLOOR_DBFS);
    expect(peakToDbfs(Number.NaN)).toBe(METER_FLOOR_DBFS);
    expect(peakToDbfs(Number.POSITIVE_INFINITY)).toBe(METER_FLOOR_DBFS);
  });

  it("maps dBFS to linear meter width and clamps over-range peaks", () => {
    expect(dbfsToMeterPercent(0)).toBe(100);
    expect(dbfsToMeterPercent(-6.0206)).toBeCloseTo(50, 1);
    expect(dbfsToMeterPercent(6)).toBe(100);
    expect(dbfsToMeterPercent(Number.NaN)).toBe(0);
  });
});
