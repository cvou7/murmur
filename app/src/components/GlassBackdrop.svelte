<script lang="ts">
  import { untrack } from "svelte";
  import { HEIGHT, paintBent, paintCover, WIDTH } from "../lib/backdrop";
  import { useGlass } from "../lib/glass";

  // The glass surfaces' backdrop: the playing song's cover, blurred,
  // behind the whole app, in the full view's look but still (it would move
  // behind every page). It's painted once per song on a small canvas and
  // stretched, so it costs nothing while the app is used: a live CSS blur this
  // big would be redone whenever something in front of it changes.
  let {
    art,
    panel = false,
  }: {
    art: string | null;
    /** With a panel's tint on top, for a bar that lies on one. */
    panel?: boolean;
  } = $props();

  // The player's state arrives many times a song; only another cover counts.
  const cover = $derived(art);

  const glass = useGlass();

  type Layer = { id: number; img: HTMLImageElement | null };
  // Newest last. A new one fades in over the old, which then goes.
  let layers = $state.raw<Layer[]>([]);
  let nextId = 0;

  const add = (img: HTMLImageElement | null) => (layers = [...layers, { id: nextId++, img }]);

  $effect(() => {
    const src = cover;
    if (!src) return void untrack(() => add(null));
    // Loaded first, so it never fades to an empty picture.
    const img = new Image();
    let wanted = true;
    img.onload = () => wanted && add(img);
    img.onerror = () => wanted && add(null);
    img.src = src;
    return () => (wanted = false);
  });

  function settled(id: number) {
    layers = layers.filter((l) => l.id >= id);
  }

  function paint(canvas: HTMLCanvasElement, img: HTMLImageElement) {
    // Painted again when a slider or another theme changes the look.
    void glass?.look;
    const look = getComputedStyle(canvas).getPropertyValue("--glass-cover").trim();
    if (glass?.bend != null) paintBent(canvas, img, look, glass.sheets, glass.bend);
    else {
      canvas.width = WIDTH;
      canvas.height = HEIGHT;
      paintCover(canvas, img, look);
    }
    // Not every web view can blur while painting (WebKitGTK); there CSS does it.
    const c = canvas.getContext("2d");
    if (c && !("filter" in c)) canvas.style.filter = look;
  }
</script>

<!-- Nothing until the first picture is ready: then it's simply there, and only
     a change of song fades. -->
{#if layers.length}
  <div class="glass" aria-hidden="true">
    {#each layers as l (l.id)}
      <div class="layer" class:first={l.id === 0} onanimationend={() => settled(l.id)}>
        {#if l.img}
          <canvas {@attach (canvas) => paint(canvas, l.img!)}></canvas>
        {/if}
      </div>
    {/each}
    <div class="shade"></div>
    {#if panel}<div class="panel-tint"></div>{/if}
  </div>
{/if}

<style>
  /* Under everything in the window, the title bar and the player bar too. */
  .glass {
    position: fixed;
    inset: 0;
    z-index: -1;
    overflow: hidden;
    pointer-events: none;
  }
  .layer,
  .shade,
  .panel-tint {
    position: absolute;
    inset: 0;
  }
  .layer {
    background: var(--glass-idle);
    animation: appear var(--duration-slow) var(--ease) both;
  }
  .layer.first {
    animation: none;
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .shade {
    background: var(--glass-shade);
  }
  .panel-tint {
    background: var(--color-surface);
  }
</style>
