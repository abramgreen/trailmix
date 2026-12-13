<script lang="ts">
  import { api, isReady, src } from "$lib/api";
  import { dragOut } from "$lib/drag";
  import { allBackLabel, fullDateLabel, problemInfoFor } from "$lib/format";
  import { store } from "$lib/store.svelte";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { ms, zoom } from "$lib/motion";
  import { fade } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import Player from "./Player.svelte";

  const item = $derived(store.item(store.viewing));
  const index = $derived(store.viewing === null ? -1 : (store.shownIndex.get(store.viewing) ?? -1));
  const prev = $derived(index > 0 ? store.shown[index - 1] : undefined);
  const next = $derived(index >= 0 ? store.shown[index + 1] : undefined);
  const ready = $derived(item ? isReady(item) : false);
  const noun = $derived(item?.kind === "photo" ? "Photo" : "Video");
  const backLabel = $derived(allBackLabel(store.shown));
  const present = $derived(store.session?.present ?? false);
  let savingOriginalId = $state<number | null>(null);
  // Width ÷ height of what's on screen, so any resolution fills the same space.
  let aspect = $state(16 / 9);

  // Full screen: the window goes full screen and only the player shows.
  let full = $state(false);
  const showingVideo = $derived(ready && item?.kind === "video");

  $effect(() => {
    if (full && !showingVideo) full = false;
  });

  $effect(() => {
    getCurrentWindow()
      .setFullscreen(full)
      .catch((e) => api.log("warn", `setFullscreen: ${e}`));
  });

  function fit(w: number, h: number) {
    if (w > 0 && h > 0) aspect = w / h;
  }

  function go(id: number | undefined) {
    if (id === undefined) return;
    store.viewing = id;
    const target = store.item(id);
    if (target && !isReady(target) && target.stage !== "failed") store.prioritize(id);
  }

  // The item last on screen, so closing can shrink back into its tile.
  let lastId: number | null = null;
  $effect(() => {
    if (item) lastId = item.id;
  });

  const tileOf = (id: number | null) =>
    id === null ? null : document.querySelector<HTMLElement>(`[data-tile="${id}"]`);

  /** The tile's box, if it's on screen. */
  function tileRect(): DOMRect | null {
    const r = tileOf(lastId)?.getBoundingClientRect();
    return r && r.bottom > 0 && r.top < innerHeight ? r : null;
  }

  function close() {
    full = false;
    // Bring the last item's tile into view so the picture has somewhere to land.
    tileOf(lastId)?.scrollIntoView({ block: "nearest" });
    store.viewing = null;
  }

  async function saveOriginal(id: number) {
    const sid = store.session?.id;
    if (sid === undefined) return;
    savingOriginalId = id;
    try {
      await api.saveOriginal(sid, id);
      store.showToast({ message: "Saved the original file" });
    } catch (e) {
      store.showToast({
        message:
          e === "cardMissing"
            ? "Put the card back in first."
            : e === "cardChanged" || e === "staleSession"
              ? "The card changed. Try again."
              : "Couldn't save this file.",
        tone: "error",
      });
    } finally {
      if (savingOriginalId === id) savingOriginalId = null;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (!item) return;
    if (document.querySelector('[role="alertdialog"]')) return;
    // Arrow keys on the position slider move through the video, not between videos.
    if (e.target instanceof HTMLInputElement) return;
    if (e.key === "Escape") {
      if (full) full = false;
      else close();
    } else if (e.key === "ArrowLeft") go(prev?.id);
    else if (e.key === "ArrowRight") go(next?.id);
  }
</script>

<svelte:window {onkeydown} />

{#if item}
  <div
    class="viewer"
    class:full
    role="dialog"
    aria-modal="true"
    aria-label={fullDateLabel(item.taken)}
    in:fade={{ duration: ms(200) }}
    out:fade={{ duration: ms(260) }}
  >
    {#if !full}
      <div class="topbar">
        <button class="back" onclick={close}><Icon name="back" size={26} />{backLabel}</button>
        <div class="when">{fullDateLabel(item.taken)}</div>
        <div class="pos">{index + 1} of {store.shown.length}</div>
      </div>
    {/if}

    <div class="stage">
      {#if !full}
        <button class="nav" onclick={() => go(prev?.id)} disabled={!prev} aria-label="Previous">
          <Icon name="back" size={34} />
        </button>
      {/if}

      <div
        class="media"
        style:--aspect={aspect}
        in:zoom={{ from: tileRect }}
        out:zoom={{ from: tileRect, duration: 260 }}
      >
        {#key item.id}
        <div class="slot" in:fade={{ duration: ms(180) }} out:fade={{ duration: ms(180) }}>
        {#if ready && item.kind === "video"}
          <Player src={src(item.file)} file={item.file ?? ""} bind:full />
        {:else if ready}
          <img
            class="photo"
            src={src(item.file)}
            alt=""
            draggable="false"
            onload={(e) => {
              const img = e.currentTarget as HTMLImageElement;
              fit(img.naturalWidth, img.naturalHeight);
            }}
          />
        {:else}
          <div class="placeholder">
            {#if item.thumb}<img src={src(item.thumb)} alt="" draggable="false" />{/if}
            <div class="note">
              {#if item.stage === "failed" && item.problem}
                {@const info = problemInfoFor(item.problem, item.kind)}
                <Icon name="warning" size={40} />
                <strong>{info.title}</strong>
                {#if info.hint}<span>{info.hint}</span>{/if}
                {#if !item.savedTo}
                  <button
                    class="btn btn-secondary"
                    onclick={() => saveOriginal(item.id)}
                    disabled={savingOriginalId === item.id || item.saveWanted}
                  >
                    {#if savingOriginalId === item.id || item.saveWanted}
                      <span class="spinner small"></span>Saving…
                    {:else}
                      <Icon name="save" />Save Original
                    {/if}
                  </button>
                {/if}
              {:else if !present}
                <Icon name="unplug" size={40} />
                <strong>Put the card back in to see this.</strong>
              {:else}
                <span class="spinner big"></span>
                <strong>Getting this {noun.toLowerCase()} ready…</strong>
                {#if item.stage === "working"}<span>{Math.round(item.progress * 100)}%</span>{/if}
              {/if}
            </div>
          </div>
        {/if}
        </div>
        {/key}
      </div>

      {#if !full}
        <button class="nav" onclick={() => go(next?.id)} disabled={!next} aria-label="Next">
          <Icon name="next" size={34} />
        </button>
      {/if}
    </div>

    <div class="bottombar" hidden={full}>
      {#if ready}
        <div class="dragchip" use:dragOut={() => (item.file ? [item.file] : null)} role="button" tabindex="-1">
          {#if item.thumb}<img src={src(item.thumb)} alt="" draggable="false" />{/if}
          <span>{item.kind === "photo" ? "Drag to Facebook" : "Drag to Facebook or YouTube"}</span>
          <Icon name="drag" />
        </div>
      {:else}
        <div></div>
      {/if}

      <div class="right">
        {#if item.savedTo}
          <button class="btn btn-quiet" onclick={() => api.showFile(item.savedTo!)}>
            <Icon name="folder" />Show in Folder
          </button>
          {#if store.mode === "card"}
            <span class="saved"><Icon name="check" stroke={3} />Saved</span>
          {/if}
        {:else if item.saveWanted}
          <button class="btn btn-primary" disabled><span class="spinner small"></span>Saving…</button>
        {:else if item.stage !== "failed"}
          <button class="btn btn-primary" onclick={() => store.save([item.id])}>
            <Icon name="save" />Save {noun}
          </button>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .viewer {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: grid;
    grid-template-rows: auto 1fr auto;
    background: #0d0d0e;
    color: #f5f5f7;
  }

  .viewer.full {
    grid-template-rows: 1fr;
    background: #000;
  }

  .full .stage {
    grid-template-columns: 1fr;
    padding: 0;
  }

  .bottombar[hidden] {
    display: none;
  }

  .topbar {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    padding: 14px 20px;
  }

  .back {
    justify-self: start;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 46px;
    padding: 0 18px 0 10px;
    border-radius: 999px;
    font-size: 18px;
    font-weight: 600;
    background: rgba(255, 255, 255, 0.1);
    transition:
      background 0.15s,
      transform 0.2s var(--ease-out);
  }

  .back:active {
    transform: scale(0.96);
  }

  .back:hover {
    background: rgba(255, 255, 255, 0.18);
  }

  .when {
    font-size: 19px;
    font-weight: 600;
  }

  .pos {
    justify-self: end;
    color: #a1a1a6;
    font-size: 16px;
  }

  .stage {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    gap: 12px;
    min-height: 0;
    padding: 0 16px;
  }

  .nav {
    display: grid;
    place-items: center;
    width: 64px;
    height: 64px;
    border-radius: 50%;
    background: rgba(255, 255, 255, 0.1);
    transition:
      background 0.15s,
      opacity 0.2s,
      transform 0.2s var(--ease-out);
  }

  .nav:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.2);
  }

  .nav:active:not(:disabled) {
    transform: scale(0.9);
    transition-duration: 0.06s;
  }

  .nav:disabled {
    opacity: 0.2;
    cursor: default;
  }

  .media {
    display: grid;
    height: 100%;
    min-height: 0;
    min-width: 0;
  }

  /* Each item fades in over the last; both fill the same cell. */
  .slot {
    grid-area: 1 / 1;
    display: grid;
    place-items: center;
    min-height: 0;
    min-width: 0;
    container-type: size;
  }

  /* As big as fits, whatever the resolution: small photos scale up too. */
  .photo {
    width: min(100cqw, 100cqh * var(--aspect));
    height: auto;
    aspect-ratio: var(--aspect);
    object-fit: contain;
    border-radius: 8px;
    background: #000;
  }

  .placeholder {
    position: relative;
    display: grid;
    place-items: center;
    width: min(100%, 960px);
    aspect-ratio: 16 / 9;
    max-height: 100%;
    border-radius: 8px;
    overflow: hidden;
    background: #1c1c1e;
  }

  .placeholder img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    opacity: 0.3;
    filter: grayscale(0.6) blur(2px);
  }

  .note {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    text-align: center;
    font-size: 18px;
    color: #d1d1d6;
  }

  .note strong {
    font-size: 22px;
    color: #fff;
  }

  .note .btn {
    margin-top: 8px;
    background: rgba(255, 255, 255, 0.12);
    color: #fff;
    border-color: transparent;
  }

  .spinner.big {
    width: 40px;
    height: 40px;
    border-width: 4px;
  }

  .spinner.small {
    width: 18px;
    height: 18px;
  }

  .bottombar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    padding: 16px 24px 20px;
  }

  .dragchip {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 14px 8px 8px;
    border-radius: 14px;
    border: 2px dashed rgba(255, 255, 255, 0.35);
    background: rgba(255, 255, 255, 0.06);
    font-size: 17px;
    font-weight: 600;
    cursor: grab;
    user-select: none;
    transition: background 0.15s, border-color 0.15s;
  }

  .dragchip:hover {
    background: rgba(255, 255, 255, 0.12);
    border-color: rgba(255, 255, 255, 0.6);
  }

  .dragchip:global(.dragging) {
    opacity: 0.5;
  }

  .dragchip img {
    width: 72px;
    height: 45px;
    object-fit: cover;
    border-radius: 6px;
  }

  .right {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .right .btn-quiet {
    color: #6cb4ff;
  }

  .saved {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 46px;
    padding: 0 18px;
    border-radius: 999px;
    background: var(--green);
    color: #fff;
    font-weight: 700;
  }
</style>
