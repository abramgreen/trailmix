<script lang="ts">
  import { store, type Mode } from "$lib/store.svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  const options: { mode: Mode; label: string; icon: IconName }[] = [
    { mode: "card", label: "This Card", icon: "card" },
    { mode: "saved", label: "Saved Videos", icon: "folder" },
  ];
</script>

<div class="switch" role="tablist">
  {#each options as o (o.mode)}
    <button
      role="tab"
      aria-selected={store.mode === o.mode}
      class:on={store.mode === o.mode}
      onclick={() => store.setMode(o.mode)}
    >
      <Icon name={o.icon} />{o.label}
    </button>
  {/each}
</div>

<style>
  .switch {
    display: flex;
    gap: 2px;
    padding: 3px;
    border-radius: 12px;
    background: var(--tile);
  }

  button {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 42px;
    padding: 0 18px;
    border-radius: 9px;
    font-size: 17px;
    font-weight: 600;
    color: var(--muted);
    transition: background 0.12s, color 0.12s;
  }

  button:hover:not(.on) {
    color: var(--text);
  }

  .on {
    background: #fff;
    color: var(--text);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.15);
  }

  @media (prefers-color-scheme: dark) {
    .on {
      background: #5a5a5e;
    }
  }
</style>
