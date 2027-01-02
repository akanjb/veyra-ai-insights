/** The activity calendar and hours-of-week cards, shared by the Overview and Activity. */
import type { AccuracyClass, CalendarDay, HourCell } from "@veyra/contracts";
import type { ReactNode } from "react";

import { CalendarHeatmap, DataTable, HeatScale, HourHeatmap, HourTable } from "../charts";
import { fmt } from "../format";
import { ChartCard } from "../ui";

/**
 * The two cards side by side where the page has room for them. The calendar gets the larger part, enough to
 * show all weeks of the year in the smallest window that puts the cards next to each other.
 */
export function TimeCardGrid({ children }: { children: ReactNode }) {
  return (
    <div className="grid gap-3.5 @min-[980px]/page:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
      {children}
    </div>
  );
}

export function CalendarCard({
  calendar,
  accuracy,
  onSelectDate,
}: {
  calendar: readonly CalendarDay[];
  accuracy: AccuracyClass | null;
  onSelectDate: (date: string) => void;
}) {
  const days = calendar.map((d) => ({ date: d.date, value: d.tokens }));
  return (
    <ChartCard
      title="Activity calendar"
      definition="Tokens per local day over the year ending on the last day of the period. Click a day to narrow the period to it."
      accuracy={accuracy}
      actions={<HeatScale />}
      chart={
        <CalendarHeatmap
          days={days}
          format={fmt.compact}
          label="Tokens per day over the last year"
          onSelectDate={onSelectDate}
        />
      }
      table={
        <DataTable
          caption="Tokens per day"
          rows={days.filter((d) => d.value > 0).reverse()}
          rowKey={(d) => d.date}
          onRowClick={(d) => {
            onSelectDate(d.date);
          }}
          columns={[
            { header: "Day", cell: (d) => fmt.day(d.date) },
            { header: "Tokens", numeric: true, cell: (d) => fmt.integer(d.value) },
          ]}
        />
      }
    />
  );
}

export function HoursCard({
  hours,
  accuracy,
}: {
  hours: readonly HourCell[];
  accuracy: AccuracyClass | null;
}) {
  const cells = hours.map((h) => ({ weekday: h.weekday, hour: h.hour, value: h.tokens }));
  return (
    <ChartCard
      title="Hours of the week"
      definition="Tokens by local weekday and hour over the selected period."
      accuracy={accuracy}
      chart={<HourHeatmap cells={cells} format={fmt.compact} label="Tokens by weekday and hour" />}
      table={<HourTable cells={cells} format={fmt.integer} caption="Tokens by weekday and hour" />}
    />
  );
}
