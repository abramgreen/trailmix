<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    title,
    children,
    actions,
    onclose,
  }: { title: string; children?: Snippet; actions: Snippet; onclose?: () => void } = $props();
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose?.()} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" onclick={(e) => e.target === e.currentTarget && onclose?.()}>
  <div class="dialog" role="alertdialog" aria-modal="true" aria-label={title}>
    <h2>{title}</h2>
    {#if children}<div class="body">{@render children()}</div>{/if}
    <div class="actions">{@render actions()}</div>
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: grid;
    place-items: center;
    padding: 24px;
    background: rgba(0, 0, 0, 0.4);
    animation: fade 0.12s ease-out;
  }

  @keyframes fade {
    from {
      opacity: 0;
    }
  }

  .dialog {
    width: min(480px, 100%);
    padding: 28px;
    border-radius: 18px;
    background: var(--bg);
    box-shadow: var(--shadow);
  }

  h2 {
    margin: 0;
    font-size: 24px;
    font-weight: 700;
  }

  .body {
    margin-top: 10px;
    font-size: 18px;
    color: var(--muted);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 26px;
  }
</style>
