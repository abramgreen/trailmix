<script lang="ts">
  import "../app.css";
  import { onMount } from "svelte";
  import { invoke, isTauri } from "@tauri-apps/api/core";
  let { children } = $props();

  let checking = $state(isTauri());
  let version = $state<string | null>(null);
  let installing = $state(false);
  let failed = $state(false);

  onMount(() => {
    if (!checking || !navigator.onLine) {
      checking = false;
      return;
    }
    invoke<string | null>("check_update")
      .then((result) => { version = result; })
      .catch(console.warn)
      .finally(() => { checking = false; });
  });

  async function install() {
    installing = true;
    failed = false;
    try {
      await invoke("install_update");
    } catch {
      installing = false;
      failed = true;
    }
  }
</script>

{#if checking || version}
  <main aria-live="polite">
    <img src="/favicon.png" width="80" height="80" alt="" />
    {#if checking}
      <p>Checking for updates…</p>
    {:else}
      <h1>Update TrailMix</h1>
      <p>
        {#if failed}
          The update failed. Check your connection and try again.
        {:else if installing}
          TrailMix will reopen automatically when the update finishes.
        {:else}
          Version {version} is ready. Update to continue.
        {/if}
      </p>
      <button class="btn btn-primary" disabled={installing} onclick={install}>
        {installing ? "Updating…" : failed ? "Try again" : "Update the app"}
      </button>
    {/if}
  </main>
{:else}
  {@render children()}
{/if}

<style>
  main {
    height: 100dvh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: 32px;
  }
  h1 { margin: 20px 0 0; font-size: 32px; letter-spacing: -0.03em; }
  p { color: var(--muted); margin: 10px 0 26px; }
</style>
