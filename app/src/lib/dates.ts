// Release dates as precisely as they're known ("year"
// shows the release date, to the closest date given): "2024", "2024-05" or
// "2024-05-16", shown year first as "2024", "2024, May"
// or "2024, May 16".

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

type When = string | number | Date;

/** A moment's day, shown the way release dates are: "2024, May 16", in local
 *  time. Blank for anything that isn't a date. Every full date uses this. */
export function formatDate(when: When): string {
  const d = new Date(when);
  if (Number.isNaN(d.getTime())) return "";
  return `${d.getFullYear()}, ${MONTHS[d.getMonth()]} ${d.getDate()}`;
}

/** The same with the time of day: "2024, May 16, 3:04 PM". */
export function formatDateTime(when: When): string {
  const d = new Date(when);
  if (Number.isNaN(d.getTime())) return "";
  return `${formatDate(d)}, ${d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}`;
}

/** A release date for a list cell. Anything not in those shapes is blank. */
export function formatRelease(s: string | number | null | undefined): string {
  if (s == null) return "";
  const m = /^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?$/.exec(String(s).trim());
  if (!m) return "";
  const [, y, mo, d] = m;
  if (!mo) return y;
  const month = MONTHS[Number(mo) - 1];
  if (!month) return y;
  return d ? `${y}, ${month} ${Number(d)}` : `${y}, ${month}`;
}
