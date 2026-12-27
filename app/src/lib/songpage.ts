// Where a library song's title leads: the album SoundCloud lists a SoundCloud
// song with no album of its own on, else the library's album or single page,
// else its artist. Null when there's nowhere to go (modules off, no artist).

import type { Artists } from "./artists.svelte";
import { libraryGo } from "./goto";
import { soundcloudAlbum, soundcloudSong } from "./pages";
import type { Track } from "./types";
import type { View } from "./view.svelte";

export function songPage(
  t: Pick<Track, "id" | "artist" | "album" | "source" | "title" | "source_url"> | null,
  view: View,
  artists: Artists | null,
): (() => void) | null {
  if (!t) return null;
  const go = libraryGo(t, view, artists);
  if (t.source === "soundcloud" && !t.album?.trim() && t.source_url && view.available.includes("release")) {
    const key = soundcloudSong(t.source_url);
    if (key)
      return () =>
        void soundcloudAlbum(key).then((to) => (to ? view.openRelease({ site: to.key.site, id: to.key.id, name: to.name }) : (go.album ?? go.artist)?.()));
  }
  return go.album ?? go.artist;
}
