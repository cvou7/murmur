<script lang="ts">
  // Mixes: pick artists or songs, and Murmur fills a list that goes with
  // them. This is the list of them; an opened one is its own page (MixPage).
  import { useMenus } from "../lib/entitymenu.svelte";
  import Said from "./Said.svelte";
  import { onDestroy, onMount } from "svelte";
  import { get, put } from "../lib/api";
  import { discoverView, startMix, type MixSeed } from "../lib/discovery.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import Cover from "./Cover.svelte";
  import FolderCover from "./FolderCover.svelte";
  import MixPicker from "./MixPicker.svelte";
  import Switch from "./Switch.svelte";

  const library = useLibrary();

  interface Summary {
    id: number;
    name: string;
    count: number;
    covers: { src: string | null; track_id: number | null }[];
    /** Made and renewed by Murmur. */
    auto: boolean;
  }
  let list = $state<Summary[] | null>(null);
  let listError = $state<string | null>(null);
  /** Whether Murmur makes mixes on its own. */
  let autoOn = $state(true);
  let again: ReturnType<typeof setTimeout> | undefined;

  async function loadList() {
    clearTimeout(again);
    try {
      const r = await get<{ mixes: Summary[]; auto: boolean; refreshing: boolean }>("/api/discovery/mixes");
      list = r.mixes;
      autoOn = r.auto;
      listError = null;
      // Their songs and covers arrive as they're filled.
      if (r.refreshing) again = setTimeout(() => void loadList(), 2000);
    } catch (e) {
      listError = e instanceof Error ? e.message : String(e);
    }
  }

  onMount(() => void loadList());
  onDestroy(() => clearTimeout(again));

  const made = $derived(list?.filter((m) => m.auto) ?? []);
  const own = $derived(list?.filter((m) => !m.auto) ?? []);
  /** Each made mix's one picture: the first that no card before it shows. */
  const faces = $derived.by(() => {
    const used = new Set<string>();
    return new Map(
      made.map((m) => {
        const id = (c: Summary["covers"][number]) => c.src ?? `track:${c.track_id}`;
        const face = m.covers.find((c) => !used.has(id(c))) ?? m.covers[0];
        if (face) used.add(id(face));
        return [m.id, face];
      }),
    );
  });

  async function setAuto(on: boolean) {
    try {
      await put("/api/discovery/mixes/auto", { on });
      await loadList();
    } catch (e) {
      library.say(e);
    }
  }

  const pick = (seed: MixSeed) => void startMix(seed).catch((e) => library.say(e));

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

{#snippet cards(mixes: Summary[])}
  <div class="grid">
    {#each mixes as m (m.id)}
      {@const face = m.auto ? faces.get(m.id) : undefined}
      <button class="card" title={m.name} onclick={() => (discoverView.mix = m.id)} oncontextmenu={(e) => menus?.album(e, () => (discoverView.mix = m.id))}>
        {#if face}
          <!-- One picture with the name on it, so these aren't taken for each other or for the user's. -->
          <span class="art face">
            <Cover trackId={face.track_id} src={face.src} size="fill" />
            <span class="title">{m.name}</span>
          </span>
        {:else}
          <span class="art"><FolderCover covers={m.covers.map((c) => ({ track_id: c.track_id ?? 0, src: c.src ?? undefined }))} icon="playlist" size="fill" /></span>
          <span class="name">{m.name}</span>
        {/if}
        <span class="quiet tabular">{m.count ? `${m.count} ${m.count === 1 ? "song" : "songs"}` : "Not filled yet"}</span>
      </button>
    {/each}
  </div>
{/snippet}

  {#if listError}<p class="problem" role="alert"><Said text={listError} /></p>{/if}
  {#if list}
    <section class="made">
      <div class="made-head">
        <h2>Made for you</h2>
        <Switch checked={autoOn} onchange={(on) => void setAuto(on)}>Make mixes for me</Switch>
      </div>
      {#if made.length}
        <p class="quiet note">From what you listen to. New every Monday.</p>
        {@render cards(made)}
      {:else if autoOn}
        <p class="quiet note">These appear once your library has some artists in it.</p>
      {/if}
    </section>
  {/if}
  <section class="new">
    <h2>New mix</h2>
    <p class="quiet">Start from an artist or a song. You can add more once it's made, or use “Start a mix from this” in any song's menu.</p>
    <MixPicker onPick={pick} />
  </section>
  {#if own.length}
    <h2>Your mixes</h2>
    {@render cards(own)}
  {/if}

<style>
  h2 {
    margin: 0 0 var(--space-3);
    padding: 0 var(--space-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .new {
    margin-bottom: var(--space-6);
    padding: 0 var(--space-3);
  }
  .new h2 {
    padding: 0;
  }
  .made {
    margin-bottom: var(--space-6);
  }
  .made-head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding-right: var(--space-3);
  }
  .note {
    margin-top: 0;
    padding: 0 var(--space-3);
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .problem {
    color: var(--color-warning);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--card-width), 1fr));
    gap: var(--card-gap) var(--space-3);
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    padding: var(--space-3);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    text-align: left;
  }
  .card:hover {
    background: var(--color-surface-hover);
  }
  .art {
    display: flex;
    aspect-ratio: 1;
    overflow: hidden;
    border-radius: var(--radius-art);
  }
  .face {
    position: relative;
  }
  .title {
    position: absolute;
    inset: auto 0 0;
    padding: var(--space-6) var(--space-3) var(--space-3);
    overflow: hidden;
    overflow-wrap: anywhere;
    background: linear-gradient(transparent, var(--color-art-overlay) 45%);
    color: var(--color-on-overlay);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    text-shadow: var(--text-shadow-on-overlay);
  }
  .card .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--font-weight-medium);
  }
</style>
