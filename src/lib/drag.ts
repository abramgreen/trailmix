import { api } from "./api";

/**
 * Svelte action: pressing on the element and moving the mouse starts a
 * native file drag (Windows' own), so the files can be dropped on a
 * Facebook or YouTube upload box, the desktop, an email, etc.
 * `getPaths` returns the files to drag, or null when nothing is draggable.
 */
export function dragOut(node: HTMLElement, getPaths: () => string[] | null) {
  let start: { x: number; y: number } | null = null;
  let suppressClick = false;

  const down = (e: PointerEvent) => {
    suppressClick = false;
    start = e.button === 0 ? { x: e.clientX, y: e.clientY } : null;
  };

  const move = (e: PointerEvent) => {
    if (!start) return;
    if (!(e.buttons & 1)) {
      start = null;
      return;
    }
    if (Math.hypot(e.clientX - start.x, e.clientY - start.y) < 6) return;
    start = null;
    const paths = getPaths();
    if (!paths?.length) return;
    suppressClick = true;
    node.classList.add("dragging");
    api
      .dragFiles(paths)
      .catch((err) => console.error("drag failed", err))
      .finally(() => node.classList.remove("dragging"));
  };

  const click = (e: MouseEvent) => {
    if (suppressClick) {
      suppressClick = false;
      e.preventDefault();
      e.stopPropagation();
    }
  };

  node.addEventListener("pointerdown", down);
  node.addEventListener("pointermove", move);
  node.addEventListener("click", click, true);
  node.addEventListener("dragstart", (e) => e.preventDefault());

  return {
    update(fn: () => string[] | null) {
      getPaths = fn;
    },
    destroy() {
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("click", click, true);
    },
  };
}
