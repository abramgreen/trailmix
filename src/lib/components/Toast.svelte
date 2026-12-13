<script lang="ts">
  import { store } from "$lib/store.svelte";
  import Icon from "./Icon.svelte";
  import { ms } from "$lib/motion";
  import { backOut } from "svelte/easing";
  import { fly } from "svelte/transition";
</script>

{#if store.toast}
  {@const t = store.toast}
  <div
    class="toast"
    class:error={t.tone === "error"}
    class:raised={store.viewing !== null}
    role="status"
    in:fly={{ y: 24, duration: ms(320), easing: backOut }}
    out:fly={{ y: 16, duration: ms(180) }}
  >
    <Icon name={t.tone === "error" ? "warning" : "check"} stroke={t.tone === "error" ? 2 : 3} />
    <span>{t.message}</span>
    {#if t.action}
      <button
        onclick={() => {
          t.action?.run();
          store.toast = null;
        }}>{t.action.label}</button
      >
    {/if}
    <button class="x" onclick={() => (store.toast = null)} aria-label="Dismiss">
      <Icon name="close" size={18} />
    </button>
  </div>
{/if}

<style>
  .toast {
    position: fixed;
    left: 0;
    right: 0;
    width: fit-content;
    margin: 0 auto;
    bottom: 28px;
    z-index: 200;
    display: flex;
    align-items: center;
    gap: 12px;
    max-width: calc(100vw - 48px);
    padding: 12px 12px 12px 18px;
    border-radius: 16px;
    background: #1d1d1f;
    color: #fff;
    font-size: 17px;
    box-shadow: 0 10px 40px rgba(0, 0, 0, 0.35);
    transition: bottom 0.3s var(--ease-out);
  }

  /* Clear of the viewer's bottom bar */
  .toast.raised {
    bottom: 104px;
  }

  .toast > :global(svg) {
    color: #32d74b;
  }

  .toast.error > :global(svg) {
    color: #ff9f0a;
  }

  button:not(.x) {
    height: 38px;
    padding: 0 16px;
    border-radius: 999px;
    background: #fff;
    color: #1d1d1f;
    font-weight: 600;
    transition: transform 0.2s var(--ease-out);
  }

  button:not(.x):active {
    transform: scale(0.95);
  }

  .x {
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 50%;
    color: #a1a1a6;
  }

  .x:hover {
    background: rgba(255, 255, 255, 0.12);
  }
</style>
