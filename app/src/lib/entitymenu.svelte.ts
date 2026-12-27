// The right-click menu of anything that stands for a song, album, artist or
// playlist where the screen it's on doesn't build its own: covers, Now
// Playing, the queue, Stats, Discover. A song gets the same menu as anywhere.
// The shell draws it; components ask through `useMenus()`.

import { getContext, setContext } from "svelte";
import { divider, type MenuEntry, type MenuItem } from "../components/RowMenu.svelte";
import type { Artists } from "./artists.svelte";
import type { Battles } from "./battle.svelte";
import type { Later, PageToSave } from "./later.svelte";
import type { Library } from "./library.svelte";
import { openItem } from "./open";
import type { Player } from "./player.svelte";
import type { Playlists } from "./playlists.svelte";
import type { Privacy } from "./privacy.svelte";
import type { Ratings } from "./ratings.svelte";
import { queueSong, songMenu, type SongRef } from "./songmenu";
import type { ArtistKey } from "./types";

export interface MenuParts {
  player: Player | null;
  library: Library;
  playlists: Playlists | null;
  later: Later | null;
  ratings: Ratings | null;
  privacy: Privacy | null;
  battles: Battles | null;
  artists: Artists | null;
  onArtist?: (a: ArtistKey, name: string | null) => void;
  onRelease?: (k: ArtistKey, title: string | null) => void;
}

/** A site artist's or release's own web page. */
export function sitePage({ site, id }: ArtistKey): string | null {
  if (site === "youtube") return id.startsWith("UC") ? `https://music.youtube.com/channel/${id}` : `https://music.youtube.com/browse/${id}`;
  if (site === "soundcloud" && /^[\w\-/]+$/.test(id)) return `https://soundcloud.com/${id}`;
  return null;
}

export class EntityMenus {
  open = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  #parts: MenuParts;

  constructor(parts: MenuParts) {
    this.#parts = parts;
  }

  #at(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    return { x: e.clientX, y: e.clientY };
  }

  #show(at: { x: number; y: number }, items: MenuEntry[]) {
    if (items.length) this.open = { ...at, items };
  }

  async song(e: MouseEvent, ref: SongRef, end: MenuItem[] = []) {
    const at = this.#at(e);
    const { onArtist, onRelease, library, battles: _, artists, ...parts } = this.#parts;
    const song = await queueSong(ref, library);
    const artist = ref.pages?.artist ?? (song.trackId != null ? artists?.firstPage({ id: song.trackId }) : null);
    const release = ref.pages?.release;
    this.#show(
      at,
      songMenu([song], {
        ...parts,
        library,
        artist: onArtist && artist ? () => onArtist(artist, ref.artist ?? null) : null,
        album: onRelease && release ? () => onRelease(release, null) : null,
        end,
      }),
    );
  }

  artist(e: MouseEvent, page: ArtistKey, open: () => void) {
    const link = openItem(sitePage(page), (x) => this.#parts.library.say(x));
    this.#show(this.#at(e), [{ label: "Open", run: open }, ...(link ? [link] : [])]);
  }

  /** `open` is null on the album's own page. */
  album(e: MouseEvent, open: (() => void) | null, page?: Omit<PageToSave, "kind">) {
    const { later, battles } = this.#parts;
    const items: MenuEntry[] = open ? [{ label: "Open", run: open }] : [];
    if (page && page.site !== "local") {
      if (battles && page.release_kind !== "single") {
        items.push({ label: "Battle its songs", run: () => void battles.askRelease({ site: page.site, id: page.id }, page.title) });
      }
      if (later) items.push(divider, later.pageItem({ ...page, kind: "release" }));
      const link = openItem(sitePage(page), (x) => this.#parts.library.say(x));
      if (link) items.push(divider, link);
    }
    this.#show(this.#at(e), items);
  }

  playlist(e: MouseEvent, p: { id: number; name: string }, open: () => void) {
    const { battles, playlists } = this.#parts;
    const items: MenuEntry[] = [{ label: "Open", run: open }];
    if (battles && playlists) items.push({ label: "Battle", run: () => void battles.askList(playlists, { playlist: p.id, name: p.name }) });
    this.#show(this.#at(e), items);
  }
}

const KEY = Symbol("menus");

export function provideMenus(m: EntityMenus) {
  setContext(KEY, m);
}

/** Null outside the shell (a component on its own in a test). */
export function useMenus(): EntityMenus | null {
  return getContext<EntityMenus | undefined>(KEY) ?? null;
}
