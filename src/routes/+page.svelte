<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "$lib/api";
  import { plural } from "$lib/format";
  import { store } from "$lib/store.svelte";
  import Dialog from "$lib/components/Dialog.svelte";
  import EmptyState from "$lib/components/EmptyState.svelte";
  import Grid from "$lib/components/Grid.svelte";
  import Header from "$lib/components/Header.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Toast from "$lib/components/Toast.svelte";
  import Viewer from "$lib/components/Viewer.svelte";

  type EraseStep = "closed" | "confirm" | "erasing" | "locked" | "failed";
  let erase = $state<EraseStep>("closed");

  const session = $derived(store.session);
  const unsavedCount = $derived(store.items.filter((i) => !i.savedTo).length);
  const dev = import.meta.env.DEV;
  let scroller = $state<HTMLElement>();

  // Each view starts at the top.
  $effect(() => {
    store.mode;
    scroller?.scrollTo({ top: 0 });
  });

  onMount(() => {
    store.init();
  });

  async function eraseCard() {
    erase = "erasing";
    try {
      await api.eraseCard();
      erase = "closed";
    } catch (e) {
      erase = e === "locked" ? "locked" : "failed";
    }
  }
</script>

{#snippet savedButton()}
  <button class="btn btn-secondary" onclick={() => store.setMode("saved")}>
    <Icon name="folder" />Saved Videos
  </button>
{/snippet}

<svelte:window onfocus={() => store.mode === "saved" && store.refreshSaved()} />

{#if !store.loaded}
  <!-- first paint -->
{:else if !session && !store.saved.length}
  <EmptyState title="Put In a Trail Camera Card">
    {#if dev}
      <button class="btn btn-quiet" onclick={() => api.openTestFolder()}>Open Test Folder</button>
    {/if}
  </EmptyState>
{:else if store.mode === "card" && session?.erased}
  <EmptyState tone="done" title="Card Is Empty" line="You can take it out now.">
    {@render savedButton()}
  </EmptyState>
{:else if store.mode === "card" && !session?.items.length}
  <EmptyState title="No Videos on This Card">
    {@render savedButton()}
  </EmptyState>
{:else}
  <main bind:this={scroller}>
    <Header onerase={() => (erase = "confirm")} />
    <Grid />
  </main>
  <Viewer />
{/if}

{#if erase === "confirm"}
  <Dialog title="Erase This Card?" onclose={() => (erase = "closed")}>
    {#if unsavedCount}
      <strong class="warn">{plural(unsavedCount, "video")} aren't saved.</strong> They'll be gone for good.
    {:else}
      Everything is saved.
    {/if}
    {#snippet actions()}
      <button class="btn btn-secondary" onclick={() => (erase = "closed")}>Cancel</button>
      <button class="btn btn-danger" onclick={eraseCard}><Icon name="trash" />Erase Card</button>
    {/snippet}
  </Dialog>
{:else if erase === "erasing"}
  <Dialog title="Erasing…">
    {#snippet actions()}
      <span class="erasing"></span>
    {/snippet}
  </Dialog>
{:else if erase === "locked"}
  <Dialog title="The Card Is Locked" onclose={() => (erase = "closed")}>
    Slide the switch on its side up, then try again.
    {#snippet actions()}
      <button class="btn btn-primary" onclick={() => (erase = "closed")}>OK</button>
    {/snippet}
  </Dialog>
{:else if erase === "failed"}
  <Dialog title="Couldn't Erase Everything" onclose={() => (erase = "closed")}>
    Some files are still on the card.
    {#snippet actions()}
      <button class="btn btn-primary" onclick={() => (erase = "closed")}>OK</button>
    {/snippet}
  </Dialog>
{/if}

<Toast />

<style>
  main {
    height: 100vh;
    overflow-y: auto;
    scrollbar-gutter: stable;
  }

  .warn {
    color: var(--danger);
  }

  .erasing {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 3px solid var(--tile);
    border-top-color: var(--accent);
    animation: spin 0.9s linear infinite;
  }
</style>
