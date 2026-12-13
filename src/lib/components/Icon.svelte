<script lang="ts" module>
  const paths = {
    check: "M5 12.5l4.5 4.5L19 7.5",
    play: "M8 5.5v13l11-6.5z",
    trash: "M4 7h16M9 7V4.5h6V7M6.5 7l1 13h9l1-13M10 11v5.5M14 11v5.5",
    folder: "M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2.5h8.5A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5z",
    back: "M15 5l-7 7 7 7",
    next: "M9 5l7 7-7 7",
    warning: "M12 4l9 16H3zM12 10v4.5M12 17.5v.01",
    video: "M3.5 7h11v10h-11zM14.5 10.5l6-3.5v10l-6-3.5",
    close: "M6 6l12 12M18 6L6 18",
    save: "M12 4v11M7 10.5l5 5 5-5M5 19.5h14",
    unplug: "M9 3v4M15 3v4M7 7h10v4a5 5 0 0 1-10 0zM12 16v5M3 3l18 18",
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
  fill={name === "play" ? "currentColor" : "none"}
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
