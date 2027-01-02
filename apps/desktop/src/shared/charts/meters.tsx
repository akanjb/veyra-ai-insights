/** A few amounts side by side, each as long as its value. */
export function Meters({
  items,
  format,
  label,
}: {
  items: readonly { label: string; value: number }[];
  format: (v: number) => string;
  label: string;
}) {
  const max = Math.max(1, ...items.map((i) => i.value));
  return (
    <ul aria-label={label} className="grid min-h-50.5 content-center gap-4">
      {items.map((item) => (
        <li
          key={item.label}
          className="grid grid-cols-[104px_minmax(0,1fr)_56px] items-center gap-2.5 text-xs text-muted"
        >
          <span>{item.label}</span>
          <span aria-hidden className="h-2 overflow-hidden rounded-full bg-gray-4">
            <span
              className="block h-full min-w-0.5 rounded-full bg-(image:--brand-line)"
              style={{ width: `${String((item.value / max) * 100)}%` }}
            />
          </span>
          <b data-numeric className="text-right font-semibold text-text">
            {format(item.value)}
          </b>
        </li>
      ))}
    </ul>
  );
}
