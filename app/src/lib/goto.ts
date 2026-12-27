// "Go to artist" and "Go to album" for a library song: the song's first
// artist's library page, and its album's library page (the same pages the
// artist and album names in Songs link to). Both are null when the artists
// module is off, the song has no artist, or it has no album.

import type { Artists } from "./artists.svelte";
import { isLoose, localAlbumId, localSingleId } from "./pages";
import type { Track } from "./types";
import type { View } from "./view.svelte";

export interface Go {
  artist: (() => void) | null;
  album: (() => void) | null;
}

export function libraryGo(t: Pick<Track, "id" | "artist" | "album" | "source" | "title"> & { source_url?: string | null } | null, view: View, artists: Artists | null): Go {
  const first = t && artists ? artists.firstPage(t) : null;
  if (!t || !first) return { artist: null, album: null };
  const album = t.album;
  return {
    artist: () => view.openArtist({ ...first, name: t.artist }),
    album: album
      ? () => view.openRelease({ site: "local", id: localAlbumId(first.id, album), name: album })
      : isLoose(t)
        ? () => view.openRelease({ site: "local", id: localSingleId(first.id, t.id), name: t.title })
        : null,
  };
}
