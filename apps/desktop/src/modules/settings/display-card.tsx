import { fmt, numberFormat, type NumberFormat } from "@/shared/format";
import { Card, Segmented, chartCardStyle, type ChartCardStyle } from "@/shared/ui";

const NUMBER_FORMATS: readonly { value: NumberFormat; label: string }[] = [
  { value: "system", label: "System" },
  { value: "international", label: "International" },
  { value: "indian", label: "Indian" },
];

const CHART_CARDS: readonly { value: ChartCardStyle; label: string }[] = [
  { value: "logo", label: "Dark, as the logo" },
  { value: "white", label: "White" },
];

const EXAMPLE = 16_000_000;

/** How the dashboard writes numbers, with an example of the current choice, and how it looks. */
export function DisplayCard() {
  const format = numberFormat.use();
  return (
    <Card
      title="Display"
      definition="International numbers read 1,000,000, million and billion. Indian numbers read 10,00,000, lakh (L) and crore (Cr). System follows the region of your computer."
    >
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
        <span>Number format</span>
        <Segmented
          label="Number format"
          value={format}
          options={NUMBER_FORMATS}
          onChange={numberFormat.set}
        />
        <span className="text-muted" data-numeric>
          {fmt.integer(EXAMPLE)} is shortened to {fmt.compact(EXAMPLE)}
        </span>
      </div>
      <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
        <span>Chart card</span>
        <Segmented
          label="Chart card"
          value={chartCardStyle.use()}
          options={CHART_CARDS}
          onChange={chartCardStyle.set}
        />
        <span className="text-muted">The large daily chart; always dark in the dark theme</span>
      </div>
    </Card>
  );
}
