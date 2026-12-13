import type { Item, Problem } from "./api";

const startOfDay = (t: number) => {
  const d = new Date(t);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
};

/** "Today", "Yesterday", "Wednesday, December 10" (year only if not this year). */
export function dayLabel(dayStart: number): string {
  const today = startOfDay(Date.now());
  if (dayStart === today) return "Today";
  if (dayStart === today - 86_400_000) return "Yesterday";
  const d = new Date(dayStart);
  const sameYear = d.getFullYear() === new Date().getFullYear();
  return d.toLocaleDateString(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
    year: sameYear ? undefined : "numeric",
  });
}

export function timeLabel(t: number): string {
  return new Date(t).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

export function fullDateLabel(t: number): string {
  return `${dayLabel(startOfDay(t))} at ${timeLabel(t)}`;
}

/** "Dec 6 – 11" or "Nov 29 – Dec 3". */
export function rangeLabel(items: Item[]): string {
  if (!items.length) return "";
  const times = items.map((i) => i.taken);
  const a = new Date(Math.min(...times));
  const b = new Date(Math.max(...times));
  const md = (d: Date) => d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  if (startOfDay(a.getTime()) === startOfDay(b.getTime())) return md(a);
  if (a.getMonth() === b.getMonth() && a.getFullYear() === b.getFullYear()) {
    return `${md(a)} – ${b.getDate()}`;
  }
  return `${md(a)} – ${md(b)}`;
}

/** Player clock: "0:00", "1:05". Rounds down, unlike durationLabel. */
export function clock(seconds: number): string {
  const s = Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export function durationLabel(seconds: number | null): string {
  if (seconds == null) return "";
  const s = Math.max(1, Math.round(seconds));
  const m = Math.floor(s / 60);
  return `${m}:${String(s % 60).padStart(2, "0")}`;
}

export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** "17 videos, 3 photos" */
export function countLabel(items: Item[]): string {
  const videos = items.filter((i) => i.kind === "video").length;
  const photos = items.length - videos;
  const parts = [];
  if (videos || !photos) parts.push(plural(videos, "video"));
  if (photos) parts.push(plural(photos, "photo"));
  return parts.join(", ");
}

/** Noun for a set of items: "Videos", "Photos", or "" when mixed. */
export function nounFor(items: Item[]): string {
  if (items.every((i) => i.kind === "video")) return items.length === 1 ? "Video" : "Videos";
  if (items.every((i) => i.kind === "photo")) return items.length === 1 ? "Photo" : "Photos";
  return "";
}

export const problemShort: Record<Problem, string> = {
  damaged: "Damaged",
  empty: "Empty",
  failed: "Couldn't Open",
  unplayable: "Open in Folder",
};

export const problemInfo: Record<Problem, { title: string; hint: string }> = {
  damaged: { title: "This Video Is Damaged", hint: "The camera may have lost power." },
  empty: { title: "This Video Is Empty", hint: "The camera recorded nothing." },
  failed: { title: "Couldn't Open This Video", hint: "" },
  unplayable: { title: "Can't Play This Here", hint: "" },
};

export interface DayGroup {
  day: number;
  items: Item[];
}

export function groupByDay(items: Item[]): DayGroup[] {
  const groups: DayGroup[] = [];
  for (const item of items) {
    const day = startOfDay(item.taken);
    const last = groups[groups.length - 1];
    if (last && last.day === day) last.items.push(item);
    else groups.push({ day, items: [item] });
  }
  return groups;
}
