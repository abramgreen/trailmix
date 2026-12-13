<script lang="ts">
  import { api } from "$lib/api";
  import { clock } from "$lib/format";
  import Icon from "./Icon.svelte";
  import { ms } from "$lib/motion";
  import { backOut } from "svelte/easing";
  import { fade, scale } from "svelte/transition";

  let { src, file, full = $bindable(false) }: { src?: string; file: string; full?: boolean } = $props();

  let video = $state<HTMLVideoElement>();
  let paused = $state(true);
  let ended = $state(false);
  let time = $state(0);
  let duration = $state(0);
  // Width ÷ height, so every resolution fills the same space.
  let aspect = $state(16 / 9);

  const pct = $derived(duration > 0 ? (time / duration) * 100 : 0);

  // Smooth progress while playing; timeupdate alone only fires ~4×/s.
  $effect(() => {
    if (paused || !video) return;
    const v = video;
    let raf = requestAnimationFrame(function tick() {
      time = v.currentTime;
      raf = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(raf);
  });

  function toggle() {
    if (!video) return;
    if (video.paused) video.play().catch(() => {});
    else video.pause();
  }

  function seek(to: number) {
    if (!video) return;
    video.currentTime = to;
    time = to;
  }

  function onkeydown(e: KeyboardEvent) {
    if (document.querySelector('[role="alertdialog"]')) return;
    if (e.key === " ") {
      e.preventDefault();
      toggle();
    }
  }

  // Buttons shouldn't keep focus, or Space would press them as well.
  const noFocus = (e: PointerEvent) => e.preventDefault();
</script>

<svelte:window {onkeydown} />

<div class="box" class:full style:--aspect={aspect}>
  <div class="player">
    <!-- svelte-ignore a11y_media_has_caption, a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <video
      bind:this={video}
      {src}
      autoplay
      playsinline
      onclick={toggle}
      ondblclick={() => (full = !full)}
      onplay={() => ((paused = false), (ended = false))}
      onpause={() => (paused = true)}
      onended={() => ((ended = true), (time = duration))}
      ontimeupdate={(e) => (time = e.currentTarget.currentTime)}
      ondurationchange={(e) => (duration = e.currentTarget.duration)}
      onloadedmetadata={(e) => {
        const v = e.currentTarget;
        if (v.videoWidth > 0 && v.videoHeight > 0) aspect = v.videoWidth / v.videoHeight;
        duration = v.duration;
      }}
      onerror={(e) => {
        const err = (e.currentTarget as HTMLVideoElement).error;
        api.log("error", `video error ${err?.code} for ${file}: ${err?.message}`);
      }}
    ></video>

    {#if paused}
      <button
        class="big"
        onclick={toggle}
        onpointerdown={noFocus}
        aria-label={ended ? "Play Again" : "Play"}
        in:scale={{ start: 0.7, duration: ms(260), easing: backOut }}
        out:fade={{ duration: ms(120) }}
      >
        <Icon name={ended ? "replay" : "play"} size={44} stroke={2.6} />
      </button>
    {/if}

    <div class="bar">
      <button class="ctl" onclick={toggle} onpointerdown={noFocus} aria-label={paused ? "Play" : "Pause"}>
        <Icon name={paused ? "play" : "pause"} size={26} />
      </button>
      <span class="time">{clock(time)}</span>
      <input
        type="range"
        min="0"
        max={duration || 0}
        step="any"
        value={time}
        style:--pct="{pct}%"
        oninput={(e) => seek(Number(e.currentTarget.value))}
        onchange={(e) => e.currentTarget.blur()}
        aria-label="Position"
      />
      <span class="time">{clock(duration)}</span>
      <button
        class="ctl"
        onclick={() => (full = !full)}
        onpointerdown={noFocus}
        aria-label={full ? "Exit Full Screen" : "Full Screen"}
      >
        <Icon name={full ? "shrink" : "expand"} size={24} />
      </button>
    </div>
  </div>
</div>

<style>
  .box {
    --bar: 64px;
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    container-type: size;
  }

  .player {
    position: relative;
    display: grid;
    grid-template-rows: auto var(--bar);
    border-radius: 10px;
    overflow: hidden;
    background: #000;
  }

  /* As big as fits, whatever the resolution: small videos scale up too. */
  video {
    display: block;
    width: min(100cqw, (100cqh - var(--bar)) * var(--aspect));
    aspect-ratio: var(--aspect);
    height: auto;
    object-fit: contain;
    background: #000;
    cursor: pointer;
  }

  .full .player {
    border-radius: 0;
  }

  .big {
    position: absolute;
    left: 50%;
    top: calc((100% - var(--bar)) / 2);
    translate: -50% -50%;
    display: grid;
    place-items: center;
    width: 96px;
    height: 96px;
    padding-left: 6px;
    border-radius: 50%;
    color: #fff;
    background: rgba(0, 0, 0, 0.55);
    border: 2px solid rgba(255, 255, 255, 0.85);
    backdrop-filter: blur(6px);
    transition:
      transform 0.25s var(--ease-spring),
      background 0.15s;
  }

  .big:hover {
    transform: scale(1.08);
    background: rgba(0, 0, 0, 0.7);
  }

  .big:active {
    transform: scale(0.94);
  }

  .bar {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 14px 0 10px;
    background: #1c1c1e;
    color: #f5f5f7;
  }

  .ctl {
    display: grid;
    place-items: center;
    width: 46px;
    height: 46px;
    flex: none;
    border-radius: 50%;
    transition:
      background 0.15s,
      transform 0.2s var(--ease-out);
  }

  .ctl:hover {
    background: rgba(255, 255, 255, 0.14);
  }

  .ctl:active {
    transform: scale(0.88);
  }

  .time {
    min-width: 3.2em;
    text-align: center;
    font-size: 17px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  input[type="range"] {
    flex: 1;
    min-width: 0;
    height: 32px;
    margin: 0;
    background: transparent;
    appearance: none;
    cursor: pointer;
  }

  input[type="range"]:focus {
    outline: none;
  }

  input[type="range"]::-webkit-slider-runnable-track {
    height: 8px;
    border-radius: 4px;
    background: linear-gradient(to right, #fff var(--pct), rgba(255, 255, 255, 0.25) var(--pct));
  }

  input[type="range"]::-webkit-slider-thumb {
    appearance: none;
    width: 22px;
    height: 22px;
    margin-top: -7px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.5);
    transition: transform 0.2s var(--ease-spring);
  }

  input[type="range"]:hover::-webkit-slider-thumb {
    transform: scale(1.2);
  }

  input[type="range"]:active::-webkit-slider-thumb {
    transform: scale(1.35);
  }
</style>
