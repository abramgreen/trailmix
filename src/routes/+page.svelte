<script lang="ts">
  import { onMount } from "svelte";
  import { api, onCloseRequested, type CloseRequest } from "$lib/api";
  import {
    pendingSaveNotice,
    remainingOnCardNotice,
    unsavedEraseWarning,
  } from "$lib/format";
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
  let eraseSessionId = $state<number | null>(null);
  let closePrompt = $state<CloseRequest | null>(null);

  const session = $derived(store.session);
  const unsavedItems = $derived(store.items.filter((i) => !i.savedTo));
  const pendingSaves = $derived(store.pendingSaves);
  const otherUnsaved = $derived(unsavedItems.filter((i) => !i.saveWanted));
  const dev = import.meta.env.DEV;
  let scroller = $state<HTMLElement>();

  // Each view starts at the top.
  $effect(() => {
    store.mode;
    scroller?.scrollTo({ top: 0 });
  });

  // Invalidate stale erase dialogs immediately when the session changes or card is removed.
  $effect(() => {
    if (erase === "closed") return;
    const sid = store.session?.id ?? null;
    const present = store.session?.present ?? false;
    if (sid !== eraseSessionId) {
      erase = "closed";
      eraseSessionId = null;
      return;
    }
    if (erase === "confirm" && !present) {
      erase = "closed";
      eraseSessionId = null;
    }
  });

  // Item events can lag behind a native close request. Only the backend
  // can tell us that the warning is no longer needed.
  $effect(() => {
    if (!closePrompt || pendingSaves.length > 0) return;
    let active = true;
    api.getSession().then((snapshot) => {
      if (active && !snapshot?.items.some((item) => item.saveWanted)) closePrompt = null;
    }).catch((e) => api.log("error", `Checking pending saves: ${e}`));
    return () => { active = false; };
  });

  onMount(() => {
    store.init();
    let unlisten: (() => void) | undefined;
    let active = true;
    onCloseRequested((req) => {
      closePrompt = req;
    }).then((fn) => {
      if (active) unlisten = fn;
      else fn();
    });
    return () => {
      active = false;
      unlisten?.();
    };
  });

  function openErase() {
    if (!session || !session.present) return;
    eraseSessionId = session.id;
    erase = "confirm";
  }

  function closeErase() {
    erase = "closed";
    eraseSessionId = null;
  }

  async function eraseCard(forceCancelSaves: boolean) {
    const sid = eraseSessionId;
    if (sid === null || store.session?.id !== sid) {
      closeErase();
      return;
    }
    erase = "erasing";
    try {
      await api.eraseCard(sid, forceCancelSaves);
      if (eraseSessionId === sid) closeErase();
    } catch (e) {
      if (e === "eraseInterrupted") {
        if (eraseSessionId === sid) closeErase();
        store.showToast({
          message: "Erasing stopped. Some files may already be gone from the original card.",
          tone: "error",
        });
        return;
      }
      if (eraseSessionId !== sid || store.session?.id !== sid) {
        return;
      }
      if (e === "savesPending") {
        erase = "confirm";
      } else if (e === "locked") {
        erase = "locked";
      } else if (e === "cardChanged") {
        closeErase();
        store.showToast({
          message: "Different card detected. Erasing stopped.",
          tone: "error",
        });
      } else if (e === "cardMissing") {
        closeErase();
        store.showToast({ message: "Put the card back in first.", tone: "error" });
      } else if (e === "staleSession") {
        closeErase();
      } else {
        erase = "failed";
      }
    }
  }

  function confirmCloseAnyway() {
    if (!closePrompt) return;
    const quit = closePrompt.quit;
    closePrompt = null;
    api.confirmClose(quit);
  }
</script>

{#snippet savedButton()}
  <button class="btn btn-secondary" onclick={() => store.setMode("saved")}>
    <Icon name="folder" />View Saved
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
  <EmptyState title="No Videos or Photos on This Card">
    {@render savedButton()}
  </EmptyState>
{:else}
  <main bind:this={scroller}>
    <Header onerase={openErase} />
    <Grid />
  </main>
  <Viewer />
{/if}

{#if erase === "confirm"}
  {#if pendingSaves.length}
    <Dialog title="Still Saving" onclose={closeErase}>
      <strong class="warn">{pendingSaveNotice(pendingSaves)}</strong>
      {#if otherUnsaved.length}
        {" "}{unsavedEraseWarning(otherUnsaved).lead}
      {/if}
      {" "}Erasing now will cancel unfinished saves and delete files for good.
      {#snippet actions()}
        <button class="btn btn-danger" onclick={() => eraseCard(true)}>
          <Icon name="trash" />Erase Anyway
        </button>
        <button class="btn btn-primary" onclick={closeErase}>Keep Saving</button>
      {/snippet}
    </Dialog>
  {:else}
    <Dialog title="Erase This Card?" onclose={closeErase}>
      {#if unsavedItems.length}
        {@const warning = unsavedEraseWarning(unsavedItems)}
        <strong class="warn">{warning.lead}</strong> {warning.tail}
      {:else}
        Everything is saved.
      {/if}
      {#snippet actions()}
        <button class="btn btn-secondary" onclick={closeErase}>Cancel</button>
        <button class="btn btn-danger" onclick={() => eraseCard(false)}>
          <Icon name="trash" />Erase Card
        </button>
      {/snippet}
    </Dialog>
  {/if}
{:else if erase === "erasing"}
  <Dialog title="Erasing…">
    {#snippet actions()}
      <span class="erasing"></span>
    {/snippet}
  </Dialog>
{:else if erase === "locked"}
  <Dialog title="The Card Is Locked" onclose={closeErase}>
    Slide the switch on its side up, then try again.
    {#snippet actions()}
      <button class="btn btn-secondary" onclick={closeErase}>Close</button>
      <button class="btn btn-primary" onclick={() => eraseCard(false)} disabled={!session?.present}>
        Try Again
      </button>
    {/snippet}
  </Dialog>
{:else if erase === "failed"}
  <Dialog title="Couldn't Erase Everything" onclose={closeErase}>
    {remainingOnCardNotice(store.items)}
    {#snippet actions()}
      <button class="btn btn-secondary" onclick={closeErase}>Close</button>
      <button
        class="btn btn-primary"
        onclick={() => eraseCard(false)}
        disabled={!session?.present || !store.items.length}
      >
        Try Again
      </button>
    {/snippet}
  </Dialog>
{/if}

{#if closePrompt}
  {@const quit = closePrompt.quit}
  <Dialog title="Still Saving" onclose={() => (closePrompt = null)}>
    <strong class="warn">{pendingSaveNotice(pendingSaves)}</strong>
    {" "}{quit ? "Quitting" : "Closing"} now will cancel unfinished saves.
    {#snippet actions()}
      <button class="btn btn-danger" onclick={confirmCloseAnyway}>
        {quit ? "Quit Anyway" : "Close Anyway"}
      </button>
      <button class="btn btn-primary" onclick={() => (closePrompt = null)}>Keep Saving</button>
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
