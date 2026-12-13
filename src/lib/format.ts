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

type MediaItem = Pick<Item, "kind">;

/** "17 videos, 3 photos" */
export function countLabel(items: MediaItem[]): string {
  const videos = items.filter((i) => i.kind === "video").length;
  const photos = items.length - videos;
  const parts = [];
  if (videos || !photos) parts.push(plural(videos, "video"));
  if (photos) parts.push(plural(photos, "photo"));
  return parts.join(", ");
}

/** Natural prose count: "1 photo", "2 videos", or "2 videos and 1 photo". */
export function mediaPhrase(items: MediaItem[]): string {
  const videos = items.filter((i) => i.kind === "video").length;
  const photos = items.length - videos;
  if (videos && photos) return `${plural(videos, "video")} and ${plural(photos, "photo")}`;
  if (photos) return plural(photos, "photo");
  if (videos) return plural(videos, "video");
  return "0 files";
}

/** Noun for a set of items: "Video"/"Videos", "Photo"/"Photos", or "Files" when mixed. */
export function nounFor(items: MediaItem[]): string {
  if (!items.length) return "";
  if (items.every((i) => i.kind === "video")) return items.length === 1 ? "Video" : "Videos";
  if (items.every((i) => i.kind === "photo")) return items.length === 1 ? "Photo" : "Photos";
  return items.length === 1 ? "File" : "Files";
}

/** Back button label in the viewer: "All Videos", "All Photos", or "All Files". */
export function allBackLabel(items: MediaItem[]): string {
  if (!items.length) return "All Files";
  if (items.every((i) => i.kind === "video")) return "All Videos";
  if (items.every((i) => i.kind === "photo")) return "All Photos";
  return "All Files";
}

/** Heading for the saved library view. */
export function savedHeading(items: MediaItem[]): string {
  if (!items.length) return "Saved Videos";
  const hasVideo = items.some((i) => i.kind === "video");
  const hasPhoto = items.some((i) => i.kind === "photo");
  if (hasPhoto && hasVideo) return "Saved Photos & Videos";
  if (hasPhoto) return "Saved Photos";
  return "Saved Videos";
}

/** Progress wording while preparing card items. */
export function gettingReadyLabel(items: MediaItem[]): string {
  if (!items.length) return "Getting files ready…";
  if (items.every((i) => i.kind === "video")) {
    return items.length === 1 ? "Getting video ready…" : "Getting videos ready…";
  }
  if (items.every((i) => i.kind === "photo")) {
    return items.length === 1 ? "Getting photo ready…" : "Getting photos ready…";
  }
  return "Getting photos and videos ready…";
}

/** Plain-language notice for failed card items, reassuring when originals remain on the card. */
export function failedCardNotice(failedItems: MediaItem[], stillOnCard: boolean): string {
  if (!failedItems.length) return "";
  const head = `${mediaPhrase(failedItems)} couldn’t be opened.`;
  if (!stillOnCard) return head;
  const tail = failedItems.length === 1 ? "It’s still on your card." : "They’re still on your card.";
  return `${head} ${tail}`;
}

/** Warning for unsaved items before erasing a card. */
export function unsavedEraseWarning(unsavedItems: MediaItem[]): { lead: string; tail: string } {
  const one = unsavedItems.length === 1;
  return {
    lead: `${mediaPhrase(unsavedItems)} ${one ? "isn’t" : "aren’t"} saved.`,
    tail: `${one ? "It’ll" : "They’ll"} be gone for good.`,
  };
}

/** Warning when saves (including queued conversions or original saves) are still running. */
export function pendingSaveNotice(pendingItems: MediaItem[]): string {
  if (!pendingItems.length) return "Saving is still in progress.";
  const one = pendingItems.length === 1;
  return `${mediaPhrase(pendingItems)} ${one ? "is" : "are"} still being saved.`;
}

/** Partial-erase notice listing remaining items still on the card. */
export function remainingOnCardNotice(remainingItems: MediaItem[]): string {
  if (!remainingItems.length) return "Some files are still on the card.";
  const one = remainingItems.length === 1;
  return `${mediaPhrase(remainingItems)} ${one ? "is" : "are"} still on the card.`;
}

/** Summary toast when a Save / Save All batch settles. */
export function saveBatchSummary(
  saved: MediaItem[],
  failed: MediaItem[],
  stillOnCard: boolean,
): { message: string; tone?: "error"; showSavedAction: boolean } | null {
  if (saved.length && !failed.length) {
    return { message: `Saved ${mediaPhrase(saved)}`, showSavedAction: true };
  }
  if (saved.length && failed.length) {
    return {
      message: `Saved ${mediaPhrase(saved)}. ${failedCardNotice(failed, stillOnCard)}`,
      showSavedAction: true,
    };
  }
  if (failed.length) {
    return {
      message: failedCardNotice(failed, stillOnCard),
      tone: "error",
      showSavedAction: false,
    };
  }
  return null;
}

export const problemShort: Record<Problem, string> = {
  damaged: "Damaged",
  empty: "Empty",
  failed: "Couldn't Open",
  unplayable: "Open in Folder",
};

export function problemInfoFor(problem: Problem, kind: Item["kind"]): { title: string; hint: string } {
  const noun = kind === "photo" ? "Photo" : "Video";
  switch (problem) {
    case "damaged":
      return { title: `This ${noun} Is Damaged`, hint: "The camera may have lost power." };
    case "empty":
      return { title: `This ${noun} Is Empty`, hint: "The camera recorded nothing." };
    case "failed":
      return { title: `Couldn't Open This ${noun}`, hint: "" };
    case "unplayable":
      return { title: "Can't Play This Here", hint: "" };
  }
}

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
