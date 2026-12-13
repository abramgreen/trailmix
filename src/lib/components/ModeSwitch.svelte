<script lang="ts">
  import { store, type Mode } from "$lib/store.svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  const options: { mode: Mode; label: string; icon: IconName }[] = [
    { mode: "card", label: "This Card", icon: "card" },
    { mode: "saved", label: "Saved Videos", icon: "folder" },
  ];

  let buttons = $state<Record<string, HTMLButtonElement>>({});
  let pill = $state<{ x: number; w: number } | null>(null);
  // No slide on first paint, only when switching.
  let ready = $state(false);

  $effect(() => {
    const b = buttons[store.mode];
    if (!b) return;
    const measure = () => (pill = { x: b.offsetLeft, w: b.offsetWidth });
    measure();
    requestAnimationFrame(() => (ready = true));
    const ro = new ResizeObserver(measure);
    ro.observe(b);
    return () => ro.disconnect();
  });
</script>

<div class="switch" role="tablist">
  {#if pill}
    <span class="pill" class:ready style:translate="{pill.x}px 0" style:width="{pill.w}px"></span>
  {/if}
  {#each options as o (o.mode)}
    <button
      bind:this={buttons[o.mode]}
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
    position: relative;
    display: flex;
    gap: 2px;
    padding: 3px;
    border-radius: 12px;
    background: var(--tile);
  }

  .pill {
    position: absolute;
    top: 3px;
    bottom: 3px;
    left: 0;
    border-radius: 9px;
    background: #fff;
    box-shadow:
      0 1px 3px rgba(0, 0, 0, 0.15),
      0 0 0 0.5px rgba(0, 0, 0, 0.04);
  }

  .pill.ready {
    transition:
      translate 0.35s var(--ease-out),
      width 0.35s var(--ease-out);
  }

  button {
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 42px;
    padding: 0 18px;
    border-radius: 9px;
    font-size: 17px;
    font-weight: 600;
    color: var(--muted);
    transition:
      color 0.2s,
      transform 0.2s var(--ease-out);
  }

  button:hover:not(.on) {
    color: var(--text);
  }

  button:active {
    transform: scale(0.97);
  }

  .on {
    color: var(--text);
  }

  @media (prefers-color-scheme: dark) {
    .pill {
      background: #5a5a5e;
    }
  }
</style>
