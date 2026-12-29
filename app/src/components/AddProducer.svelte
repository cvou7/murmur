<script lang="ts">
  // Saying who produced a song, by hand: a producer the library already has,
  // someone on MusicBrainz (which settles who is meant when several people go
  // by the name), or just the name as typed. Undo takes it back.
  import ArtistPicker, { type PickedArtist } from "./ArtistPicker.svelte";
  import { nameKey, useArtists } from "../lib/artists.svelte";
  import type { SongCreditsStore } from "../lib/songcredits.svelte";

  let { store }: { store: SongCreditsStore } = $props();
  // Null when the artists module is off: only the library's producers then.
  const artists = useArtists();
  const ask = $derived(store.adding!);
  const title = $derived(ask.ids.length === 1 ? "Add a producer" : `Add a producer to ${ask.ids.length} songs`);

  function names(q: string): string[] {
    const k = nameKey(q);
    if (!k) return [];
    const all = new Map<string, string>();
    for (const n of [...store.producers.map((p) => p.name), ...Object.values(artists?.credits ?? {}).flat()]) {
      if (nameKey(n).includes(k) && !all.has(nameKey(n))) all.set(nameKey(n), n);
    }
    return [...all.entries()]
      .sort(([x], [y]) => Number(y.startsWith(k)) - Number(x.startsWith(k)) || x.localeCompare(y))
      .map(([, n]) => n);
  }

  function picked(p: PickedArtist) {
    const { ids } = ask;
    store.adding = null;
    void store.addProducer(ids, p.name, p.site === "musicbrainz" ? p.id : null);
  }
</script>

<ArtistPicker
  at={ask}
  {title}
  placeholder="Producer's name"
  sources={artists ? ["local", "musicbrainz"] : ["local"]}
  libraryNames={names}
  asTyped
  onPick={picked}
  onClose={() => (store.adding = null)}
/>
