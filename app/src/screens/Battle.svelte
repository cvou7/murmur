<script lang="ts">
  // A battle: two covers side by side, pick the one you like
  // more. Click a cover or press ← / →, ↓ skips the pair, ↑ switches which
  // one the preview plays, Ctrl+Z takes a pick back. The preview plays the
  // song from a third of the way in (an album plays one of its songs) and
  // stays out of the play log. Once the ranking has settled (or whenever
  // asked) the ranking shows, with suggested ratings to accept, tweak or
  // ignore: nothing is rated until "Apply".
  import Said from "../components/Said.svelte";
  import { onDestroy, untrack } from "svelte";
  import { ApiError, coverUrl, get } from "../lib/api";
  import {
    albumPreview,
    coverOf,
    preloadCovers,
    previewStart,
    resultItem,
    type BattleAlbum,
    type BattleItem,
    type BattleSong,
    type Battles,
    type BattleView,
  } from "../lib/battle.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlayer } from "../lib/player.svelte";
  import { formatRating, useRatings } from "../lib/ratings.svelte";
  import { releaseLine } from "../lib/pages";
  import type { ItemSpec, Release, SearchResult } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import Cover from "../components/Cover.svelte";
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import RatingBox from "../components/RatingBox.svelte";
  import Switch from "../components/Switch.svelte";

  let { view, battles, fallback }: { view: View; battles: Battles; fallback: () => void } = $props();
  const player = usePlayer();
  const library = useLibrary();
  // Null when the ratings module is off: a ranking, no suggested ratings.
  const ratings = useRatings();

  // svelte-ignore state_referenced_locally
  const id = view.battle?.id ?? null;
  let battle = $state<BattleView | null>(null);
  let failed = $state<string | null>(null);
  /** Picking, or looking at the ranking. */
  let mode = $state<"pick" | "ranking">("pick");
  /** Asked to go on past the point where the ranking settled. */
  let keepGoing = $state(false);
  /** A pick on its way to the backend; the covers wait for it. */
  let busy = $state(false);
  /** The side just picked, for the moment it takes to show it. */
  let won = $state<0 | 1 | null>(null);

  const PREVIEW_KEY = "strata.battle.preview";
  let previewOn = $state(player != null && localStorage.getItem(PREVIEW_KEY) !== "off");
  /** Which side the preview plays. */
  let side = $state<0 | 1>(0);
  /** Whether a preview of ours is what the player has now. */
  let previewing = false;

  async function load() {
    if (id == null) return fallback();
    try {
      battle = await battles.load(id);
      preloadCovers(battle.items, coverUrl);
      if (!battle.pair || battle.picks >= battle.target) mode = "ranking";
    } catch (e) {
      if (e instanceof ApiError && e.status === 404) return fallback();
      failed = e instanceof ApiError ? e.message : String(e);
    }
  }
  load();

  const pair = $derived(battle?.pair ?? null);
  const left = $derived(pair && battle ? battle.items[pair[0]] : null);
  const right = $derived(pair && battle ? battle.items[pair[1]] : null);
  const progress = $derived(battle ? Math.min(1, battle.picks / Math.max(1, battle.target)) : 0);
  const noun = $derived(battle?.kind === "albums" ? "albums" : "songs");

  // ----- Picking -----------------------------------------------------------

  async function choose(winner: 0 | 1 | null) {
    if (!battle || !pair || busy || mode !== "pick") return;
    busy = true;
    won = winner;
    const [a, b] = pair;
    const before = battle.picks;
    try {
      const [next] = await Promise.all([
        battles.pick(battle.id, a, b, winner == null ? null : pair[winner]),
        // Long enough to see which one won.
        new Promise((r) => setTimeout(r, winner == null ? 0 : 260)),
      ]);
      battle = next;
      side = 0;
      // The ranking shows once, when it settles, and when every pair is met.
      const settled = before < next.target && next.picks >= next.target;
      if (!next.pair || (settled && !keepGoing)) mode = "ranking";
    } catch (e) {
      library.say(e);
    } finally {
      won = null;
      busy = false;
    }
  }

  async function undo() {
    if (!battle || busy || battle.picks + battle.skips === 0) return;
    busy = true;
    try {
      battle = await battles.undo(battle.id);
      side = 0;
      mode = "pick";
    } catch (e) {
      library.say(e);
    } finally {
      busy = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (mode !== "pick" || e.altKey) return;
    const t = e.target as HTMLElement | null;
    if (t?.closest?.("input, textarea, select, [contenteditable='true']")) return;
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === "z") {
      e.preventDefault();
      undo();
      return;
    }
    if (mod || e.repeat) return;
    if (e.key === "ArrowLeft") choose(0);
    else if (e.key === "ArrowRight") choose(1);
    else if (e.key === "ArrowDown") choose(null);
    else if (e.key === "ArrowUp") side = side === 0 ? 1 : 0;
    else return;
    e.preventDefault();
  }

  /** Hovering a cover for a moment plays it. */
  let hoverTimer: ReturnType<typeof setTimeout> | undefined;
  function hover(s: 0 | 1) {
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => (side = s), 350);
  }
  function unhover() {
    clearTimeout(hoverTimer);
  }

  // ----- Preview -----------------------------------------------------------

  /** Albums' songs, fetched when an album first comes up. */
  let albumTracks = $state<Record<number, SearchResult[] | "failed">>({});
  /** "Another song": how many songs on an album were stepped past. */
  let albumSkip = $state<Record<number, number>>({});

  async function tracksOf(index: number, a: BattleAlbum): Promise<SearchResult[] | null> {
    const have = albumTracks[index];
    if (have === "failed") return null;
    if (have) return have;
    try {
      const r = await get<Release>(`/api/search/release?site=${a.page.site}&id=${encodeURIComponent(a.page.id)}`);
      albumTracks = { ...albumTracks, [index]: r.tracks };
      return r.tracks;
    } catch {
      albumTracks = { ...albumTracks, [index]: "failed" };
      return null;
    }
  }

  /** The song an album previews now. */
  function albumSong(index: number): SearchResult | null {
    const t = albumTracks[index];
    if (!t || t === "failed") return null;
    return albumPreview(t, (id) => ratings?.rating(id) ?? null, albumSkip[index] ?? 0);
  }

  /** What to play for an item, and from where. */
  async function previewOf(index: number, item: BattleItem): Promise<{ spec: ItemSpec; at: number } | null> {
    if (item.kind === "song") return item.spec ? { spec: item.spec, at: previewStart(item.duration) } : null;
    if (!(await tracksOf(index, item))) return null;
    const song = albumSong(index);
    if (!song) return null;
    const s = resultItem(song, item.page);
    return s.spec ? { spec: s.spec, at: previewStart(s.duration) } : null;
  }

  // Plays the side asked for, a moment after it settles, so picking fast
  // doesn't start a stream for every pair on the way.
  $effect(() => {
    if (!player || !previewOn || mode !== "pick" || !pair || !battle) return;
    const index = pair[side];
    const item = battle.items[index];
    void albumSkip[index];
    let stale = false;
    const t = setTimeout(async () => {
      const p = await untrack(() => previewOf(index, item));
      if (stale || !p) return;
      previewing = true;
      player.preview(p.spec, p.at);
    }, 200);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  });

  function setPreview(on: boolean) {
    previewOn = on;
    try {
      localStorage.setItem(PREVIEW_KEY, on ? "on" : "off");
    } catch {
      /* a nicety */
    }
    if (!on) stopPreview();
  }

  function stopPreview() {
    if (previewing && player?.playing) player.pause();
    previewing = false;
  }

  // Leaving the battle stops the preview; leaving the ranking too.
  $effect(() => {
    if (mode === "ranking") untrack(stopPreview);
  });
  onDestroy(() => {
    clearTimeout(hoverTimer);
    stopPreview();
  });

  /** Whether the side is the one playing right now. */
  function playingHere(s: 0 | 1): boolean {
    return previewOn && side === s && (player?.playing ?? false) && !(player?.view?.loading ?? false);
  }

  // ----- Ranking and suggested ratings -------------------------------------

  /** Suggested rating per item, and whether it's ticked to apply. */
  let suggested = $state<Record<number, number | null>>({});
  let apply = $state<Record<number, boolean>>({});
  let applying = $state(false);

  function ratingOf(item: BattleItem): number | null {
    return item.kind === "song" ? (ratings?.rating(item.track_id) ?? null) : null;
  }

  // Suggestions come again whenever the ranking does; the ones already
  // rated anchor them, so new ratings sit where the user's own would.
  $effect(() => {
    if (!ratings || mode !== "ranking" || !battle || battle.kind !== "songs") return;
    const b = battle;
    void ratings.version;
    const anchors = untrack(() =>
      b.items.flatMap((it, index) => {
        const r = ratingOf(it);
        return r == null ? [] : [{ index, rating: r }];
      }),
    );
    let stale = false;
    battles.suggest(b.id, anchors).then(
      (list) => {
        if (stale) return;
        const s: Record<number, number | null> = {};
        const on: Record<number, boolean> = {};
        list.forEach((v, i) => {
          s[i] = v;
          const now = untrack(() => ratingOf(b.items[i]));
          // Unrated songs are ticked; rated ones are left as they are.
          on[i] = now == null && b.ranking.some((r) => r.index === i && r.wins + r.losses > 0);
        });
        suggested = s;
        apply = on;
      },
      () => {},
    );
    return () => (stale = true);
  });

  const toApply = $derived(
    battle?.kind === "songs"
      ? Object.entries(apply)
          .filter(([i, on]) => on && suggested[Number(i)] != null)
          .map(([i]) => Number(i))
      : [],
  );

  async function applyRatings() {
    if (!battle || !ratings || !toApply.length || applying) return;
    applying = true;
    try {
      const songs = toApply.map((i) => ({ i, item: battle!.items[i] as BattleSong }));
      // Songs from the sites go into the library first; a rating belongs to a library song.
      const missing = songs.filter((s) => s.item.track_id == null && s.item.add);
      if (missing.length) {
        const added = await library.addMany(missing.map((s) => s.item.add!));
        added.forEach((t, n) => {
          if (t) missing[n].item.track_id = t.id;
        });
      }
      const each = songs
        .filter((s) => s.item.track_id != null)
        .map((s) => ({ track_id: s.item.track_id!, rating: suggested[s.i]! }));
      await ratings.setEach(each);
      library.say(`Rated ${each.length} ${each.length === 1 ? "song" : "songs"}.`);
    } catch (e) {
      library.say(e);
    } finally {
      applying = false;
    }
  }

  function goOn() {
    keepGoing = true;
    mode = "pick";
  }

  async function done() {
    if (battle) {
      try {
        await battles.finish(battle.id);
      } catch {
        /* it can be finished later */
      }
    }
    fallback();
  }

  function openAlbum(a: BattleAlbum) {
    view.openRelease({ site: a.page.site, id: a.page.id, name: a.title });
  }

  function subline(it: BattleItem): string {
    if (it.kind === "album") return [it.artist, it.year].filter(Boolean).join(" · ");
    return it.artist ?? "";
  }
</script>

<svelte:window onkeydown={onKey} />

<section class="battle">
  {#if failed}
    <p class="error"><Said text={failed} /></p>
  {:else if !battle}
    <div class="center"><Loading label="Loading the battle" /></div>
  {:else}
    <header>
      <div class="title">
        <span class="label">Battle</span>
        <h1>{battle.title}</h1>
      </div>
      <div class="actions">
        {#if mode === "pick"}
          {#if player}
            <Switch checked={previewOn} onchange={setPreview}>Preview</Switch>
          {/if}
          <button
            class="ghost icon"
            title="Take back the last pick (Ctrl+Z)"
            aria-label="Undo"
            disabled={busy || battle.picks + battle.skips === 0}
            onclick={undo}><Icon name="undo" size="sm" /></button
          >
          <button class="ghost" onclick={() => (mode = "ranking")} disabled={battle.picks === 0}>Ranking</button>
          <button class="ghost" onclick={fallback}>Stop</button>
        {:else}
          {#if battle.pair}
            <button class="ghost" onclick={goOn}>Keep going</button>
          {/if}
          <button class="primary" onclick={done}>Done</button>
        {/if}
      </div>
    </header>

    <div class="progress tabular" title="{battle.picks} of about {battle.target} picks">
      <div class="bar"><div class="fill" style:width="{progress * 100}%"></div></div>
      <span>{battle.picks} / {battle.target}</span>
    </div>

    {#if mode === "pick" && pair && left && right}
      <div class="arena">
        {#key `${pair[0]}-${pair[1]}`}
          <div class="pair">
            {#each [left, right] as item, s (s)}
              {@const index = pair[s]}
              {@const side_ = s as 0 | 1}
              <div class="fighter" class:won={won === side_} class:lost={won != null && won !== side_}>
                <button
                  class="art"
                  class:on={previewOn && side === side_}
                  aria-label="Pick {item.title}"
                  title="Pick this one ({s === 0 ? '←' : '→'})"
                  disabled={busy}
                  onclick={() => choose(side_)}
                  onpointerenter={() => hover(side_)}
                  onpointerleave={unhover}
                >
                  <Cover {...coverOf(item)} size="fill" />
                </button>
                <p class="name" title={item.title}>{item.title}</p>
                <p class="sub tabular">{subline(item)}</p>
                <p class="now">
                  {#if playingHere(side_)}
                    <span class="eq" aria-hidden="true"><span></span><span></span><span></span></span>
                    {#if item.kind === "album"}
                      <span class="song">{albumSong(index)?.title ?? ""}</span>
                      <button
                        class="link"
                        onclick={() => (albumSkip = { ...albumSkip, [index]: (albumSkip[index] ?? 0) + 1 })}
                        >Another song</button
                      >
                    {:else}
                      <span>Playing</span>
                    {/if}
                  {:else if previewOn && player}
                    <span class="faint">{side === side_ ? "" : "↑ to hear"}</span>
                  {/if}
                </p>
              </div>
              {#if s === 0}
                <span class="vs" aria-hidden="true">vs</span>
              {/if}
            {/each}
          </div>
        {/key}
        <div class="under">
          <button class="ghost" disabled={busy} onclick={() => choose(null)}>Skip this pair</button>
          <p class="keys">← → pick · ↓ skip · ↑ switch preview · Ctrl+Z undo</p>
        </div>
      </div>
    {:else}
      <div class="ranking">
        <p class="lead">
          {#if !battle.pair}
            Every pair met: this is your ranking.
          {:else if battle.picks >= battle.target}
            Your ranking has settled. Keep going to sharpen it.
          {:else}
            Your ranking so far, from {battle.picks} picks. It firms up as you go.
          {/if}
        </p>
        {#if ratings && battle.kind === "songs"}
          <div class="suggest">
            <p>
              Suggested ratings follow the ranking and line up with the ratings you already gave.
              Nothing changes until you apply them.
            </p>
            <button class="primary" disabled={!toApply.length || applying} onclick={applyRatings}>
              {toApply.length ? `Apply ${toApply.length} ${toApply.length === 1 ? "rating" : "ratings"}` : "Apply"}
            </button>
          </div>
        {/if}
        <ol>
          {#each battle.ranking as st, place (st.index)}
            {@const item = battle.items[st.index]}
            <li class="row">
              <span class="place tabular">{place + 1}</span>
              <span class="thumb">
                <Cover {...coverOf(item)} size="xs" />
              </span>
              <span class="names">
                {#if item.kind === "album"}
                  <button class="link strong" onclick={() => openAlbum(item)}>{item.title}</button>
                {:else}
                  <span class="strong">{item.title}</span>
                {/if}
                <span class="sub">{subline(item)}</span>
              </span>
              <span class="record tabular" title="{st.wins} won, {st.losses} lost">{st.wins}–{st.losses}</span>
              {#if ratings && item.kind === "song"}
                {@const now = ratingOf(item)}
                <span class="now-rating tabular" title="Your rating now">{now == null ? "–" : formatRating(now)}</span>
                <span class="arrow" aria-hidden="true">→</span>
                <span class="new-rating">
                  <RatingBox
                    value={suggested[st.index] ?? null}
                    label="Suggested rating for {item.title}"
                    onSave={(v) => {
                      suggested = { ...suggested, [st.index]: v };
                      apply = { ...apply, [st.index]: v != null };
                    }}
                  />
                </span>
                <Switch
                  checked={apply[st.index] ?? false}
                  title="Apply this rating"
                  onchange={(on) => (apply = { ...apply, [st.index]: on })}
                />
              {/if}
            </li>
          {/each}
        </ol>
      </div>
    {/if}
  {/if}
</section>

<style>
  .battle {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    padding: var(--space-6) var(--space-7);
  }
  .center {
    flex: 1;
    display: grid;
    place-items: center;
  }
  .error {
    color: var(--color-danger);
  }
  header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-5);
  }
  .title {
    min-width: 0;
  }
  .label {
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  h1 {
    margin: var(--space-1) 0 0;
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .actions {
    flex: none;
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .actions :global(.toggle) {
    margin-right: var(--space-3);
    font-size: var(--font-size-sm);
  }
  button {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
    transition:
      background var(--duration-fast) var(--ease),
      color var(--duration-fast) var(--ease);
  }
  button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .ghost {
    background: transparent;
    color: var(--color-text-secondary);
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .ghost.icon {
    width: var(--button-height);
    padding: 0;
    display: grid;
    place-items: center;
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .link {
    height: auto;
    padding: 0;
    background: none;
    border-radius: 0;
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-medium);
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }

  .progress {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin-top: var(--space-5);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .bar {
    flex: 1;
    height: var(--progress-height);
    border-radius: var(--radius-pill);
    background: var(--color-progress-track);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    border-radius: var(--radius-pill);
    background: var(--accent, var(--color-progress-fill));
    transition: width var(--duration-normal) var(--ease);
  }

  .arena {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-6);
    padding: var(--space-6) 0;
  }
  .pair {
    width: 100%;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    gap: var(--space-7);
    animation: rise var(--duration-normal) var(--ease);
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(var(--space-3));
    }
  }
  /* Full size when there's room; in a narrow panel both shrink together. */
  .fighter {
    flex: 0 1 var(--battle-art);
    min-width: 0;
    display: flex;
    flex-direction: column;
    transition:
      transform var(--duration-normal) var(--ease),
      opacity var(--duration-normal) var(--ease);
  }
  .fighter.won {
    transform: scale(var(--battle-win-scale));
  }
  .fighter.lost {
    transform: scale(var(--battle-lose-scale));
    opacity: var(--battle-lose-opacity);
  }
  .art {
    width: 100%;
    height: auto;
    aspect-ratio: 1;
    padding: 0;
    border-radius: var(--radius-md);
    overflow: hidden;
    background: var(--color-placeholder-art);
    box-shadow: var(--shadow-art);
    cursor: pointer;
  }
  .art :global(.cover) {
    width: 100%;
    height: 100%;
    transition: transform var(--duration-slow) var(--ease);
  }
  .art:hover:not(:disabled) :global(.cover) {
    transform: scale(var(--battle-win-scale));
  }
  .art:disabled {
    opacity: 1;
  }
  .name {
    margin: var(--space-4) 0 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-tight);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    margin: var(--space-2) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .now {
    min-height: var(--button-height);
    margin: var(--space-3) 0 0;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .now .song {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .now .link {
    flex: none;
    font-size: var(--font-size-sm);
  }
  .faint {
    color: var(--color-text-tertiary);
  }
  .eq {
    flex: none;
    display: inline-flex;
    align-items: flex-end;
    gap: var(--space-1);
    height: var(--battle-eq-height);
  }
  .eq span {
    width: var(--battle-eq-bar);
    height: 100%;
    border-radius: var(--radius-pill);
    background: var(--accent, var(--color-text));
    transform-origin: bottom;
    animation: eq var(--duration-bounce) var(--ease) infinite;
  }
  .eq span:nth-child(2) {
    animation-delay: calc(var(--duration-bounce) / -3);
  }
  .eq span:nth-child(3) {
    animation-delay: calc(var(--duration-bounce) / -1.5);
  }
  @keyframes eq {
    0%,
    100% {
      transform: scaleY(0.3);
    }
    50% {
      transform: scaleY(1);
    }
  }
  .vs {
    align-self: center;
    margin-top: calc(var(--battle-art) / -3);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
    color: var(--color-text-tertiary);
  }
  .under {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
  }
  .keys {
    margin: 0;
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
  }

  .ranking {
    margin-top: var(--space-6);
    max-width: var(--content-max);
  }
  .lead {
    margin: 0 0 var(--space-5);
    color: var(--color-text-secondary);
  }
  .suggest {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-5);
    margin-bottom: var(--space-5);
    padding: var(--space-4) var(--space-5);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-md);
  }
  .suggest p {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .suggest button {
    flex: none;
  }
  ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    height: var(--row-height);
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: 0 var(--space-3);
    border-radius: var(--radius-md);
  }
  .row:hover {
    background: var(--color-surface-hover);
  }
  .place {
    flex: none;
    width: var(--battle-rank-width);
    text-align: right;
    color: var(--color-text-tertiary);
  }
  .thumb {
    flex: none;
  }
  .names {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
  }
  .names > * {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .strong {
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .names .sub {
    margin: 0;
  }
  .record {
    flex: none;
    width: var(--battle-record-width);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
    text-align: right;
  }
  .now-rating {
    flex: none;
    width: var(--rating-width);
    text-align: right;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .arrow {
    flex: none;
    color: var(--color-text-tertiary);
  }
  .new-rating {
    flex: none;
    width: var(--rating-width);
  }
</style>
