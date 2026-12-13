import { SvelteSet } from "svelte/reactivity";
import { api, onItem, onNotice, onSession, type Item, type Session } from "./api";

export interface Toast {
  message: string;
  action?: { label: string; run: () => void };
  tone?: "error";
}

class Store {
  session = $state<Session | null>(null);
  loaded = $state(false);
  selected = new SvelteSet<number>();
  /** Item open in the viewer. */
  viewing = $state<number | null>(null);
  toast = $state<Toast | null>(null);

  /** Items from the last Save click, for the "Saved N videos" message. */
  #saveBatch: number[] = [];
  #toastTimer: ReturnType<typeof setTimeout> | undefined;

  items = $derived(this.session?.items ?? []);
  byId = $derived(new Map(this.items.map((item, index) => [item.id, index])));

  async init() {
    await onSession((s) => this.#setSession(s));
    await onItem((item) => this.#updateItem(item));
    await onNotice((n) => {
      if (n.kind === "saveFailed") {
        this.showToast({ message: "Couldn't save. Is the disk full?", tone: "error" });
      }
    });
    this.#setSession(await api.getSession());
    this.loaded = true;
  }

  #setSession(s: Session | null) {
    if (s?.id !== this.session?.id) {
      this.selected.clear();
      this.viewing = null;
      this.#saveBatch = [];
    }
    this.session = s;
  }

  #updateItem(item: Item) {
    const index = this.byId.get(item.id);
    if (!this.session || index === undefined) return;
    this.session.items[index] = item;
    this.#checkSaveBatch();
  }

  item(id: number | null): Item | undefined {
    if (id === null) return undefined;
    const index = this.byId.get(id);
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
    const batch = this.#saveBatch.map((id) => this.item(id)).filter((i): i is Item => !!i);
    if (batch.some((i) => i.saveWanted)) return;
    const saved = batch.filter((i) => i.savedTo);
    this.#saveBatch = [];
    if (!saved.length) return;
    const noun = saved.every((i) => i.kind === "photo") ? "photo" : "video";
    const what = saved.length === 1 ? `1 ${noun}` : `${saved.length} ${noun}s`;
    this.showToast({
      message: `Saved ${what} to ${this.session?.libraryName ?? "your Videos folder"}`,
      action: {
        label: "Show Me",
        run: () => (saved.length === 1 ? api.showFile(saved[0].savedTo!) : api.openLibrary()),
      },
    });
  }

  showToast(t: Toast) {
    this.toast = t;
    clearTimeout(this.#toastTimer);
    this.#toastTimer = setTimeout(() => (this.toast = null), 7000);
  }
}

export const store = new Store();
