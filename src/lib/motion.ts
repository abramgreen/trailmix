import { cubicOut } from "svelte/easing";

/** Windows' "Animation effects" off → no motion anywhere. */
const reduced =
  typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : null;

/** Duration for a JS transition, or 0 when the user has turned motion off. */
export const ms = (n: number) => (reduced?.matches ? 0 : n);

/** Same curve as --ease-out in app.css. */
export const easeOut = (t: number) => 1 - Math.pow(1 - t, 4);

/**
 * Grows `node` out of the box `from` (or shrinks back into it on the way out),
 * so the viewer looks like it opens from the tile that was clicked.
 */
export function zoom(node: HTMLElement, { from, duration = 300 }: { from: () => DOMRect | null; duration?: number }) {
  const start = from();
  const end = node.getBoundingClientRect();
  if (!start || !end.width || !end.height) {
    return { duration: ms(180), easing: cubicOut, css: (t: number) => `opacity: ${t}; transform: scale(${0.96 + 0.04 * t})` };
  }
  const dx = start.left + start.width / 2 - (end.left + end.width / 2);
  const dy = start.top + start.height / 2 - (end.top + end.height / 2);
  // Fit the smaller side, so the picture lands on the tile instead of past it.
  const s = Math.min(start.width / end.width, start.height / end.height);
  return {
    duration: ms(duration),
    easing: easeOut,
    css: (t: number, u: number) =>
      `transform: translate(${dx * u}px, ${dy * u}px) scale(${s + (1 - s) * t}); opacity: ${Math.min(1, t * 3)}`,
  };
}
