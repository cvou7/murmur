<script lang="ts">
  import { useMenus } from "../lib/entitymenu.svelte";
  import { openItem } from "../lib/open";
  import { sitePage } from "../lib/entitymenu.svelte";
  import { menuAt } from "../lib/menuat";
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { recentArtistPages } from "../lib/recent";
  import { hasFile, trackArt } from "../lib/track";
  import Skeleton from "../components/Skeleton.svelte";
  // An artist's page : a wide header that fades into
  // the page, Play and Shuffle, popular songs, the full discography, videos,
  // related artists and the artist's description. Each section loads on its
  // own, so a slow discography list never holds up the header.
  //
  // One artist, several sources: the library (their songs here), YouTube
  // Music and SoundCloud. A gray row of icons under the name shows the ones
  // that exist and swaps the content in place. Who the artist is (links,
  // other names, genres) comes from the artists module, only when certain.
  //
  // Someone who produced library songs has those here too, under their own
  // songs. A pure producer's page is only that.
  import { untrack } from "svelte";
  import { openLink, openPage, siteOf } from "../lib/open";
  import { loadTotals } from "../lib/albumcounts.svelte";
  import { ApiError, get } from "../lib/api";
  import { usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { artistPicture, useLater } from "../lib/later.svelte";
  import { filterReleases, localAlbumId, localReleaseLine, localSingleId, rowSpec, trackRow, type DiscographyFilter } from "../lib/pages";
  import { blankSpec } from "../lib/autorules";
  import { useBattles } from "../lib/battle.svelte";
  import { useAutoPlaylists } from "../lib/autoplaylists.svelte";
  import { useSongCredits, type Produced } from "../lib/songcredits.svelte";
  import { nameKey, useArtists, yourPlays, type ArtistNumbers, type Identity, type LocalArtist } from "../lib/artists.svelte";
  import type { Artist, ArtistKey, ArtistRef, Discography, ItemSpec, PageSite, SearchResult, Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import TrackList from "../components/TrackList.svelte";
  import ReleaseCard from "../components/ReleaseCard.svelte";
  import ArtistCard from "../components/ArtistCard.svelte";
  import ProducerCards from "../components/ProducerCards.svelte";
  import Cover from "../components/Cover.svelte";
  import LinkName from "../components/LinkName.svelte";
  import Icon from "../components/Icon.svelte";
  import SiteIcon from "../components/SiteIcon.svelte";
  import RowMenu, { type MenuEntry } from "../components/RowMenu.svelte";
  import ArtistPicker, { pickedUrl, type PickedArtist } from "../components/ArtistPicker.svelte";
  import { useScrobbling } from "../lib/scrobbling.svelte";
  import { formatRating, scoreText, useRatings, type ArtistScore } from "../lib/ratings.svelte";

  let { view, searchOn = true }: { view: View; searchOn?: boolean } = $props();
  const player = usePlayer();
  const library = useLibrary();
  // Null when the listen-later module is off: no bookmark then.
  const later = useLater();
  // Null when the artists module is off: site pages only, with no library pages.
  const artists = useArtists();
  // Null when the song credits module is off: nothing about producing then.
  const songCredits = useSongCredits();
  const autos = useAutoPlaylists();

  type Slot<T> = { state: "loading" } | { state: "done"; data: T } | { state: "error"; message: string };

  let artist = $state<Slot<Artist>>({ state: "loading" });
  let discography = $state<Slot<Discography>>({ state: "loading" });
  let related = $state<Slot<ArtistRef[]>>({ state: "loading" });
  let uploads = $state<Slot<SearchResult[]> | null>(null);
  let filter = $state<DiscographyFilter>("all");
  let localFilter = $state<DiscographyFilter>("all");
  let morePopular = $state(false);
  let allUploads = $state(false);
  let allRelated = $state(false);
  let fullAbout = $state(false);
  let allSongs = $state(false);
  let allProduced = $state(false);

  const page = $derived(view.page);
  /** An "also known as" name with no page of its own yet: only who it is. */
  const onlyNamed = $derived(page?.site === "musicbrainz" || page?.site === "discogs");
  /** The page shows a site's artist page (YouTube Music or SoundCloud). */
  const onSite = $derived(page?.site === "youtube" || page?.site === "soundcloud");
  const fromLibrary = $derived(page?.site === "local");
  const q = $derived(page && onSite ? `site=${page.site}&id=${encodeURIComponent(page.id)}` : "");

  function message(e: unknown): string {
    return e instanceof ApiError ? e.message : String(e);
  }

  async function load<T>(path: string, set: (s: Slot<T>) => void, key: string, quiet = false) {
    if (!quiet) {
      // Seen lately: show it now, and refresh it quietly behind.
      const seen = recentArtistPages.get(path) as T | undefined;
      if (seen !== undefined) {
        set({ state: "done", data: seen });
        quiet = true;
      } else {
        set({ state: "loading" });
      }
    }
    try {
      const data = await get<T>(path);
      recentArtistPages.set(path, data);
      if (key === q) set({ state: "done", data });
    } catch (e) {
      if (key === q && !quiet) set({ state: "error", message: message(e) });
    }
  }

  // A new artist loads every section at once.
  $effect(() => {
    const key = q;
    void page?.id;
    filter = "all";
    localFilter = "all";
    allProduced = false;
    // What was opened out on this page is opened out again, so the scroll
    // position it's returned to is the same place.
    const open = kept<boolean[]>(`artist-open:${key}`) ?? [];
    [morePopular, allUploads, allRelated, fullAbout, allSongs, allAka] = [0, 1, 2, 3, 4, 5].map((i) => open[i] ?? false);
    const picked = kept<DiscographyFilter[]>(`artist-filter:${key}`);
    if (picked) [filter, localFilter] = picked;
    openFor = key;
    if (!key || !page) return;
    load<Artist>(`/api/search/artist?${key}`, (s) => (artist = s), key);
    load<Discography>(`/api/search/artist/releases?${key}`, (s) => (discography = s), key);
    load<{ artists: ArtistRef[] }>(
      `/api/search/artist/related?${key}`,
      (s) => (related = s.state === "done" ? { state: "done", data: s.data.artists ?? [] } : s),
      key,
    );
    if (page.site === "soundcloud") {
      load<{ tracks: SearchResult[] }>(
        `/api/search/artist/tracks?${key}`,
        (s) => (uploads = s.state === "done" ? { state: "done", data: s.data.tracks ?? [] } : s),
        key,
      );
    } else {
      uploads = null;
    }
  });

  /** The page the opened-out sections belong to. */
  let openFor = "";
  $effect(() => {
    const open = [morePopular, allUploads, allRelated, fullAbout, allSongs, allAka];
    const picked = [filter, localFilter];
    if (!openFor) return;
    keep(`artist-open:${openFor}`, open);
    keep(`artist-filter:${openFor}`, picked);
  });

  // When the library changes, the songs are asked again quietly; the backend
  // answers from memory with fresh library marks.
  let seenVersion = library.version;
  $effect(() => {
    const v = library.version;
    if (v === seenVersion) return;
    seenVersion = v;
    const key = q;
    if (!key) return;
    if (artist.state === "done") load<Artist>(`/api/search/artist?${key}`, (s) => (artist = s), key, true);
    if (uploads?.state === "done") {
      load<{ tracks: SearchResult[] }>(
        `/api/search/artist/tracks?${key}`,
        (s) => (uploads = s.state === "done" ? { state: "done", data: s.data.tracks ?? [] } : s),
        key,
        true,
      );
    }
  });

  const a = $derived(onSite && artist.state === "done" ? artist.data : null);

  // ----- Who the artist is -----------------------------------

  /** A page's key, as the identity's sources name it. */
  const keyOf = (site: PageSite, id: string) => `${site}:${site === "local" ? nameKey(id) : id}`;
  const pageKey = $derived(page ? keyOf(page.site, page.id) : "");
  let identity = $state<Identity | null>(null);
  let identityLoading = $state(false);
  /** The pages the identity covers: switching between them keeps it. */
  let identityKeys: string[] = [];

  function keysOf(i: Identity, origin: string): string[] {
    const s = i.sources;
    return [
      origin,
      ...i.local_names.map((n) => keyOf("local", n)),
      ...(s.youtube ? [keyOf("youtube", s.youtube)] : []),
      ...(s.soundcloud ? [keyOf("soundcloud", s.soundcloud)] : []),
    ];
  }

  /** `again`: the user asked, so ListenBrainz is asked again too. */
  function askIdentity(fresh: boolean, again = false) {
    const p = page;
    const k = pageKey;
    if (!p || !artists) return;
    identityLoading = true;
    // The saved sources show at once; the sites are asked behind them.
    if (!fresh && !artists.knows(p.site, p.id)) {
      artists.identity(p.site, p.id, p.name, false, true).catch(() => {});
    }
    artists
      .identity(p.site, p.id, p.name, fresh)
      .then((i) => {
        if (again && pageKey === k) askNumbers(i, true);
      })
      .catch((e) => {
        if (pageKey === k && fresh) library.say(e);
      })
      .finally(() => {
        if (pageKey === k) identityLoading = false;
      });
  }

  // The user's links or other names changed (here, or by Undo): ask again.
  let seenChange = artists?.changed ?? 0;
  $effect(() => {
    const n = artists?.changed ?? 0;
    if (n === seenChange) return;
    seenChange = n;
    untrack(() => askIdentity(false));
  });

  $effect(() => {
    const k = pageKey;
    if (!k || !artists) {
      identity = null;
      return;
    }
    untrack(() => {
      if (identity && identityKeys.includes(k)) return;
      identity = null;
      askIdentity(false);
    });
  });

  // What's known so far, the same as Now Playing's card shows.
  $effect(() => {
    const who = page && artists?.who(page.site, page.id);
    if (!who) return;
    identity = who;
    identityKeys = keysOf(who, pageKey);
  });

  // ----- What they produced in the library -------------------------------

  /** Who to ask about: the page's own person, by every name and ID known. */
  const producedWho = $derived.by(() => {
    if (!page || !artists || !songCredits?.enabled) return null;
    const who = identity && identityKeys.includes(pageKey) ? identity : null;
    if (!who && identityLoading) return null;
    const mbids = [page.site === "musicbrainz" ? page.id : null, who?.mbid, ...(who?.old_mbids ?? [])];
    const names =
      localNames ?? [...(who?.local_names ?? []), ...(who?.mbid || page.site === "musicbrainz" ? [who?.name ?? page.name] : [])];
    return {
      names: [...new Set(names.filter((n): n is string => !!n))],
      mbids: [...new Set(mbids.filter((m): m is string => !!m))],
    };
  });
  const producedKey = $derived(producedWho ? JSON.stringify(producedWho) : "");
  let produced = $state.raw<Produced | null>(null);
  /** What `produced` answers; the page it was asked for. */
  let producedFor = $state("");
  let producedOn = "";
  $effect(() => {
    const k = producedKey;
    const on = pageKey;
    void library.version;
    void songCredits?.version;
    // Another person's songs never stay up while this page's are asked for.
    if (on !== producedOn) {
      producedOn = on;
      produced = null;
      producedFor = "";
    }
    const who = untrack(() => producedWho);
    if (!k || !who || !songCredits) return;
    let stale = false;
    const done = (p: Produced | null) => {
      if (stale) return;
      produced = p;
      producedFor = k;
    };
    if (!who.names.length && !who.mbids.length) return done(null);
    songCredits.produced(who.names, who.mbids).then(done, () => done(null));
    return () => (stale = true);
  });
  /** Nothing more is coming about what they produced. */
  const producedSettled = $derived(!songCredits?.enabled || (!!producedKey && producedFor === producedKey));
  const hasProduced = $derived(!!produced && produced.tracks.length + produced.unsure.length > 0);
  /** The page with those songs for someone with none of their own. */
  const producedPage = $derived.by((): ArtistKey | null => {
    if (page?.site === "musicbrainz") return { site: "musicbrainz", id: page.id };
    if (identity?.mbid) return { site: "musicbrainz", id: identity.mbid };
    return identity?.local_names.length ? { site: "local", id: identity.local_names[0] } : null;
  });
  /** Produced songs are the library's, so a site's own page leaves them out. */
  const showProduced = $derived(fromLibrary || page?.site === "musicbrainz");
  const rowsOf = (list: Track[] | undefined) => (showProduced && artists ? (list ?? []).map((t) => trackRow(t, artists.creditsOf(t))) : []);
  const producedRows = $derived(rowsOf(produced?.tracks));
  const unsureRows = $derived(rowsOf(produced?.unsure));
  const otherProducers = $derived(showProduced ? (produced?.others ?? []) : []);

  function playProduced() {
    const rows = producedRows.filter((r) => !library.isGone({ source_gone: r.gone }));
    if (!player || !rows.length) return;
    player.setShuffle(false);
    player.playItems(rows.map(spec), 0);
  }

  /** An auto playlist with everything they produced, now and later. Only when
   *  the name can't bring in someone else's songs. */
  const producedNames = $derived.by(() => {
    if (!producedWho || unsureRows.length || otherProducers.length) return [];
    const { names, mbids } = producedWho;
    const keys = new Set(names.map(nameKey));
    const mine = (songCredits?.producers ?? []).filter((p) => (p.mbid && mbids.includes(p.mbid)) || keys.has(nameKey(p.name)));
    return mine.some((p) => p.shared) ? [] : [...new Map(mine.map((p) => [nameKey(p.name), p.name])).values()];
  });
  async function makeAuto() {
    const made = await autos?.create(`Produced by ${name}`, {
      ...blankSpec(),
      match_all: producedNames.length === 1,
      rules: producedNames.map((value) => ({ field: "producer", op: "is", value })),
    });
    if (made) view.openAuto({ id: made.id, name: made.name });
  }

  /** The sources this artist has, in the row's order. */
  const sources = $derived.by(() => {
    const out: { site: "local" | "youtube" | "soundcloud"; id: string; to?: ArtistKey }[] = [];
    if (!page) return out;
    const s = identity?.sources;
    const local = s?.local ?? (page.site === "local" ? page.id : null);
    if (local && artists) out.push({ site: "local", id: local });
    else if (artists && producedPage && hasProduced) out.push({ site: "local", id: producedPage.id, to: producedPage });
    const yt = page.site === "youtube" ? page.id : (s?.youtube ?? null);
    if (yt && searchOn) out.push({ site: "youtube", id: yt });
    const sc = page.site === "soundcloud" ? page.id : (s?.soundcloud ?? null);
    if (sc && searchOn) out.push({ site: "soundcloud", id: sc });
    return out;
  });

  function showSource(s: { site: PageSite; id: string; to?: ArtistKey }) {
    const to = s.to ?? s;
    if (keyOf(to.site, to.id) === pageKey) return;
    view.swapArtist({ site: to.site, id: to.id, name: identity?.name ?? name });
  }

  // An "also known as" page opens on whichever source the artist has.
  $effect(() => {
    if (!onlyNamed || !identity || !producedSettled) return;
    const first = sources[0];
    if (first) untrack(() => showSource(first));
  });

  // ----- The library's songs (a library artist's page) -------------------

  let local = $state<Slot<LocalArtist> | null>(null);
  /** Library names of this artist's other acts (hand-tied or MusicBrainz). */
  const akaLibraryNames = $derived(
    identity && identityKeys.includes(pageKey) ? identity.aka.flatMap((k) => k.library_names) : [],
  );
  /** "Show songs from these names", beside the other names: a choice kept per artist. */
  const includeKey = $derived(page?.site === "local" ? `strata.artist.includeOthers.${nameKey(page.id)}` : "");
  let includeOthers = $state(false);
  $effect(() => {
    const k = includeKey;
    includeOthers = !!k && localStorage.getItem(k) === "1";
  });
  function setIncludeOthers(on: boolean) {
    includeOthers = on;
    if (!includeKey) return;
    if (on) localStorage.setItem(includeKey, "1");
    else localStorage.removeItem(includeKey);
  }
  const localNames = $derived.by(() => {
    if (!page || page.site !== "local") return null;
    const named = identity && identityKeys.includes(pageKey) ? identity.local_names : [];
    // This page's own name first, then the artist's other names.
    const names = [page.id, ...named.filter((n) => nameKey(n) !== nameKey(page.id))];
    if (includeOthers) {
      for (const n of akaLibraryNames) if (!names.some((x) => nameKey(x) === nameKey(n))) names.push(n);
    }
    return names;
  });
  const localKey = $derived(localNames ? JSON.stringify(localNames) : "");

  $effect(() => {
    const k = localKey;
    void library.version;
    if (!k || !artists || !localNames) {
      local = null;
      return;
    }
    const names = localNames;
    untrack(() => {
      const had = kept<LocalArtist>(`artist-local:${k}`);
      if (had) local = { state: "done", data: had };
      else if (local?.state !== "done") local = { state: "loading" };
    });
    artists
      .local(names)
      .then((data) => {
        keep(`artist-local:${k}`, data);
        if (localKey === k) local = { state: "done", data };
      })
      .catch((e) => {
        if (localKey === k) local = { state: "error", message: message(e) };
      });
  });

  // A library name with no songs left: show a site's page instead, if any.
  $effect(() => {
    if (!fromLibrary || local?.state !== "done" || local.data.tracks.length || identityLoading) return;
    if (!producedSettled || hasProduced) return;
    const site = sources.find((s) => s.site !== "local");
    if (site) untrack(() => showSource(site));
  });

  /** The sites' look (picture, banner) for a library page, from the
   *  artist's confirmed sources. A site's own page shows only its own images. */
  let looks = $state<{ youtube?: Artist; soundcloud?: Artist }>({});
  const lookWant = $derived.by(() => {
    const s = identity?.sources;
    if (!s || !searchOn || !identityKeys.includes(pageKey)) return [];
    if (!showProduced) return [];
    return (["youtube", "soundcloud"] as const).filter((site) => s[site]).map((site) => ({ site, id: s[site]! }));
  });
  const lookKey = $derived(JSON.stringify(lookWant));
  $effect(() => {
    void lookKey;
    const want = untrack(() => lookWant);
    looks = {};
    let stale = false;
    for (const w of want) {
      get<Artist>(`/api/search/artist?site=${w.site}&id=${encodeURIComponent(w.id)}`)
        .then((l) => {
          if (!stale) looks = { ...looks, [w.site]: l };
        })
        .catch(() => {});
    }
    return () => (stale = true);
  });
  const lookImage = $derived(looks.youtube?.image ?? looks.soundcloud?.image ?? null);
  const lookBanner = $derived(looks.youtube?.banner ?? looks.soundcloud?.banner ?? null);

  const localData = $derived(local?.state === "done" ? local.data : null);
  const localRows = $derived(localData && artists ? localData.tracks.map((t) => trackRow(t, artists.creditsOf(t))) : []);
  const shownSongs = $derived(localRows.slice(0, allSongs ? localRows.length : 10));
  /** The user's most played songs by this artist. */
  const localPopular = $derived.by(() => {
    if (!player) return [];
    const n = (r: SearchResult) => player.plays[r.library?.track_id ?? -1] ?? 0;
    return localRows
      .filter((r) => n(r) > 0)
      .sort((x, y) => n(y) - n(x))
      .slice(0, 10)
      .map((r) => ({ ...r, plays: `${n(r)} ${n(r) === 1 ? "play" : "plays"}` }));
  });
  function albumCards(list: LocalArtist["albums"] | undefined) {
    return (list ?? []).map((al) => {
      const songs = localData!.tracks.filter((t) => al.tracks.includes(t.id));
      const art = songs.find((t) => hasFile(t)) ?? songs[0];
      return {
        ...al,
        cover: art ? trackArt(art) : null,
      };
    });
  }
  const localAlbums = $derived(albumCards(localData?.albums));
  // Albums apart from singles and EPs only by what the songs' sites say: a
  // release whose type no site gave is shown under All only.
  const localHasAlbums = $derived(localAlbums.some((a) => a.kind === "album"));
  const localHasSingles = $derived(localAlbums.some((a) => a.kind === "single" || a.kind === "ep"));
  const shownLocalAlbums = $derived(
    localFilter === "albums"
      ? localAlbums.filter((a) => a.kind === "album")
      : localFilter === "singles"
        ? localAlbums.filter((a) => a.kind === "single" || a.kind === "ep")
        : localAlbums,
  );
  const appearsOn = $derived(albumCards(localData?.appears_on));
  const libraryArt = $derived.by(() => {
    const songs = localData?.tracks.length ? localData.tracks : showProduced ? produced?.tracks : null;
    const t = songs?.find((x) => hasFile(x)) ?? songs?.[0];
    return t ? trackArt(t) : null;
  });

  // ----- What the header shows -------------------------------------------

  const name = $derived(identity?.name ?? a?.name ?? localData?.name ?? page?.name ?? (fromLibrary ? page?.id : "") ?? "");
  const image = $derived(onSite ? (a?.image ?? null) : lookImage);
  const banner = $derived(onSite ? (a?.banner ?? null) : lookBanner);
  const blurred = $derived(banner ? null : (image ?? (showProduced ? libraryArt : null)));

  /** Other names, as one quiet line each. */
  const formerly = $derived(identity?.formerly ?? []);
  const creditedAs = $derived(identity?.credited_as ?? []);
  const aka = $derived(identity?.aka ?? []);
  /** A long list of other names starts folded, so the header stays short. */
  const AKA_SHOWN = 8;
  let allAka = $state(false);
  const shownAka = $derived(allAka || aka.length <= AKA_SHOWN + 1 ? aka : aka.slice(0, AKA_SHOWN));
  const genres = $derived(identity?.genres ?? []);
  const links = $derived(identity?.links ?? []);

  // The artist's score from the user's ratings: the average of
  // their album scores, loose singles counting as one more. Worked out from
  // the library's songs by this artist. Hidden while nothing is rated.
  const ratings = useRatings();
  let score = $state<ArtistScore | null>(null);
  $effect(() => {
    if (!ratings) return;
    void ratings.version;
    const n = name;
    let stale = false;
    ratings.artistScore(n).then((s) => {
      if (!stale) score = s;
    });
    return () => (stale = true);
  });
  // ----- Your plays and the artist's listeners ---------------

  const scrobbling = useScrobbling();
  const lbOn = $derived(scrobbling?.connected.includes("listenbrainz") ?? false);
  let numbers = $state<ArtistNumbers | null>(null);
  /** The artist the numbers are for: switching sources keeps them. */
  let numbersFor = "";

  function askNumbers(i: Identity | null, fresh = false) {
    if (!i?.mbid || !artists || !lbOn) {
      numbers = null;
      numbersFor = "";
      return;
    }
    const id = i.mbid;
    if (numbersFor === id && !fresh) return;
    if (numbersFor !== id) numbers = null;
    numbersFor = id;
    artists
      .numbers(i, fresh)
      .then((n) => {
        if (numbersFor === id) numbers = n;
      })
      .catch(() => {
        // The page is fine without them; the next visit asks again.
        if (numbersFor === id) numbersFor = "";
      });
  }
  $effect(() => {
    const i = identity;
    void lbOn;
    if (i?.partial) return;
    untrack(() => askNumbers(i));
  });

  const libraryPlays = $derived.by(() => {
    if (!player || !artists || !page) return 0;
    const names = identity?.local_names.length ? identity.local_names : fromLibrary ? [page.id] : [];
    return artists.tracksBy(names).reduce((n, id) => n + (player.plays[id] ?? 0), 0);
  });
  const plays = $derived(yourPlays(libraryPlays, numbers));
  const listeners = $derived(numbers?.listeners ?? null);

  /** "from 2 albums and singles", "from 1 album", "from singles". */
  function scoreFrom(s: ArtistScore): string {
    const albums = s.albums.filter((g) => g.album != null).length;
    const singles = s.albums.some((g) => g.album == null);
    const n = albums ? `${albums} ${albums === 1 ? "album" : "albums"}` : "";
    return `from ${[n, singles ? "singles" : ""].filter(Boolean).join(" and ")}`;
  }
  const scoreTip = $derived(
    score?.albums
      .map((g) => `${g.album ?? "Singles"}: ${scoreText(g)}`)
      .join("\n") ?? "",
  );
  const saved = $derived(later && a ? later.page("artist", a) : null);

  function toggleSaved() {
    if (!later || !a) return;
    if (saved) void later.remove(saved.id);
    else void later.savePage({ kind: "artist", site: a.site, id: a.id, title: a.name, cover_url: artistPicture(a) });
  }
  const popular = $derived(a?.popular ?? []);
  const shownPopular = $derived(popular.slice(0, morePopular ? 10 : 5));
  const shownLocalPopular = $derived(localPopular.slice(0, morePopular ? 10 : 5));
  const allTracks = $derived(onSite && uploads?.state === "done" ? uploads.data : []);
  const shownUploads = $derived(allTracks.slice(0, allUploads ? allTracks.length : 10));
  const releases = $derived(onSite && discography.state === "done" ? discography.data.releases : []);
  // A library page's albums say how many songs they have, where known.
  $effect(() => {
    if (fromLibrary) void loadTotals();
  });
  // Battle mode: the releases shown, head to head. Null when the module is off.
  const battles = useBattles();
  const FILTER_NAME: Record<DiscographyFilter, string> = { all: "releases", albums: "albums", singles: "singles & EPs" };
  const shownReleases = $derived(filterReleases(releases, filter));
  const hasAlbums = $derived(releases.some((r) => r.kind === "album"));
  const hasSingles = $derived(releases.some((r) => r.kind !== "album"));
  const relatedList = $derived(onSite && related.state === "done" ? related.data : []);
  const shownRelated = $derived(relatedList.slice(0, allRelated ? relatedList.length : 6));
  /** What Play and Shuffle play: the popular songs, else the uploads; on a library page, every song, or what they produced when they have none. */
  const playable = $derived((showProduced ? (localRows.length ? localRows : producedRows) : popular.length ? popular : allTracks).filter((r) => !library.isGone({ source_gone: r.gone })));

  const spec = (r: SearchResult): ItemSpec => rowSpec(r);

  function playAll(shuffle: boolean) {
    if (!player || !playable.length) return;
    player.setShuffle(shuffle);
    player.playItems(playable.map(spec), shuffle ? Math.floor(Math.random() * playable.length) : 0);
  }

  function openArtist(k: ArtistKey, n: string | null) {
    view.openArtist({ site: k.site, id: k.id, name: n });
  }

  function openRelease(k: ArtistKey, title: string | null) {
    view.openRelease({ site: k.site, id: k.id, name: title });
  }

  function playVideo(i: number) {
    if (!a) return;
    player?.playItems(a.videos.map(spec), i, undefined, true);
  }

  // ----- Finding a library artist's site accounts --------------------------

  /** When neither MusicBrainz nor the user's downloads name the artist's
   *  YouTube Music or SoundCloud account, look on the site itself: an account
   *  with exactly this name that has one of the library's songs by them. A
   *  find is saved as a link on the page (removable like any other). */
  let finding = "";
  $effect(() => {
    const i = identity;
    const data = localData;
    if (!searchOn || !artists || !page || page.site !== "local" || !i || i.partial || !data || !identityKeys.includes(pageKey)) return;
    const missing = (["youtube", "soundcloud"] as const).filter((s) => !i.sources[s]);
    const titles = data.tracks.map((t) => t.title);
    const p = page;
    const job = `${pageKey}|${missing.join(",")}`;
    if (!missing.length || !titles.length || finding === job) return;
    finding = job;
    untrack(() => {
      for (const site of missing) void artists.findAccount(site, p.id, i.name, titles);
    });
  });

  // ----- Links the user adds, and the page's menu -----------------------

  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);

  async function removeAlias(id: number) {
    if (!artists) return;
    try {
      await artists.removeAlias(id);
    } catch (e) {
      library.say(e);
    }
  }

  async function removeLink(id: number) {
    if (!artists) return;
    try {
      await artists.removeLink(id);
    } catch (e) {
      library.say(e);
    }
  }

  // ----- Picking the same artist, or another name, by name ----

  let picker = $state<{ x: number; y: number; mode: "same" | "alias" } | null>(null);
  /** Pages the panel leaves out: this artist's own. */
  const pickerSkip = $derived([
    ...(identityKeys.includes(pageKey) ? identityKeys : [pageKey]),
    ...(identity?.mbid ? [`musicbrainz:${identity.mbid}`] : []),
    ...aka.map((k) => keyOf(k.site, k.id)),
  ]);
  const pickerSources = $derived.by(() => {
    const sites: Exclude<PickedArtist["site"], "link">[] = [];
    if (picker?.mode === "alias") sites.push("local");
    if (searchOn) {
      for (const s of ["youtube", "soundcloud"] as const) {
        // One account per site on a page: the same artist comes from another site.
        if (picker?.mode === "alias" || page?.site !== s) sites.push(s);
      }
    }
    sites.push("musicbrainz");
    return sites;
  });

  function libraryMatches(q: string): string[] {
    if (!artists) return [];
    const k = nameKey(q);
    if (!k) return [];
    const all = [...new Set(Object.values(artists.credits).flat())];
    return all
      .filter((n) => nameKey(n).includes(k))
      .sort((x, y) => Number(nameKey(y).startsWith(k)) - Number(nameKey(x).startsWith(k)) || x.localeCompare(y))
      .slice(0, 5);
  }

  async function picked(p: PickedArtist) {
    const mode = picker?.mode;
    picker = null;
    if (!artists || !page) return;
    try {
      if (mode === "alias") {
        await artists.addAlias(page.site, page.id, name, p.site === "local" ? p.id : (pickedUrl(p) ?? p.id), p.name);
      } else if (p.site === "link") {
        await artists.addWebLink(page.site, page.id, p.id, p.name);
      } else {
        const url = pickedUrl(p);
        if (url) await artists.linkSame(page.site, page.id, url, p.name);
      }
    } catch (e) {
      library.say(e);
    }
  }

  function openMenu(e: MouseEvent) {
    const at = menuAt(e);
    const items: MenuEntry[] = [];
    if (artists && page && !onlyNamed) {
      items.push({ label: "Add a source…", run: () => (picker = { ...at, mode: "same" }) });
      items.push({ label: "Add an alias…", run: () => (picker = { ...at, mode: "alias" }) });
    }
    if (artists) items.push({ label: "Look up again", run: () => askIdentity(true, true) });
    const link = page && openItem(sitePage(page), (x) => library.say(x));
    if (link) items.push(link);
    if (items.length) menu = { ...at, items };
  }

  const aboutText = $derived(a?.description ?? null);
  const showAbout = $derived(!!aboutText || links.length > 0 || identity?.state === "unreachable" || !!identity?.disambiguation);

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

<div class="screen" data-scroll>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header oncontextmenu={openMenu} class="hero" class:has-banner={banner || blurred}>
    {#if banner}
      <img class="banner" src={banner} alt="" draggable="false" />
    {:else if blurred}
      <img class="banner blurred" src={blurred} alt="" draggable="false" />
    {/if}
    <div class="fade"></div>
    <div class="hero-text on-art">
      {#if image}
        <img class="avatar" src={image} alt="" draggable="false" />
      {/if}
      <div class="who">
        <h1 title={name}>{name}</h1>
        {#if sources.length || identityLoading}
          <div class="sources" role="group" aria-label="Sources">
            {#each sources as s (s.site)}
              {@const here = s.to ? keyOf(s.to.site, s.to.id) === pageKey : page?.site === s.site}
              <button
                class="source"
                class:here
                aria-pressed={here}
                title={s.site === "local" ? "Your library" : s.site === "youtube" ? "YouTube Music" : "SoundCloud"}
                onclick={() => showSource(s)}
              >
                <SiteIcon site={s.site} active={here} named={false} />
              </button>
            {/each}
          </div>
        {/if}
        {#if formerly.length || creditedAs.length || aka.length}
          <p class="names">
            {#if formerly.length}<span>Formerly {formerly.join(", ")}</span>{/if}
            {#if creditedAs.length}<span>Also credited as {creditedAs.join(", ")}</span>{/if}
            {#if aka.length}
              <span
                >Also known as{" "}{#each shownAka as k, i (k.site + k.id)}{#if i > 0}{", "}{/if}<span class="aka"
                    ><button class="name-link" onclick={() => view.openArtist({ site: k.site, id: k.id, name: k.name })}>{k.name}</button
                    >{#if k.own != null}{@const own = k.own}<button
                        class="remove inline"
                        title="Not the same artist"
                        aria-label={`Remove ${k.name} as another name`}
                        onclick={() => void removeAlias(own)}><Icon name="close" size="sm" /></button
                      >{/if}</span
                  >{/each}{#if aka.length > shownAka.length}{" "}<button class="name-link" onclick={() => (allAka = true)}
                    >and {aka.length - shownAka.length} more</button
                  >{/if}</span
              >
              {#if page?.site === "local" && akaLibraryNames.length}
                <button
                  class="include"
                  aria-pressed={includeOthers}
                  title={`Also show the songs in your library by ${akaLibraryNames.join(", ")} on this page.`}
                  onclick={() => setIncludeOthers(!includeOthers)}
                  ><Icon name={includeOthers ? "check" : "plus"} size="sm" />Show songs from these names</button
                >
              {/if}
            {/if}
          </p>
        {/if}
        {#if genres.length}
          <p class="genres" aria-label="Genres">
            {#each genres as g (g)}<span class="genre">{g}</span>{/each}
          </p>
        {/if}
        {#if a?.audience || listeners}
          <p class="audience tabular">
            {#if a?.audience}<span>{a.audience}</span>{/if}
            {#if listeners}<span>{listeners.toLocaleString()} {listeners === 1 ? "listener" : "listeners"} on ListenBrainz</span>{/if}
          </p>
        {/if}
        {#if plays || score?.score != null}
          <p class="audience tabular">
            {#if plays}<span title={plays.from}>Your plays {plays.plays.toLocaleString()}</span>{/if}
            {#if score?.score != null}
              <span title={scoreTip}>Your score {formatRating(score.score)} · {scoreFrom(score)}</span>
            {/if}
          </p>
        {/if}
      </div>
    </div>
  </header>

  <div class="body">
    {#if onSite && artist.state === "error"}
      <p class="error" role="alert"><Said text={artist.message} /></p>
    {/if}
    {#if fromLibrary && local?.state === "error"}
      <p class="error" role="alert"><Said text={local.message} /></p>
    {/if}

    {#if (player && playable.length) || siteOf(a?.link) || (later && a) || artists}
      <div class="actions">
        {#if player && playable.length}
          <button class="play" title="Play" aria-label={`Play ${name}`} onclick={() => playAll(false)}>
            <Icon name="play" filled />
          </button>
          <button class="round" title="Shuffle" aria-label={`Shuffle ${name}`} onclick={() => playAll(true)}>
            <Icon name="shuffle" />
          </button>
        {/if}
        {#if later && a}
          <button
            class="round"
            class:saved
            title={saved ? "Saved for later" : "Save for later"}
            aria-label={saved ? `Remove ${name} from listen later` : `Save ${name} for later`}
            aria-pressed={saved != null}
            onclick={toggleSaved}
          >
            <Icon name="later" size="sm" filled={saved != null} />
          </button>
        {/if}
        {#if a && siteOf(a.link)}
          {@const link = a.link}
          {@const site = siteOf(link)}
          <button class="round" title={`Open on ${site}`} aria-label={`Open ${name} on ${site}`} onclick={() => openPage(link)}>
            <Icon name="external" size="sm" />
          </button>
        {/if}
        {#if artists}
          <button class="round" title="More" aria-label={`More for ${name}`} aria-haspopup="menu" onclick={openMenu}>
            <Icon name="more" size="sm" />
          </button>
        {/if}
      </div>
    {/if}

    {#if (onSite && artist.state === "loading") || (fromLibrary && local?.state === "loading") || (onlyNamed && identityLoading)}
      <Skeleton label={`Loading ${name || "the artist"}`} />
    {/if}

    {#if onlyNamed && identity && !sources.length && !identityLoading && producedSettled}
      <p class="quiet">Not in your library{searchOn ? ", and neither MusicBrainz nor Discogs lists a YouTube Music or SoundCloud page for them" : ""}.</p>
    {/if}

    {#snippet albumGrid(list: typeof localAlbums, label: string)}
      <div class="grid" aria-label={label}>
        {#each list as al (al.loose ? `loose:${al.tracks[0]}` : `album:${al.title}`)}
          <button
            class="album"
            title={al.title}
            onclick={() =>
              page &&
              view.openRelease({
                site: "local",
                id: al.loose ? localSingleId(page.id, al.tracks[0]) : localAlbumId(page.id, al.title),
                name: al.title,
                cover_url: al.cover,
              })}
            oncontextmenu={(e) => menus?.album(e, () => page &&
              view.openRelease({
                site: "local",
                id: al.loose ? localSingleId(page.id, al.tracks[0]) : localAlbumId(page.id, al.title),
                name: al.title,
                cover_url: al.cover,
              }))}
          >
            <Cover src={al.cover} size="fill" />
            <span class="title">{al.title}</span>
            <span class="sub">{localReleaseLine(al)}</span>
          </button>
        {/each}
      </div>
    {/snippet}

    {#if fromLibrary}
      {#if localPopular.length}
        <section>
          <h2>Popular</h2>
          <TrackList showSite={page?.site === "local"} tracks={shownLocalPopular} showPlays label="Your most played" here={page} onArtist={openArtist} onPlaylist={(p, at) => view.openPlaylist(p, at)} />
          {#if localPopular.length > 5}
            <button class="more" onclick={() => (morePopular = !morePopular)}>{morePopular ? "Show less" : "Show more"}</button>
          {/if}
        </section>
      {/if}

      {#if localAlbums.length}
        <section>
          <div class="section-head">
            <h2>Releases</h2>
            {#if localHasAlbums && localHasSingles}
              <div class="pills" role="tablist" aria-label="Which releases">
                {#each [["all", "All"], ["albums", "Albums"], ["singles", "Singles & EPs"]] as [id, label] (id)}
                  <button
                    role="tab"
                    class="pill"
                    class:active={localFilter === id}
                    aria-selected={localFilter === id}
                    onclick={() => (localFilter = id as DiscographyFilter)}>{label}</button
                  >
                {/each}
              </div>
            {/if}
          </div>
          {@render albumGrid(shownLocalAlbums, "Releases")}
        </section>
      {/if}

      {#if localRows.length}
        <section>
          <h2>Songs</h2>
          <TrackList showSite={page?.site === "local"} tracks={shownSongs} label="Songs" here={page} onArtist={openArtist} onPlaylist={(p, at) => view.openPlaylist(p, at)} />
          {#if localRows.length > 10}
            <button class="more" onclick={() => (allSongs = !allSongs)}>
              {allSongs ? "Show less" : `Show all ${localRows.length}`}
            </button>
          {/if}
        </section>
      {:else if local?.state === "done" && producedSettled && !hasProduced}
        <p class="quiet">No songs by {name} in your library.</p>
      {/if}

    {/if}

    {#if producedRows.length}
      <section>
        <div class="section-head">
          <h2>Produced</h2>
          {#if player && localRows.length}
            <button class="pill with-icon" aria-label={`Play everything ${name} produced`} onclick={playProduced}><Icon name="play" size="sm" filled />Play</button>
          {/if}
          {#if autos && producedNames.length}
            <button class="pill with-icon" title="An auto playlist that keeps up with everything they produced" onclick={() => void makeAuto()}
              ><Icon name="autoplaylist" size="sm" />Make auto playlist</button
            >
          {/if}
        </div>
        <TrackList showSite tracks={producedRows.slice(0, allProduced ? producedRows.length : 10)} label="Produced" here={page} onArtist={openArtist} onPlaylist={(p, at) => view.openPlaylist(p, at)} />
        {#if producedRows.length > 10}
          <button class="more" onclick={() => (allProduced = !allProduced)}>{allProduced ? "Show less" : `Show all ${producedRows.length}`}</button>
        {/if}
      </section>
    {/if}
    {#if unsureRows.length}
      <section>
        <h2>Produced by someone called {name}</h2>
        <p class="quiet">More than one producer goes by this name, and these songs don't say which one.</p>
        <TrackList showSite tracks={unsureRows} label={`Produced by someone called ${name}`} here={page} onArtist={openArtist} onPlaylist={(p, at) => view.openPlaylist(p, at)} />
      </section>
    {/if}
    {#if otherProducers.length && songCredits && artists}
      <section>
        <h2>Other producers called {name}</h2>
        <ProducerCards {view} producers={otherProducers} />
      </section>
    {/if}

    {#if fromLibrary && appearsOn.length}
      <section>
        <h2>Appears on</h2>
        {@render albumGrid(appearsOn, "Appears on")}
      </section>
    {/if}

    {#if popular.length}
      <section>
        <h2>Popular</h2>
        <TrackList showSite={page?.site === "local"} tracks={shownPopular} showPlays={popular.some((t) => t.plays)} label="Popular songs" here={page} onArtist={openArtist} onRelease={openRelease} onPlaylist={(p, at) => view.openPlaylist(p, at)} />
        {#if popular.length > 5}
          <button class="more" onclick={() => (morePopular = !morePopular)}>{morePopular ? "Show less" : "Show more"}</button>
        {/if}
      </section>
    {/if}

    {#if onSite && uploads}
      <section>
        <h2>Tracks</h2>
        {#if uploads.state === "loading"}
          <Skeleton label="Loading every upload" />
        {:else if uploads.state === "error"}
          <p class="error"><Said text={uploads.message} /></p>
        {:else if allTracks.length === 0}
          <p class="quiet">No uploads.</p>
        {:else}
          <TrackList showSite={page?.site === "local"} tracks={shownUploads} label="Tracks" here={page} onArtist={openArtist} onRelease={openRelease} onPlaylist={(p, at) => view.openPlaylist(p, at)} />
          {#if allTracks.length > 10}
            <button class="more" onclick={() => (allUploads = !allUploads)}>
              {allUploads ? "Show less" : `Show all ${allTracks.length}`}
            </button>
          {/if}
        {/if}
      </section>
    {/if}

    {#if onSite && (discography.state !== "done" || releases.length)}
      <section>
        <div class="section-head">
          <h2>Discography</h2>
          {#if hasAlbums && hasSingles}
            <div class="pills" role="tablist" aria-label="Which releases">
              {#each [["all", "All"], ["albums", "Albums"], ["singles", "Singles & EPs"]] as [id, label] (id)}
                <button
                  role="tab"
                  class="pill"
                  class:active={filter === id}
                  aria-selected={filter === id}
                  onclick={() => (filter = id as DiscographyFilter)}>{label}</button
                >
              {/each}
            </div>
          {/if}
          {#if battles && shownReleases.length > 1}
            <button
              class="pill battle"
              title="Pick between these, two at a time"
              onclick={() =>
                battles.askAlbums(
                  shownReleases,
                  name,
                  `${name} · ${FILTER_NAME[filter]}`,
                  `artist:${page?.site}:${page?.id}:${filter}`,
                )}><Icon name="battle" size="sm" />Battle</button
            >
          {/if}
        </div>
        {#if discography.state === "loading"}
          <Skeleton kind="cards" label="Loading the discography" />
        {:else if discography.state === "error"}
          <p class="error"><Said text={discography.message} /></p>
        {:else}
          {#if discography.data.notice}<p class="warning"><Icon name="warning" size="sm" />{discography.data.notice}</p>{/if}
          <div class="grid" aria-label="Releases">
            {#each shownReleases as r (r.id)}
              <ReleaseCard
                release={r}
                artist={name}
                artistPage={page ? { site: page.site, id: page.id } : null}
                onOpen={() => view.openRelease({ site: r.site, id: r.id, name: r.title, cover_url: r.cover_url, kind: r.kind, year: r.year })}
              />
            {/each}
          </div>
        {/if}
      </section>
    {/if}

    {#if a?.videos.length}
      <section>
        <h2>Videos</h2>
        <div class="grid wide" aria-label="Videos">
          {#each a.videos as v, i (v.url)}
            <button class="video" title={v.title} onclick={() => playVideo(i)} disabled={!player} oncontextmenu={(e) => void menus?.song(e, { url: v.url, title: v.title, artist: name, cover_url: v.cover_url })}>
              <span class="thumb">
                {#if v.cover_url}<img src={v.cover_url} alt="" loading="lazy" draggable="false" />{/if}
                {#if player}<span class="overlay"><Icon name="play" filled /></span>{/if}
              </span>
              <span class="title">{v.title}</span>
              {#if v.plays}<span class="sub">{v.plays}</span>{/if}
            </button>
          {/each}
        </div>
      </section>
    {/if}

    {#if onSite && related.state === "error"}
      <section>
        <h2>Fans also like</h2>
        <p class="error"><Said text={related.message} /></p>
      </section>
    {:else if relatedList.length}
      <section>
        <div class="section-head">
          <h2>Fans also like</h2>
          {#if relatedList.length > 6}
            <button class="more inline" onclick={() => (allRelated = !allRelated)}>{allRelated ? "Show less" : "Show all"}</button>
          {/if}
        </div>
        <div class="grid" aria-label="Related artists">
          {#each shownRelated as r (r.site + r.id)}
            <ArtistCard artist={r} onOpen={() => openArtist(r, r.name)} />
          {/each}
        </div>
      </section>
    {/if}

    {#if showAbout}
      <section>
        <h2>About</h2>
        {#if identity?.disambiguation}<p class="quiet small">{identity.disambiguation}</p>{/if}
        {#if aboutText}
          <p class="about" class:clamped={!fullAbout}>{aboutText}</p>
          {#if aboutText.length > 400}
            <button class="more" onclick={() => (fullAbout = !fullAbout)}>{fullAbout ? "Show less" : "Read more"}</button>
          {/if}
        {/if}
        {#if links.length}
          <div class="links" aria-label="Links">
            {#each links as l (l.url)}
              <span class="link-chip">
                <button class="chip" title={l.url} onclick={() => void openLink(l.url).catch((e) => library.say(e))}><LinkName label={l.label} /></button>
                {#if l.own != null}
                  {@const own = l.own}
                  <button class="remove" title="Remove this link" aria-label={`Remove the ${l.label} link`} onclick={() => void removeLink(own)}>
                    <Icon name="close" size="sm" />
                  </button>
                {/if}
              </span>
            {/each}
          </div>
        {/if}
        {#if identity?.from_discogs}
          <p class="quiet small">Some of this comes from Discogs.</p>
        {/if}
        {#if identity?.state === "unreachable"}
          <p class="quiet small">MusicBrainz couldn't be reached, so links and other names may be missing.</p>
        {/if}
      </section>
    {/if}
  </div>
</div>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}
{#if picker}
  <ArtistPicker
    at={picker}
    title={picker.mode === "same" ? "Add a source" : "Add an alias"}
    placeholder={picker.mode === "same" ? "Artist name or any link" : "Artist name or link"}
    acceptLinks={picker.mode === "same"}
    sources={pickerSources}
    skip={pickerSkip}
    libraryNames={libraryMatches}
    onPick={(p) => void picked(p)}
    onClose={() => (picker = null)}
  />
{/if}

<style>
  .screen {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .hero {
    position: relative;
    /* Grows when a long list of other names is opened. */
    min-height: var(--hero-height);
    display: flex;
    align-items: flex-end;
    overflow: hidden;
    background: var(--color-hero);
  }
  .banner {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: center 30%;
    mask-image: var(--page-mask);
  }
  .banner.blurred {
    filter: blur(var(--page-blur));
    transform: scale(1.3);
    opacity: 0.7;
  }
  .fade {
    position: absolute;
    inset: 0;
    background: var(--page-fade);
    mask-image: var(--page-mask);
  }
  .hero-text {
    position: relative;
    isolation: isolate;
    display: flex;
    align-items: flex-end;
    gap: var(--space-6);
    padding: var(--space-6);
    flex: 1;
    min-width: 0;
  }
  /* A sharp banner keeps its top clear: the shade comes in just above the
     text, however many lines there are. */
  .has-banner .hero-text::before {
    content: "";
    position: absolute;
    z-index: -1;
    inset: calc(-1 * var(--banner-shade-rise)) 0 0;
    background: linear-gradient(to bottom, transparent, var(--color-banner-shade) calc(var(--banner-shade-rise) * 2));
    pointer-events: none;
    mask-image: var(--shade-mask);
  }
  .avatar {
    flex: none;
    width: var(--hero-avatar);
    height: var(--hero-avatar);
    border-radius: var(--radius-pill);
    object-fit: cover;
    box-shadow: var(--shadow-art);
  }
  .who {
    min-width: 0;
  }
  .sources {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    /* Room for one icon on its disc, kept while the sources are looked up. */
    min-height: calc(var(--site-icon) + var(--space-2) * 2);
    margin-bottom: var(--space-2);
  }
  .source {
    display: grid;
    place-items: center;
    padding: var(--space-2);
    border: none;
    border-radius: var(--radius-pill);
    /* Every icon sits on its own dark disc so it reads on any banner, even a
       very bright one; the open source's disc is the stronger one. */
    background: var(--color-art-disc);
    /* A source found while the page is open fades in; the row keeps its
       room meanwhile, so nothing jumps (no loader beside the icons). */
    animation: appear var(--duration-normal) var(--ease);
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  .source:hover {
    background: var(--color-art-disc-hover);
  }
  .source.here {
    background: var(--color-art-disc-active);
  }
  .names {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1) var(--space-4);
    margin: 0 0 var(--space-2);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    text-shadow: var(--text-shadow-on-art);
  }
  .name-link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
  }
  .name-link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  .genres {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0 0 var(--space-2);
  }
  .genre {
    padding: var(--space-1) var(--space-3);
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .album {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    padding: var(--space-3);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text);
    text-align: left;
  }
  .album:hover {
    background: var(--color-surface-hover);
  }
  .album :global(.cover) {
    width: 100%;
    aspect-ratio: 1;
    margin-bottom: var(--space-2);
  }
  .album .title,
  .album .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .album .title {
    font-weight: var(--font-weight-medium);
  }
  .album .sub {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .links {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-top: var(--space-4);
  }
  .link-chip {
    display: inline-flex;
    align-items: center;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
  }
  .link-chip .chip {
    height: var(--pill-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .link-chip .chip:hover {
    background: var(--color-surface-hover);
  }
  .link-chip .remove {
    display: grid;
    place-items: center;
    height: var(--pill-height);
    padding: 0 var(--space-3) 0 0;
    border: none;
    background: transparent;
    color: var(--color-text-tertiary);
  }
  .link-chip .remove:hover {
    color: var(--color-text);
  }
  .aka {
    white-space: nowrap;
  }
  .remove.inline {
    display: inline-grid;
    place-items: center;
    margin-left: var(--space-1);
    padding: 0;
    border: none;
    background: transparent;
    color: var(--color-text-tertiary);
    vertical-align: middle;
  }
  .remove.inline:hover {
    color: var(--color-text);
  }
  /* The same small pill as a genre, with a mark that says on or off. */
  .include {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-1) var(--space-3) var(--space-1) var(--space-2);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text-secondary);
    font: inherit;
  }
  .include:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .include[aria-pressed="true"] {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  .small {
    font-size: var(--font-size-sm);
  }
  h1 {
    /* The name is clipped to one line with an ellipsis, and clipping would also
       cut off its shadow. The padding gives the shadow room inside the clip,
       and the negative margin keeps the layout where it was. */
    --shadow-room: var(--space-5);
    margin: calc(var(--space-2) - var(--shadow-room)) calc(-1 * var(--shadow-room));
    padding: var(--shadow-room);
    font-size: calc(var(--font-size-xxl) * 1.75);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-shadow: var(--text-shadow-on-art);
  }
  .audience span + span::before {
    content: "· ";
    white-space: pre;
  }
  .audience {
    margin: 0;
    color: var(--color-text-secondary);
    text-shadow: var(--text-shadow-on-art);
  }
  .body {
    padding: 0 var(--space-6) var(--space-8);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    margin: var(--space-5) 0;
  }
  .play {
    width: var(--page-play);
    height: var(--page-play);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    transition: background var(--duration-fast) var(--ease);
  }
  .play:hover {
    background: var(--color-primary-bg-hover);
  }
  .round {
    width: var(--control-main);
    height: var(--control-main);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .round.saved {
    color: var(--color-text);
  }
  .round:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
  section {
    margin-top: var(--space-7);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-bold);
  }
  .section-head {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    margin-bottom: var(--space-4);
  }
  .section-head h2 {
    margin: 0;
  }
  .pills {
    display: flex;
    gap: var(--space-3);
  }
  .pill.with-icon,
  .pill.battle {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .pill.with-icon + .pill.with-icon {
    margin-left: 0;
  }
  .pill.with-icon:hover,
  .pill.battle:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .pill {
    height: var(--pill-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .pill:hover:not(.active) {
    background: var(--color-surface-hover);
  }
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--card-width), 1fr));
    gap: var(--space-2) var(--card-gap);
    margin: 0 calc(var(--space-3) * -1);
  }
  .grid.wide {
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--card-width) * 1.5), 1fr));
  }
  .video {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    padding: var(--space-3);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text);
    text-align: left;
  }
  .video:hover {
    background: var(--color-surface-hover);
  }
  .thumb {
    position: relative;
    aspect-ratio: 16 / 9;
    margin-bottom: var(--space-2);
    overflow: hidden;
    border-radius: var(--radius-art);
    background: var(--color-placeholder-art);
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--color-art-overlay);
    color: var(--color-on-overlay);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .video:hover .overlay {
    opacity: 1;
  }
  .video .title,
  .video .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .video .title {
    font-weight: var(--font-weight-medium);
  }
  .video .sub {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .more {
    margin-top: var(--space-3);
    padding: var(--space-2) var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-bold);
    font-size: var(--font-size-sm);
  }
  .more.inline {
    margin: 0 0 0 auto;
  }
  .more:hover {
    color: var(--color-text);
  }
  .about {
    max-width: var(--about-width);
    margin: 0;
    color: var(--color-text-secondary);
    line-height: var(--line-height-normal);
    white-space: pre-line;
    user-select: text;
  }
  .about.clamped {
    display: -webkit-box;
    -webkit-line-clamp: 5;
    line-clamp: 5;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .error {
    color: var(--color-danger);
    user-select: text;
  }
  .warning {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin: 0 0 var(--space-4);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-warning-bg);
    color: var(--color-warning);
    font-size: var(--font-size-sm);
  }
</style>
