interface VuMeterProps {
  /** Peak level in dBFS, clamped to the visible floor of -60 dBFS. */
  level: number;
  label: string;
}

export function VuMeter({ level, label }: VuMeterProps) {
  const dbfs = Math.max(-60, Math.min(0, level));
  const fillPercent = Math.max(0, Math.min(100, 100 * 10 ** (dbfs / 20)));
  const color = dbfs > -1 ? "#ef4444" : dbfs > -6 ? "#eab308" : "#22c55e";

  return (
    <div className="space-y-2">
      <div className="flex justify-between text-sm">
        <span className="text-gray-400">{label}</span>
        <span className="text-gray-300">{dbfs <= -60 ? "−∞" : `${dbfs.toFixed(1)} dBFS`}</span>
      </div>
      <div
        role="meter"
        aria-label={`${label} peak level`}
        aria-valuemin={-60}
        aria-valuemax={0}
        aria-valuenow={dbfs}
        className="relative h-3 overflow-hidden rounded-full bg-gray-700"
      >
        <div
          className="absolute inset-y-0 left-0 transition-[width] duration-100 ease-linear"
          style={{ width: `${fillPercent}%`, backgroundColor: color }}
        />
      </div>
    </div>
  );
}
