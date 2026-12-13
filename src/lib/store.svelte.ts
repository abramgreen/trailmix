import { SvelteSet } from "svelte/reactivity";
import {
  api,
  onItem,
  onNotice,
  onSavedThumb,
  onSession,
  type Item,
  type SavedItem,
  type Session,
} from "./api";
import { saveBatchSummary } from "./format";

export interface Toast {
  message: string;
  action?: { label: string; run: () => void };
  tone?: "error";
}

/** What the main screen shows: the card that's in, or the Saved Videos folder. */
export type Mode = "card" | "saved";

class Store {
  session = $state<Session | null>(null);
  loaded = $state(false);
  /** Files in the Saved Videos folder, shaped like card items. */
  saved = $state<Item[]>([]);
  savedLoaded = $state(false);
  #mode = $state<Mode>("card");
  selected = new SvelteSet<number>();
  /** Item open in the viewer. */
  viewing = $state<number | null>(null);
  toast = $state<Toast | null>(null);

  /** Items from the last Save click, for the settled save toast. */
  #saveBatch: number[] = [];
  #saveRequestsInFlight = 0;
  #toastTimer: ReturnType<typeof setTimeout> | undefined;
  #refreshTimer: ReturnType<typeof setTimeout> | undefined;
  /** Saved files keep their id across refreshes, so the viewer stays put. */
  #savedIds = new Map<string, number>();

  items = $derived(this.session?.items ?? []);
  pendingSaves = $derived(this.items.filter((i) => i.saveWanted));
  #cardIndex = $derived(new Map(this.items.map((item, index) => [item.id, index])));

  /** With no card in, there's only the saved view. */
  mode = $derived<Mode>(this.session ? this.#mode : "saved");
  /** What the grid and viewer are showing right now. */
  shown = $derived(this.mode === "saved" ? this.saved : this.items);
  shownIndex = $derived(new Map(this.shown.map((item, index) => [item.id, index])));

  async init() {
    await onSession((s) => this.#setSession(s));
    await onItem((item) => this.#updateItem(item));
    await onSavedThumb((t) => {
      const item = this.saved.find((i) => i.savedTo === t.file);
      if (!item) return;
      item.thumb = t.thumb;
      item.duration = t.duration;
    });
    await onNotice((n) => {
      if (n.kind === "saveFailed") {
        this.showToast({ message: "Couldn't save. Is the disk full?", tone: "error" });
      }
    });
    this.#setSession(await api.getSession());
    await this.refreshSaved();
    this.loaded = true;
  }

  setMode(mode: Mode) {
    if (mode === this.mode) return;
    this.#mode = mode;
    this.viewing = null;
    this.selected.clear();
    if (mode === "saved") this.refreshSaved();
  }

  async refreshSaved() {
    try {
      const list = await api.listSaved();
      this.saved = list.map((s) => this.#savedItem(s));
    } catch (e) {
      api.log("error", `listSaved: ${e}`);
    }
    this.savedLoaded = true;
  }

  #savedItem(s: SavedItem): Item {
    let id = this.#savedIds.get(s.file);
    if (id === undefined) {
      id = this.#savedIds.size;
      this.#savedIds.set(s.file, id);
    }
    return {
      id,
      kind: s.kind,
      name: s.name,
      taken: s.taken,
      stage: s.playable ? "ready" : "failed",
      progress: 1,
      thumb: s.thumb,
      file: s.playable ? s.file : null,
      duration: s.duration,
      problem: s.playable ? null : "unplayable",
      savedTo: s.file,
      saveWanted: false,
    };
  }

  #setSession(s: Session | null) {
    if (s?.id !== this.session?.id) {
      this.selected.clear();
      this.viewing = null;
      this.#saveBatch = [];
      this.#saveRequestsInFlight = 0;
      // A new card always opens on the card.
      if (s) this.#mode = "card";
    } else if (s) {
      // Same session updated (e.g. partial erase removed some files): drop stale ids.
      const validIds = new Set(s.items.map((i) => i.id));
      for (const id of [...this.selected]) {
        if (!validIds.has(id)) this.selected.delete(id);
      }
      if (this.mode === "card" && this.viewing !== null && !validIds.has(this.viewing)) {
        this.viewing = null;
      }
      this.#saveBatch = this.#saveBatch.filter((id) => validIds.has(id));
    }
    this.session = s;
    this.#checkSaveBatch();
  }

  #updateItem(item: Item) {
    const index = this.#cardIndex.get(item.id);
    if (!this.session || index === undefined) return;
    const justSaved = item.savedTo && !this.session.items[index].savedTo;
    this.session.items[index] = item;
    this.#checkSaveBatch();
    if (justSaved) {
      // Saves often come in bursts; list the folder once they settle.
      clearTimeout(this.#refreshTimer);
      this.#refreshTimer = setTimeout(() => this.refreshSaved(), 800);
    }
  }

  /** An item from what's showing now. */
  item(id: number | null): Item | undefined {
    if (id === null) return undefined;
    const index = this.shownIndex.get(id);
    return index === undefined ? undefined : this.shown[index];
  }

  #cardItem(id: number): Item | undefined {
    const index = this.#cardIndex.get(id);
    return index === undefined ? undefined : this.items[index];
  }

  toggle(id: number) {
    if (this.selected.has(id)) this.selected.delete(id);
    else this.selected.add(id);
  }

  prioritize(id: number) {
    if (this.mode !== "card" || !this.session) return;
    api.prioritize(this.session.id, id);
  }

  /** Saves the selection, or everything when nothing is selected. */
  save(ids?: number[]) {
    const sid = this.session?.id;
    if (sid === undefined) return;
    const targets = ids ?? (this.selected.size ? [...this.selected] : null);
    const pending = this.items.filter(
      (i) => !i.savedTo && i.stage !== "failed" && (!targets || targets.includes(i.id)),
    );
    if (!pending.length) return;
    const pendingIds = pending.map((i) => i.id);
    for (const item of pending) {
      item.saveWanted = true;
    }
    this.#saveBatch = [...new Set([...this.#saveBatch, ...pendingIds])];
    this.selected.clear();
    this.#saveRequestsInFlight += 1;
    api
      .save(sid, targets)
      .then((updated) => {
        if (this.session?.id !== sid) return;
        const updatedById = new Map(updated.map((u) => [u.id, u]));
        for (const id of pendingIds) {
          const index = this.#cardIndex.get(id);
          if (index === undefined) continue;
          const current = this.session.items[index];
          const u = updatedById.get(id);
          if (u) {
            if (!current.savedTo && current.stage !== "failed") {
              current.saveWanted = u.saveWanted;
            }
          } else if (!current.savedTo) {
            current.saveWanted = false;
          }
        }
      })
      .catch((e) => {
        api.log("error", `save: ${e}`);
        if (this.session?.id === sid) {
          api.getSession().then((s) => this.#setSession(s)).catch(() => {});
        }
      })
      .finally(() => {
        if (this.session?.id !== sid) return;
        this.#saveRequestsInFlight = Math.max(0, this.#saveRequestsInFlight - 1);
        this.#checkSaveBatch();
      });
  }

  #checkSaveBatch() {
    if (!this.#saveBatch.length || this.#saveRequestsInFlight > 0) return;
    const batch = this.#saveBatch.map((id) => this.#cardItem(id)).filter((i): i is Item => !!i);
    if (!batch.length) {
      this.#saveBatch = [];
      return;
    }
    if (batch.some((i) => i.saveWanted)) return;
    const saved = batch.filter((i) => i.savedTo);
    const failed = batch.filter((i) => !i.savedTo && i.stage === "failed");
    this.#saveBatch = [];
    const stillOnCard = Boolean(this.session?.present && !this.session?.erased);
    const summary = saveBatchSummary(saved, failed, stillOnCard);
    if (!summary) return;
    this.showToast({
      message: summary.message,
      tone: summary.tone,
      action: summary.showSavedAction ? { label: "Show Me", run: () => this.setMode("saved") } : undefined,
    });
  }

  showToast(t: Toast) {
    this.toast = t;
    clearTimeout(this.#toastTimer);
    this.#toastTimer = setTimeout(() => (this.toast = null), 7000);
  }
}

export const store = new Store();
