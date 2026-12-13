<main>
  <h1>TrailMix</h1>
  <p>Insert a trail camera card to get started.</p>
</main>

<style>
  :root {
    --bg: #f4f4f2;
    --fg: #1c1c1a;
    --muted: #6b6b66;

    font-family: "Segoe UI Variable", "Segoe UI", system-ui, sans-serif;
    font-size: 18px;
    line-height: 1.5;
    color: var(--fg);
    background: var(--bg);
    -webkit-font-smoothing: antialiased;
  }

  @media (prefers-color-scheme: dark) {
    :root {
      --bg: #1d1d1b;
      --fg: #f0f0ec;
      --muted: #a3a39c;
    }
  }

  :global(body) {
    margin: 0;
  }

  main {
    min-height: 100vh;
    display: grid;
    place-content: center;
    text-align: center;
  }

  h1 {
    margin: 0 0 0.25rem;
    font-size: 2.25rem;
    font-weight: 600;
  }

  p {
    margin: 0;
    color: var(--muted);
  }
</style>
