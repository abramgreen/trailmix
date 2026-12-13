<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    title,
    line,
    tone = "card",
    children,
  }: { title: string; line?: string; tone?: "card" | "done"; children?: Snippet } = $props();
</script>

<div class="empty">
  <svg class="art" class:done={tone === "done"} viewBox="0 0 120 120" aria-hidden="true">
    <path
      class="card"
      d="M38 18h38l16 16v64a6 6 0 0 1-6 6H38a6 6 0 0 1-6-6V24a6 6 0 0 1 6-6z"
    />
    <g class="pins">
      <rect x="42" y="26" width="6" height="16" rx="1.5" />
      <rect x="53" y="26" width="6" height="16" rx="1.5" />
      <rect x="64" y="26" width="6" height="16" rx="1.5" />
      <rect x="75" y="30" width="6" height="12" rx="1.5" />
    </g>
    {#if tone === "done"}
      <circle class="badge" cx="88" cy="90" r="18" />
      <path class="tick" d="M80 90l6 6 11-12" />
    {:else}
      <path class="arrow" d="M62 58v26M51 74l11 11 11-11" />
    {/if}
  </svg>
  <h1>{title}</h1>
  {#if line}<p>{line}</p>{/if}
  {#if children}<div class="actions">{@render children()}</div>{/if}
</div>

<style>
  .empty {
    height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 32px;
    text-align: center;
  }

  .art {
    width: 168px;
    height: 168px;
    margin-bottom: 18px;
  }

  /* Art, then title, then line, then buttons. */
  .empty > :global(*) {
    animation: rise 0.6s var(--ease-out) backwards;
  }

  .empty > :global(:nth-child(2)) {
    animation-delay: 0.08s;
  }

  .empty > :global(:nth-child(3)) {
    animation-delay: 0.16s;
  }

  .empty > :global(:nth-child(4)) {
    animation-delay: 0.24s;
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(14px);
    }
  }

  .card {
    fill: var(--surface);
    stroke: var(--muted);
    stroke-width: 3;
  }

  .pins rect {
    fill: var(--muted);
    opacity: 0.55;
  }

  .arrow {
    fill: none;
    stroke: var(--accent);
    stroke-width: 6;
    stroke-linecap: round;
    stroke-linejoin: round;
    animation: nudge 1.8s ease-in-out infinite;
  }

  @keyframes nudge {
    50% {
      transform: translateY(6px);
    }
  }

  .badge {
    fill: var(--green);
    transform-origin: 88px 90px;
    animation: pop 0.5s 0.3s var(--ease-spring) backwards;
  }

  @keyframes pop {
    from {
      transform: scale(0);
    }
  }

  .tick {
    fill: none;
    stroke: #fff;
    stroke-width: 5;
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-dasharray: 30;
    animation: draw 0.4s 0.6s var(--ease-out) backwards;
  }

  /* The tick draws itself after the green dot pops in. */
  @keyframes draw {
    from {
      stroke-dashoffset: 30;
    }
  }

  h1 {
    margin: 0;
    font-size: 34px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  p {
    margin: 8px 0 0;
    font-size: 20px;
    color: var(--muted);
  }

  .actions {
    display: flex;
    gap: 12px;
    margin-top: 32px;
  }
</style>
