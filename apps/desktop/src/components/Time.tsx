/** A backend timestamp (UTC). Shown in this computer's time zone, or in UTC with `utc`; the exact value is in the tooltip. */
export function Time({ value, utc = false }: { value: string; utc?: boolean }) {
  const date = new Date(value);
  const text = Number.isNaN(date.getTime())
    ? value
    : utc
      ? `${date.toISOString().slice(0, 19).replace("T", " ")} UTC`
      : date.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "medium" });
  return (
    <time dateTime={value} title={value}>
      {text}
    </time>
  );
}
