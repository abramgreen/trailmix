import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Stage = "found" | "checking" | "waiting" | "working" | "ready" | "failed";
/** `unplayable`: a saved file the window can't play (e.g. a saved original). */
export type Problem = "damaged" | "empty" | "failed" | "unplayable";

export interface Item {
  id: number;
  kind: "video" | "photo";
  name: string;
  /** Recording time, ms since epoch. */
  taken: number;
  stage: Stage;
  progress: number;
  thumb: string | null;
  /** Playable file on disk, once ready. */
  file: string | null;
  duration: number | null;
  problem: Problem | null;
  savedTo: string | null;
  /** Save requested but not finished yet. */
  saveWanted: boolean;
}

export interface Session {
  id: number;
  /** False while the card is taken out. */
  present: boolean;
  erased: boolean;
  fromFolder: boolean;
  libraryName: string;
  items: Item[];
}

export type Notice = { kind: "saveFailed" };

export interface CloseRequest {
  quit: boolean;
}

/** A file in the Saved Videos folder. */
export interface SavedItem {
  kind: "video" | "photo";
  name: string;
  taken: number;
  file: string;
  thumb: string | null;
  duration: number | null;
  playable: boolean;
}

export interface SavedThumb {
  file: string;
  thumb: string | null;
  duration: number | null;
}

export const api = {
  getSession: () => invoke<Session | null>("get_session"),
  prioritize: (sessionId: number, id: number) => invoke<void>("prioritize", { sessionId, id }),
  save: (sessionId: number, ids: number[] | null) => invoke<Item[]>("save", { sessionId, ids }),
  saveOriginal: (sessionId: number, id: number) => invoke<void>("save_original", { sessionId, id }),
  eraseCard: (sessionId: number, forceCancelSaves: boolean) =>
    invoke<void>("erase_card", { sessionId, forceCancelSaves }),
  confirmClose: (quit: boolean) => invoke<void>("confirm_close", { quit }),
  openLibrary: () => invoke<void>("open_library"),
  listSaved: () => invoke<SavedItem[]>("list_saved"),
  showFile: (path: string) => invoke<void>("show_file", { path }),
  dragFiles: (paths: string[]) => invoke<boolean>("drag_files", { paths }),
  openTestFolder: () => invoke<void>("open_test_folder"),
  log: (level: "info" | "warn" | "error", message: string) =>
    invoke<void>("log_from_window", { level, message }).catch(() => {}),
};

export function onSession(cb: (s: Session | null) => void): Promise<UnlistenFn> {
  return listen<Session | null>("session", (e) => cb(e.payload));
}

export function onItem(cb: (i: Item) => void): Promise<UnlistenFn> {
  return listen<Item>("item", (e) => cb(e.payload));
}

export function onNotice(cb: (n: Notice) => void): Promise<UnlistenFn> {
  return listen<Notice>("notice", (e) => cb(e.payload));
}

export function onCloseRequested(cb: (req: CloseRequest) => void): Promise<UnlistenFn> {
  return listen<CloseRequest>("close-requested", (e) => cb(e.payload));
}

export function onSavedThumb(cb: (t: SavedThumb) => void): Promise<UnlistenFn> {
  return listen<SavedThumb>("savedThumb", (e) => cb(e.payload));
}

/** URL for a file on disk, served by the app's `media://` protocol (supports seeking). */
export const src = (path: string | null) => (path ? convertFileSrc(path, "media") : undefined);

export const isReady = (i: Item) => i.stage === "ready" && !!i.file;
