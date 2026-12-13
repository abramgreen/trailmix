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

  /** Items from the last Save click, for the "Saved N videos" message. */
  #saveBatch: number[] = [];
  #toastTimer: ReturnType<typeof setTimeout> | undefined;
  #refreshTimer: ReturnType<typeof setTimeout> | undefined;
  /** Saved files keep their id across refreshes, so the viewer stays put. */
  #savedIds = new Map<string, number>();

  items = $derived(this.session?.items ?? []);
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
      // A new card always opens on the card.
      if (s) this.#mode = "card";
    }
    this.session = s;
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

  /** Saves the selection, or everything when nothing is selected. */
  save(ids?: number[]) {
    const targets = ids ?? (this.selected.size ? [...this.selected] : null);
    const pending = this.items.filter(
      (i) => !i.savedTo && i.stage !== "failed" && (!targets || targets.includes(i.id)),
    );
    if (!pending.length) return;
    this.#saveBatch = [...new Set([...this.#saveBatch, ...pending.map((i) => i.id)])];
    this.selected.clear();
    api.save(targets);
  }

  #checkSaveBatch() {
    if (!this.#saveBatch.length) return;
    const batch = this.#saveBatch.map((id) => this.#cardItem(id)).filter((i): i is Item => !!i);
    if (batch.some((i) => i.saveWanted)) return;
    const saved = batch.filter((i) => i.savedTo);
    this.#saveBatch = [];
    if (!saved.length) return;
    const noun = saved.every((i) => i.kind === "photo") ? "photo" : "video";
    const what = saved.length === 1 ? `1 ${noun}` : `${saved.length} ${noun}s`;
    this.showToast({
      message: `Saved ${what}`,
      action: { label: "Show Me", run: () => this.setMode("saved") },
    });
  }

  showToast(t: Toast) {
    this.toast = t;
    clearTimeout(this.#toastTimer);
    this.#toastTimer = setTimeout(() => (this.toast = null), 7000);
  }
}

export const store = new Store();
