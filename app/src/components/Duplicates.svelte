<script lang="ts">
  // Duplicates, on Clean up's tabs. Three lists, one
  // shown at a time (`part`); the page around it opens and closes the data.
  //   Same song       surely the same song: Merge each, or Merge all.
  //   Possible matches  something doesn't add up: only one at a time.
  //   Music videos    songs saved by their video: swap for the song itself.
  // Two checks run only when asked: comparing the files by sound, and asking
  // YouTube Music about saved links. Everything here can be undone.
  import Said from "./Said.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Cover from "./Cover.svelte";
  import DuplicateGroup from "./DuplicateGroup.svelte";
  import Loading from "./Loading.svelte";
  import Switch from "./Switch.svelte";
  import { filesToBin, lengthText, type Duplicates, type Group } from "../lib/duplicates.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import type { Player } from "../lib/player.svelte";
  import type { Playlists } from "../lib/playlists.svelte";
  import type { Ratings } from "../lib/ratings.svelte";

  let {
    part,
    duplicates,
    player,
    ratings,
    playlists,
  }: { part: "copies" | "maybe" | "videos"; duplicates: Duplicates; player: Player | null; ratings: Ratings | null; playlists: Playlists | null } = $props();

  const library = useLibrary();

  /** Groups drawn at once; the rest come with "Show more". */
  const PAGE = 50;
  /** Songs asked about at once. */
  const CHUNK = 200;

  const sure = $derived((duplicates.groups ?? []).filter((g) => g.certainty === "sure"));
  const maybe = $derived((duplicates.groups ?? []).filter((g) => g.certainty === "maybe"));
  const sound = $derived(duplicates.status?.sound ?? null);
  const videos = $derived(duplicates.status?.videos ?? null);
  /** Swapped together: only the same title on the same artist page. */
  const swappable = $derived(duplicates.videos.filter((v) => v.song.how === "same_artist" && !v.have));
  let sureShown = $state(PAGE);
  let maybeShown = $state(PAGE);
  let busy = $state(false);
  let asking = $state<"merge" | "swap" | null>(null);
  /** Merging sends the other files to the Recycle Bin too. Off each time the
   *  page opens, and every merge that would delete a file asks first. */
  let recycle = $state(false);
  /** The one group being asked about. */
  let askingOne = $state<Group | null>(null);

  /** The copy picked in a group, when it isn't the suggested one. */
  let picked = $state<Record<string, number>>({});
  const key = (g: Group) => g.songs.map((s) => s.track.id).join("-");
  const keepOf = (g: Group) => picked[key(g)] ?? g.keep;
  const pick = (g: Group) => ({
    keep: keepOf(g),
    merge: g.songs.map((s) => s.track.id).filter((id) => id !== keepOf(g)),
  });
  const going = (list: Group[]) => (recycle ? list.reduce((n, g) => n + filesToBin(g, keepOf(g)), 0) : 0);
  const files = (n: number) => (n === 1 ? "1 file" : `${n.toLocaleString()} files`);
  /** Whether any merge here could leave a file behind: else there's nothing to switch. */
  const canRecycle = $derived((part === "maybe" ? maybe : sure).some((g) => g.songs.some((s) => filesToBin(g, s.track.id) > 0)));
  const ids = (g: Group) => g.songs.map((s) => s.track.id);

  let lists = $state<Record<number, string[]>>({});
  $effect(() => {
    const all = (duplicates.groups ?? []).flatMap(ids);
    if (!playlists || !all.length) return;
    let gone = false;
    void (async () => {
      const next: Record<number, string[]> = {};
      try {
        for (let i = 0; i < all.length; i += CHUNK) {
          const m = await playlists.membership(all.slice(i, i + CHUNK));
          for (const [id, l] of Object.entries(m)) next[Number(id)] = l.map((p) => p.name);
        }
      } catch {
        /* extra: the copies are listed without their playlists */
      }
      if (!gone) lists = next;
    })();
    return () => (gone = true);
  });

  async function run(fn: () => Promise<unknown>) {
    if (busy) return;
    busy = true;
    try {
      await fn();
    } finally {
      busy = false;
    }
  }

  function notSame(g: Group, one: number | null) {
    return one == null ? duplicates.notSame(ids(g)) : duplicates.notSame(ids(g).filter((id) => id !== one), one);
  }

  function answer(yes: boolean) {
    const what = asking;
    asking = null;
    if (!yes) return;
    if (what === "merge") void run(() => duplicates.merge(sure.map(pick), going(sure) > 0));
    else if (what === "swap") void run(() => duplicates.swap(swappable.map((v) => v.track.id)));
  }

  function mergeOne(g: Group) {
    if (going([g])) askingOne = g;
    else void run(() => duplicates.merge([pick(g)]));
  }

  function answerOne(yes: boolean) {
    const g = askingOne;
    askingOne = null;
    if (yes && g) void run(() => duplicates.merge([pick(g)], true));
  }

  const songs = (n: number) => `${n.toLocaleString()} ${n === 1 ? "song" : "songs"}`;
</script>

{#snippet recycleSwitch()}
  <div class="recycle" class:off={!canRecycle}>
    <Switch bind:checked={recycle} disabled={!canRecycle}>Also send the other files to the Recycle Bin</Switch>
    <p class="lede">
      {!canRecycle
        ? "Not needed here: merging these leaves no spare file on your computer."
        : recycle
          ? "Undo brings them back. Copies stay if the one you keep only streams."
          : `They stay on your computer${library.listsLeftovers ? ", and Missing & leftover lists them" : ""}.`}
    </p>
  </div>
{/snippet}

{#snippet groupList(list: Group[], shown: number)}
  <ul>
    {#each list.slice(0, shown) as g (key(g))}
      <DuplicateGroup
        group={g}
        keep={keepOf(g)}
        {recycle}
        {busy}
        {player}
        {ratings}
        {lists}
        onKeep={(id) => (picked = { ...picked, [key(g)]: id })}
        onMerge={() => mergeOne(g)}
        onNotSame={(one) => run(() => notSame(g, one))}
      />
    {/each}
  </ul>
{/snippet}

<section class="duplicates">
  {#if duplicates.error}
    <p class="error" role="alert"><Said text={duplicates.error} /></p>
  {:else if !duplicates.groups}
    <Loading />
  {:else}
    {#if part !== "videos" && sound && (sound.waiting > 0 || sound.running)}
      <div class="check">
        <div>
          <h3>Compare by sound</h3>
          <p class="lede tabular">
            {#if sound.running}
              Listening to your files: {sound.done.toLocaleString()} of {sound.total.toLocaleString()}
            {:else if sound.available}
              Listens to {songs(sound.waiting)} on your computer to find copies with different names. It only reads the files, and you can keep using Murmur meanwhile.
            {:else}
              Comparing by sound needs ffmpeg, which wasn't found.
            {/if}
          </p>
          {#if sound.error}<p class="error" role="alert"><Said text={sound.error} /></p>{/if}
        </div>
        {#if sound.running}
          <Loading />
          <button class="button" onclick={() => duplicates.listen(false)}>Stop</button>
        {:else if sound.available}
          <button class="button" onclick={() => duplicates.listen(true)}>Compare</button>
        {/if}
      </div>
    {/if}

    {#if part !== "videos" && !sure.length && !maybe.length}
      <p class="none">No song is in your library twice{sound?.available && sound.waiting > 0 ? ", going by names and links" : ""}.</p>
    {/if}

    {#if part === "copies" && sure.length}
      <div class="part">
        <div class="part-head">
          <div>
            <p class="lede">The same song saved more than once, on any site or in your files. Pick the copy to keep: the best one is picked already. Merging brings plays, ratings and playlists together.</p>
          </div>
          {#if sure.length > 1}
            <button class="button" disabled={busy} onclick={() => (asking = "merge")}>Merge all {sure.length.toLocaleString()}</button>
          {/if}
        </div>
        {@render recycleSwitch()}
        {@render groupList(sure, sureShown)}
        {#if sure.length > sureShown}
          <button class="text-button more" onclick={() => (sureShown += PAGE)}>Show more</button>
        {/if}
      </div>
    {/if}

    {#if part === "maybe" && maybe.length}
      <div class="part">
        <p class="lede">These could be the same song, but something doesn't match. Play them and decide. Merge all never includes these.</p>
        {@render recycleSwitch()}
        {@render groupList(maybe, maybeShown)}
        {#if maybe.length > maybeShown}
          <button class="text-button more" onclick={() => (maybeShown += PAGE)}>Show more</button>
        {/if}
      </div>
    {/if}

    {#if part === "videos"}
      <div class="part">
        <div class="part-head">
          <div>
            <p class="lede tabular">
              {#if videos?.running}
                Asking YouTube Music: {videos.done.toLocaleString()} of {videos.total.toLocaleString()}
              {:else}
                Songs you saved from their music video, which can have intros or talking. Swap the link for the song itself: it stays the same song in your library.
              {/if}
            </p>
            {#if videos?.error}<p class="error" role="alert"><Said text={videos.error} /></p>{/if}
          </div>
          {#if videos?.running}
            <Loading />
            <button class="button" onclick={() => duplicates.checkVideos(false)}>Stop</button>
          {:else}
            {#if (videos?.waiting ?? 0) > 0}
              <button class="button" onclick={() => duplicates.checkVideos(true)}>Check {songs(videos!.waiting)}</button>
            {/if}
            {#if swappable.length > 1}
              <button class="button" disabled={busy} onclick={() => (asking = "swap")}>Swap all {swappable.length.toLocaleString()}</button>
            {/if}
          {/if}
        </div>
        {#if !duplicates.videos.length && !videos?.running && !videos?.waiting}
          <p class="none">No song in your library plays from its music video.</p>
        {/if}
        <ul>
          {#each duplicates.videos as v (v.track.id)}
            <li class="video" class:maybe={v.song.how === "search"}>
              <div class="side">
                <Cover trackId={v.track.id} size="sm" />
                <div class="names">
                  <span class="title" title={v.track.title}>{v.track.title}</span>
                  <span class="line tabular">{["Video", lengthText(v.track.duration)].filter(Boolean).join(" · ")}</span>
                </div>
              </div>
              <span class="arrow" aria-hidden="true">→</span>
              <div class="side">
                <Cover src={v.song.cover_url} size="sm" />
                <div class="names">
                  <span class="title" title={v.song.title}>{v.song.title}</span>
                  <span class="line tabular">{[v.song.artists.join(", "), v.song.album, lengthText(v.song.duration)].filter(Boolean).join(" · ")}</span>
                  <span class="line why">
                    {v.have ? "In your library too" : v.song.how === "same_artist" ? "Same title and artist" : "Similar, so check it"}
                  </span>
                </div>
              </div>
              <div class="actions">
                <button class="text-button" disabled={busy} onclick={() => run(() => duplicates.keepVideo(v.track.id))}>Keep the video</button>
                {#if v.have}
                  {@const have = v.have.id}
                  <button class="button" disabled={busy} onclick={() => run(() => duplicates.merge([{ keep: have, merge: [v.track.id] }]))}>Merge</button>
                {:else}
                  <button class="button" disabled={busy} onclick={() => run(() => duplicates.swap([v.track.id]))}>Swap</button>
                {/if}
              </div>
            </li>
          {/each}
        </ul>
      </div>
    {/if}
  {/if}
</section>

{#if askingOne}
  {@const n = going([askingOne])}
  <ConfirmDialog
    title={n === 1 ? "Merge and delete the other file?" : `Merge and delete ${files(n)}?`}
    note={`The songs become one, and ${n === 1 ? "the file you're not keeping goes" : "the files you're not keeping go"} to the Recycle Bin. Undo (Ctrl+Z) takes back both.`}
    confirm="Merge and delete"
    onAnswer={answerOne}
  />
{:else if asking === "merge" && going(sure)}
  <ConfirmDialog
    title={`Merge copies of ${songs(sure.length)} and delete ${files(going(sure))}?`}
    note="Each keeps the copy picked in the list, and the other files go to the Recycle Bin. The ones under Possible matches aren't touched, and Undo takes it all back in one step."
    confirm="Merge all and delete"
    onAnswer={answer}
  />
{:else if asking === "merge"}
  <ConfirmDialog
    title={`Merge copies of ${songs(sure.length)}?`}
    note="Each keeps the copy picked in the list. The ones under Possible matches aren't touched, no file is deleted, and Undo takes it all back in one step."
    confirm="Merge all"
    tone="primary"
    onAnswer={answer}
  />
{:else if asking === "swap"}
  <ConfirmDialog
    title={`Swap ${swappable.length.toLocaleString()} music videos for their songs?`}
    note="Only the ones with the same title, artist and about the same length. Undo takes it all back in one step."
    confirm="Swap all"
    tone="primary"
    onAnswer={answer}
  />
{/if}

<style>
  h3 {
    margin: 0;
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-medium);
  }
  .lede {
    max-width: var(--about-width);
    margin: var(--space-1) 0 0;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .duplicates > :first-child {
    margin-top: 0;
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    margin-top: var(--space-5);
  }
  .check > div:first-child,
  .part-head > div:first-child {
    flex: 1 1 var(--list-search-width);
  }
  .none {
    margin: var(--space-5) 0 0;
    color: var(--color-text-secondary);
  }
  .part {
    margin-top: var(--space-5);
  }
  .recycle {
    margin-top: var(--space-4);
  }
  .part-head {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-4);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    margin: var(--space-4) 0 0;
    padding: 0;
    list-style: none;
  }
  .video {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-5);
    padding: var(--space-4) var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-surface-raised);
  }
  .video.maybe {
    border-style: dashed;
    background: none;
  }
  .side {
    display: flex;
    flex: 1 1 var(--art-md);
    align-items: center;
    gap: var(--space-4);
    min-width: 0;
  }
  .names {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }
  .title,
  .line {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .line {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .why {
    white-space: normal;
    color: var(--color-text-tertiary);
  }
  .maybe .why {
    color: var(--color-warning);
  }
  .arrow {
    flex: none;
    color: var(--color-text-tertiary);
  }
  .actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--space-4);
    margin-left: auto;
  }
  .button {
    flex: none;
    padding: var(--space-2) var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    cursor: pointer;
  }
  .button:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .text-button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-sm);
    cursor: pointer;
  }
  .text-button:hover:not(:disabled) {
    color: var(--color-text);
    text-decoration: underline;
  }
  .more {
    margin-top: var(--space-4);
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .error {
    margin: var(--space-2) 0 0;
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
</style>
