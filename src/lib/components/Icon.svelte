<script lang="ts" module>
  const paths = {
    check: "M5 12.5l4.5 4.5L19 7.5",
    play: "M8 5.5v13l11-6.5z",
    pause: "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z",
    replay: "M4.5 12a7.5 7.5 0 1 0 2.2-5.3M4.5 4v4.5H9",
    expand: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
    shrink: "M9 4v5H4M20 9h-5V4M15 20v-5h5M4 15h5v5",
    trash: "M4 7h16M9 7V4.5h6V7M6.5 7l1 13h9l1-13M10 11v5.5M14 11v5.5",
    folder: "M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5z",
    back: "M15 5l-7 7 7 7",
    next: "M9 5l7 7-7 7",
    warning: "M12 4l9 16H3zM12 10v4.5M12 17.5v.01",
    video: "M3.5 7h11v10h-11zM14.5 10.5l6-3.5v10l-6-3.5",
    close: "M6 6l12 12M18 6L6 18",
    save: "M12 4v11M7 10.5l5 5 5-5M5 19.5h14",
    unplug: "M9 3v4M15 3v4M7 7h10v4a5 5 0 0 1-10 0zM12 16v5M3 3l18 18",
    card: "M6.5 3H15l4 4v12.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 5 19.5v-15A1.5 1.5 0 0 1 6.5 3zM9 6.5v3M12 6.5v3M15 8v1.5",
    drag: "M9 5h.01M15 5h.01M9 12h.01M15 12h.01M9 19h.01M15 19h.01",
  } as const;
  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name, size = 22, stroke = 2 }: { name: IconName; size?: number; stroke?: number } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill={name === "play" || name === "pause" ? "currentColor" : "none"}
  stroke="currentColor"
  stroke-width={name === "drag" ? 3.2 : stroke}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  <path d={paths[name]} />
</svg>

<style>
  svg {
    flex: none;
    display: block;
  }
</style>
