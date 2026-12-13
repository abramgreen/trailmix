<script lang="ts">
  import { api, isReady, type Item } from "$lib/api";
  import { countLabel, dayLabel, groupByDay } from "$lib/format";
  import { store } from "$lib/store.svelte";
  import Tile from "./Tile.svelte";
  import { ms } from "$lib/motion";
  import { fade } from "svelte/transition";

  const groups = $derived(groupByDay(store.shown));
  /** Position of each group's first tile, for the cascade when tiles appear. */
  const starts = $derived(
    groups.reduce<number[]>((acc, g, i) => [...acc, i ? acc[i - 1] + groups[i - 1].items.length : 0], []),
  );

  function open(item: Item) {
    store.viewing = item.id;
    if (!isReady(item) && item.stage !== "failed") api.prioritize(item.id);
  }

  /** Dragging a selected tile drags the whole selection. */
  function dragPaths(item: Item): string[] | null {
    if (!isReady(item)) return null;
    if (store.selected.has(item.id) && store.selected.size > 1) {
      return store.shown.filter((i) => store.selected.has(i.id) && isReady(i)).map((i) => i.file!);
    }
    return [item.file!];
  }
</script>

{#key store.mode}
<div class="days" in:fade={{ duration: ms(220) }}>
  {#if !groups.length && store.mode === "saved" && store.savedLoaded}
    <p class="none">Nothing Saved Yet</p>
  {/if}
  {#each groups as group, g (group.day)}
    <section>
      <h2>
        {dayLabel(group.day)}
        <span>{countLabel(group.items)}</span>
      </h2>
      <div class="grid">
        {#each group.items as item, i (item.id)}
          <Tile
            {item}
            order={starts[g] + i}
            showSaved={store.mode === "card"}
            selected={store.selected.has(item.id)}
            onopen={() => open(item)}
            ontoggle={() => store.toggle(item.id)}
            dragPaths={() => dragPaths(item)}
          />
        {/each}
      </div>
    </section>
  {/each}
</div>
{/key}

<style>
  .days {
    padding: 8px 32px 48px;
  }

  .none {
    margin: 18vh 0 0;
    text-align: center;
    font-size: 24px;
    font-weight: 600;
    color: var(--muted);
  }

  section {
    margin-top: 22px;
  }

  h2 {
    display: flex;
    align-items: baseline;
    gap: 12px;
    margin: 0 0 12px;
    font-size: 22px;
    font-weight: 700;
  }

  h2 span {
    font-size: 16px;
    font-weight: 400;
    color: var(--muted);
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(250px, 1fr));
    gap: 8px;
  }
</style>
