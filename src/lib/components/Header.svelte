<script lang="ts">
  import { api } from "$lib/api";
  import { countLabel, nounFor, rangeLabel } from "$lib/format";
  import { store } from "$lib/store.svelte";
  import { ms } from "$lib/motion";
  import { fade, slide } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import ModeSwitch from "./ModeSwitch.svelte";

  let { onerase }: { onerase: () => void } = $props();

  const saved = $derived(store.mode === "saved");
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
    {#key saved}
      <div class="title" in:fade={{ duration: ms(220) }}>
        {#if saved}
          <h1>Saved Videos</h1>
          {#if store.saved.length}<p>{countLabel(store.saved)} · {rangeLabel(store.saved)}</p>{/if}
        {:else}
          <h1>{store.session?.fromFolder ? "Test Folder" : "Trail Camera Card"}</h1>
          <p>{countLabel(items)} · {rangeLabel(items)}</p>
        {/if}
      </div>
    {/key}

    {#if store.session}
      <div class="switch"><ModeSwitch /></div>
    {/if}

    {#key `${saved}-${picked.length > 0}`}
    <div class="actions" in:fade={{ duration: ms(180) }}>
      {#if saved}
        {#if import.meta.env.DEV && !store.session}
          <button class="btn btn-quiet" onclick={() => api.openTestFolder()}>Open Test Folder</button>
        {/if}
        <button class="btn btn-secondary" onclick={() => api.openLibrary()}>
          <Icon name="folder" />Open Folder
        </button>
      {:else if picked.length}
        <button class="btn btn-quiet" onclick={() => store.selected.clear()}>Clear</button>
        <button class="btn btn-primary" onclick={() => store.save()}>
          <Icon name="save" />Save {picked.length}
          {nounFor(picked)}
        </button>
      {:else}
        <button class="btn btn-secondary" onclick={onerase} disabled={!present}>
          <Icon name="trash" />Erase Card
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
    {/key}
  </div>

  {#if saved}
    <!-- card progress stays on the card view -->
  {:else if !present && finished < items.length}
    <div class="banner" transition:slide={{ duration: ms(250) }}>
      <Icon name="unplug" />
      <strong>Card taken out.</strong> Put it back in to finish.
    </div>
  {:else if finished < items.length}
    <div class="status" transition:slide={{ duration: ms(250) }}>
      <div class="track"><div class="fill" style:width="{fraction * 100}%"></div></div>
      <span>Getting videos ready… {finished} of {items.length}</span>
    </div>
  {:else if saving}
    <div class="status" transition:slide={{ duration: ms(250) }}>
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
    border-bottom: 1px solid transparent;
    /* Edge and shadow fade in as the page scrolls under the header. */
    animation: lift linear both;
    animation-timeline: scroll(nearest);
    animation-range: 0 48px;
  }

  @keyframes lift {
    to {
      border-bottom-color: var(--line);
      box-shadow: 0 6px 20px rgba(0, 0, 0, 0.08);
    }
  }

  .top {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    grid-template-areas: "title switch actions";
    align-items: center;
    gap: 16px 24px;
  }

  .title {
    grid-area: title;
    min-width: 0;
  }

  .switch {
    grid-area: switch;
  }

  /* Not enough room for all three side by side: switch goes on top. */
  @media (max-width: 1080px) {
    .top {
      grid-template-columns: 1fr auto;
      grid-template-areas: "switch switch" "title actions";
    }

    .switch {
      justify-self: start;
    }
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
    grid-area: actions;
    justify-self: end;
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
    position: relative;
    height: 100%;
    border-radius: 4px;
    background: var(--accent);
    overflow: hidden;
    transition: width 0.6s var(--ease-out);
  }

  /* A soft sheen so it reads as busy even between steps. */
  .fill::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent, rgba(255, 255, 255, 0.45), transparent);
    translate: -100% 0;
    animation: sheen 1.6s ease-in-out infinite;
  }

  @keyframes sheen {
    to {
      translate: 100% 0;
    }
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
