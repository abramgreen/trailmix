<script lang="ts">
  import { api, isReady, type Item } from "$lib/api";
  import { countLabel, dayLabel, groupByDay } from "$lib/format";
  import { store } from "$lib/store.svelte";
  import Tile from "./Tile.svelte";

  const groups = $derived(groupByDay(store.items));

  function open(item: Item) {
    store.viewing = item.id;
    if (!isReady(item) && item.stage !== "failed") api.prioritize(item.id);
  }

  /** Dragging a selected tile drags the whole selection. */
  function dragPaths(item: Item): string[] | null {
    if (!isReady(item)) return null;
    if (store.selected.has(item.id) && store.selected.size > 1) {
      return store.items.filter((i) => store.selected.has(i.id) && isReady(i)).map((i) => i.file!);
    }
    return [item.file!];
  }
</script>

<div class="days">
  {#each groups as group (group.day)}
    <section>
      <h2>
        {dayLabel(group.day)}
        <span>{countLabel(group.items)}</span>
      </h2>
      <div class="grid">
        {#each group.items as item (item.id)}
          <Tile
            {item}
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

<style>
  .days {
    padding: 8px 32px 48px;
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
