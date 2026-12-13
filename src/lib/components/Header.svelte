<script lang="ts">
  import { api } from "$lib/api";
  import { countLabel, nounFor, rangeLabel } from "$lib/format";
  import { store } from "$lib/store.svelte";
  import Icon from "./Icon.svelte";

  let { onerase }: { onerase: () => void } = $props();

  const items = $derived(store.items);
  const present = $derived(store.session?.present ?? false);
  const finished = $derived(items.filter((i) => i.stage === "ready" || i.stage === "failed").length);
  const working = $derived(
    items.reduce((sum, i) => sum + (i.stage === "working" ? i.progress : 0), 0),
  );
  const fraction = $derived(items.length ? (finished + working) / items.length : 1);
  const unsaved = $derived(items.filter((i) => !i.savedTo && i.stage !== "failed"));
  const saving = $derived(items.filter((i) => i.saveWanted).length);
  const picked = $derived(items.filter((i) => store.selected.has(i.id)));
</script>

<header>
  <div class="top">
    <div class="title">
      <h1>{store.session?.fromFolder ? "Test Folder" : "Trail Camera Card"}</h1>
      <p>{countLabel(items)} · {rangeLabel(items)}</p>
    </div>

    <div class="actions">
      {#if picked.length}
        <button class="btn btn-quiet" onclick={() => store.selected.clear()}>Clear</button>
        <button class="btn btn-primary" onclick={() => store.save()}>
          <Icon name="save" />Save {picked.length}
          {nounFor(picked)}
        </button>
      {:else}
        <button class="btn btn-secondary" onclick={onerase} disabled={!present}>
          <Icon name="trash" />Erase Card
        </button>
        <button class="btn btn-secondary" onclick={() => api.openLibrary()}>
          <Icon name="folder" />Saved Videos
        </button>
        {#if unsaved.length}
          <button class="btn btn-primary" onclick={() => store.save()}>
            <Icon name="save" />Save All
          </button>
        {:else}
          <button class="btn btn-done" disabled><Icon name="check" stroke={3} />All Saved</button>
        {/if}
      {/if}
    </div>
  </div>

  {#if !present && finished < items.length}
    <div class="banner">
      <Icon name="unplug" />
      <strong>Card taken out.</strong> Put it back in to finish.
    </div>
  {:else if finished < items.length}
    <div class="status">
      <div class="track"><div class="fill" style:width="{fraction * 100}%"></div></div>
      <span>Getting videos ready… {finished} of {items.length}</span>
    </div>
  {:else if saving}
    <div class="status">
      <span class="spin"></span>
      <span>Saving… {saving} left</span>
    </div>
  {/if}
</header>

<style>
  header {
    position: sticky;
    top: 0;
    z-index: 10;
    padding: 20px 32px 14px;
    background: var(--bar);
    backdrop-filter: saturate(180%) blur(20px);
    border-bottom: 1px solid var(--line);
  }

  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    flex-wrap: wrap;
  }

  h1 {
    margin: 0;
    font-size: 30px;
    font-weight: 700;
    letter-spacing: -0.01em;
    line-height: 1.15;
  }

  p {
    margin: 2px 0 0;
    color: var(--muted);
    font-size: 17px;
  }

  .actions {
    display: flex;
    gap: 10px;
    align-items: center;
  }

  .status {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-top: 14px;
    font-size: 16px;
    color: var(--muted);
  }

  .track {
    flex: 0 1 320px;
    height: 8px;
    border-radius: 4px;
    background: var(--tile);
    overflow: hidden;
  }

  .fill {
    height: 100%;
    border-radius: 4px;
    background: var(--accent);
    transition: width 0.3s;
  }

  .spin {
    width: 16px;
    height: 16px;
    border-radius: 50%;
    border: 2.5px solid var(--tile);
    border-top-color: var(--accent);
    animation: spin 0.9s linear infinite;
  }

  .banner {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 14px;
    padding: 10px 14px;
    border-radius: var(--radius);
    background: var(--warn-bg);
    color: var(--warn-text);
    font-size: 17px;
  }
</style>
