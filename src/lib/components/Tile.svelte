<script lang="ts">
  import { isReady, src, type Item } from "$lib/api";
  import { dragOut } from "$lib/drag";
  import { durationLabel, problemShort, timeLabel } from "$lib/format";
  import Icon from "./Icon.svelte";

  let {
    item,
    showSaved = true,
    selected,
    onopen,
    ontoggle,
    dragPaths,
  }: {
    item: Item;
    /** The "Saved" badge; pointless when everything shown is saved. */
    showSaved?: boolean;
    selected: boolean;
    onopen: () => void;
    ontoggle: () => void;
    dragPaths: () => string[] | null;
  } = $props();

  const ready = $derived(isReady(item));
  const failed = $derived(item.stage === "failed");
  const selectable = $derived(!failed && !item.savedTo);
</script>

<div class="tile" class:ready class:failed class:pending={!ready && !failed} class:selected>
  <button
    class="face"
    onclick={onopen}
    use:dragOut={dragPaths}
    aria-label="{item.kind === 'photo' ? 'Photo' : 'Video'} from {timeLabel(item.taken)}"
  >
    {#if item.thumb}
      <img src={src(item.thumb)} alt="" draggable="false" loading="lazy" />
    {/if}

    {#if failed && item.problem}
      <span class="problem">
        <Icon name="warning" size={26} />
        {problemShort[item.problem]}
      </span>
    {:else if ready && item.kind === "video"}
      <span class="play"><Icon name="play" size={28} /></span>
    {:else if item.stage === "working" || item.stage === "checking"}
      <span class="spinner"></span>
    {/if}

    {#if item.stage === "working"}
      <span class="bar"><span style:width="{Math.round(item.progress * 100)}%"></span></span>
    {/if}

    <span class="foot">
      <span>{timeLabel(item.taken)}</span>
      {#if item.kind === "video" && item.duration}
        <span class="dur"><Icon name="video" size={17} />{durationLabel(item.duration)}</span>
      {/if}
    </span>

    {#if item.savedTo && showSaved}
      <span class="badge saved"><Icon name="check" size={15} stroke={3} />Saved</span>
    {:else if item.saveWanted}
      <span class="badge saving">Saving…</span>
    {/if}
  </button>

  {#if selectable}
    <button
      class="check"
      class:on={selected}
      onclick={ontoggle}
      aria-label="Select"
      aria-pressed={selected}
    >
      <Icon name="check" size={18} stroke={3} />
    </button>
  {/if}
</div>

<style>
  .tile {
    position: relative;
    aspect-ratio: 16 / 10;
    border-radius: 8px;
    overflow: hidden;
    background: var(--tile);
  }

  .face {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    width: 100%;
    color: #fff;
  }

  .ready .face {
    cursor: grab;
  }

  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    transition: opacity 0.4s, filter 0.4s, transform 0.25s;
  }

  .pending img {
    opacity: 0.4;
    filter: grayscale(0.6);
  }

  .failed img {
    opacity: 0.25;
    filter: grayscale(1);
  }

  .ready:hover img {
    transform: scale(1.03);
  }

  .tile.selected {
    outline: 4px solid var(--accent);
    outline-offset: -4px;
  }

  .tile.selected img {
    transform: scale(0.94);
    border-radius: 6px;
  }

  /* Gentle shimmer while nothing is known yet */
  .pending:not(:has(img)) {
    background: linear-gradient(100deg, var(--tile) 40%, var(--surface) 50%, var(--tile) 60%);
    background-size: 300% 100%;
    animation: shimmer 1.6s linear infinite;
  }

  @keyframes shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: 0 0;
    }
  }

  .play {
    position: relative;
    display: grid;
    place-items: center;
    width: 58px;
    height: 58px;
    padding-left: 4px;
    border-radius: 50%;
    background: rgba(0, 0, 0, 0.45);
    backdrop-filter: blur(6px);
    opacity: 0;
    transition: opacity 0.15s;
  }

  .ready:hover .play,
  .face:focus-visible .play {
    opacity: 1;
  }

  .spinner {
    position: relative;
    border-color: rgba(255, 255, 255, 0.35);
    border-top-color: #fff;
  }

  .problem {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    font-size: 16px;
    font-weight: 600;
    color: var(--muted);
  }

  .bar {
    position: absolute;
    left: 10px;
    right: 10px;
    bottom: 40px;
    height: 6px;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.3);
    overflow: hidden;
  }

  .bar span {
    display: block;
    height: 100%;
    background: #fff;
    border-radius: 3px;
    transition: width 0.2s;
  }

  .foot {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 18px 10px 7px;
    font-size: 15px;
    font-weight: 600;
    background: linear-gradient(transparent, rgba(0, 0, 0, 0.55));
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.4);
  }

  .failed .foot {
    color: var(--muted);
    background: none;
    text-shadow: none;
  }

  .dur {
    display: flex;
    align-items: center;
    gap: 5px;
  }

  .badge {
    position: absolute;
    top: 9px;
    right: 9px;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 3px 10px 3px 8px;
    border-radius: 999px;
    font-size: 14px;
    font-weight: 700;
  }

  .saved {
    background: var(--green);
    color: #fff;
  }

  .saving {
    background: rgba(0, 0, 0, 0.55);
    color: #fff;
    padding-left: 10px;
  }

  .check {
    position: absolute;
    top: 9px;
    left: 9px;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: 2.5px solid #fff;
    background: rgba(0, 0, 0, 0.2);
    color: transparent;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.35);
    transition: background 0.12s, transform 0.12s;
  }

  .check:hover {
    background: rgba(0, 0, 0, 0.4);
    color: rgba(255, 255, 255, 0.7);
    transform: scale(1.08);
  }

  .check.on {
    background: var(--accent);
    color: #fff;
  }

  :global(.dragging) img {
    opacity: 0.5;
  }
</style>
