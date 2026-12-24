import { useState } from "react";
import { t } from "../lib/i18n";

interface Bar {
  key: string;
  value: number;
  label: string;
  title: string;
}

/** Uma série só, em colunas finas. O valor aparece ao passar o mouse ou focar. */
export function BarChart({ bars, format }: { bars: Bar[]; format: (value: number) => string }) {
  const [active, setActive] = useState<Bar>();
  const max = Math.max(...bars.map((bar) => bar.value), 1);
  // Com muitas colunas, um rótulo a cada tantas.
  const every = Math.ceil(bars.length / 12);
  return (
    <figure className="mt-4">
      <figcaption className="text-narrow flex justify-between text-sm text-soft">
        <span aria-live="polite">{active?.title ?? " "}</span>
        <span>{t("máximo {max}", { max: format(max) })}</span>
      </figcaption>
      <div className="flex h-32 items-stretch gap-0.5 border-b border-line">
        {bars.map((bar) => (
          <button
            key={bar.key}
            type="button"
            aria-label={bar.title}
            onMouseEnter={() => setActive(bar)}
            onMouseLeave={() => setActive(undefined)}
            onFocus={() => setActive(bar)}
            onBlur={() => setActive(undefined)}
            className="flex min-w-0 flex-1 items-end justify-center hover:bg-raised"
          >
            <span
              className="w-full max-w-6 bg-accent"
              style={{ height: bar.value ? `max(2px, ${(bar.value / max) * 100}%)` : 0 }}
            />
          </button>
        ))}
      </div>
      <div aria-hidden="true" className="text-narrow flex gap-0.5 text-xs text-soft">
        {bars.map((bar, index) => (
          <span key={bar.key} className="min-w-0 flex-1 text-center whitespace-nowrap">
            {index % every === 0 ? bar.label : ""}
          </span>
        ))}
      </div>
    </figure>
  );
}
