<script lang="ts">
  // One song's copies: pick the one to keep, then Merge. A "maybe" has a
  // dashed frame and says what doesn't add up.
  import { factsText, filesToBin, lengthText, reasonText, type Copy, type Group } from "../lib/duplicates.svelte";
  import type { Player } from "../lib/player.svelte";
  import { formatRating, type Ratings } from "../lib/ratings.svelte";
  import { hasFile } from "../lib/track";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";

  let {
    group,
    keep,
    recycle,
    busy,
    player,
    ratings,
    lists,
    onKeep,
    onMerge,
    onNotSame,
  }: {
    group: Group;
    /** The copy picked to stay. */
    keep: number;
    /** Merging also sends the other files to the Recycle Bin. */
    recycle: boolean;
    busy: boolean;
    player: Player | null;
    ratings: Ratings | null;
    /** Names of the playlists each song is in. */
    lists: Record<number, string[]>;
    onKeep: (id: number) => void;
    onMerge: () => void;
    /** With a song: only that one isn't the same as the rest. */
    onNotSame: (id: number | null) => void;
  } = $props();

  const maybe = $derived(group.certainty === "maybe");
  const kept = $derived(group.songs.find((s) => s.track.id === keep));
  const others = $derived(group.songs.filter((s) => s.track.id !== keep));
  const note = $derived.by(() => {
    const files = others.filter((s) => hasFile(s.track)).length;
    if (!files) return null;
    if (kept && !hasFile(kept.track)) return "The copy you picked only streams. The other's file stays on your computer, but Murmur won't play it.";
    const going = recycle ? filesToBin(group, keep) : 0;
    if (going) return going === 1 ? "The other file goes to the Recycle Bin." : `${going} other files go to the Recycle Bin.`;
    return files === 1 ? "The other file stays on your computer." : "The other files stay on your computer.";
  });

  const playingId = $derived(player?.playing && player.current?.kind === "track" ? player.current.track_id : null);
  function play(id: number) {
    if (playingId === id) player?.toggle();
    else void player?.playTracks([id]);
  }

  function own(s: Copy): string {
    const id = s.track.id;
    const plays = player?.plays[id] ?? 0;
    const rating = ratings?.rating(id) ?? null;
    const l = lists[id] ?? [];
    return [
      rating != null ? `Rated ${formatRating(rating)}` : null,
      plays ? `${plays.toLocaleString()} ${plays === 1 ? "play" : "plays"}` : null,
      l.length === 1 ? `In ${l[0]}` : l.length ? `In ${l.length} playlists` : null,
    ]
      .filter(Boolean)
      .join(" · ");
  }
</script>

<li class="group" class:maybe aria-label={`Copies of ${group.songs[0].track.title}`}>
  <p class="why">{#if maybe}<Icon name="info" size="sm" />{/if}{reasonText(group.reason)}</p>
  <div role="radiogroup" aria-label="Copy to keep">
    {#each group.songs as s (s.track.id)}
      {@const t = s.track}
      {@const mine = own(s)}
      <div class="copy" class:kept={t.id === keep}>
        <label>
          <input type="radio" name={`keep-${group.songs[0].track.id}`} checked={t.id === keep} disabled={busy} onchange={() => onKeep(t.id)} />
          <Cover trackId={t.id} size="sm" />
          <span class="names">
            <span class="title" title={t.title}>{t.title}</span>
            <span class="line">{[t.artist ?? "No artist", t.album].filter(Boolean).join(" · ")}</span>
            <span class="line facts tabular" title={t.file_path}>{[lengthText(t.duration), factsText(s)].filter(Boolean).join(" · ")}</span>
            {#if mine}<span class="line tabular" title={(lists[t.id] ?? []).join(", ") || undefined}>{mine}</span>{/if}
          </span>
        </label>
        {#if group.songs.length > 2}
          <button class="text-button" disabled={busy} onclick={() => onNotSame(t.id)}>Not this one</button>
        {/if}
        {#if player}
          <button class="play" aria-label={playingId === t.id ? `Pause ${t.title}` : `Play ${t.title}`} title={playingId === t.id ? "Pause" : "Play"} onclick={() => play(t.id)}>
            <Icon name={playingId === t.id ? "pause" : "play"} size="sm" />
          </button>
        {/if}
      </div>
    {/each}
  </div>
  <div class="foot">
    <span class="note">{note ?? ""}</span>
    <button class="text-button" disabled={busy} onclick={() => onNotSame(null)}>Not duplicates</button>
    <button class="button" disabled={busy} onclick={onMerge}>Merge</button>
  </div>
</li>

<style>
  .group {
    padding: var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-surface-raised);
  }
  .maybe {
    border-style: dashed;
    background: none;
  }
  .why {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin: 0 0 var(--space-3);
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .maybe .why {
    color: var(--color-warning);
  }
  .copy {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3);
    border-radius: var(--radius-md);
  }
  .copy:hover {
    background: var(--color-surface-hover);
  }
  label {
    display: flex;
    flex: 1;
    align-items: center;
    gap: var(--space-4);
    min-width: 0;
    cursor: pointer;
  }
  input {
    flex: none;
    margin: 0;
    accent-color: var(--color-primary-bg);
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
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-medium);
  }
  .kept .title {
    color: var(--color-text);
  }
  .line {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .facts,
  .note {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .play {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--control-size);
    height: var(--control-size);
    border: none;
    border-radius: var(--radius-pill);
    background: none;
    color: var(--color-text-secondary);
    cursor: pointer;
  }
  .play:hover {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-5);
    margin-top: var(--space-3);
    padding: 0 var(--space-3);
  }
  .note {
    flex: 1;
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
    background: var(--color-surface-active);
  }
  .text-button {
    flex: none;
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
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
