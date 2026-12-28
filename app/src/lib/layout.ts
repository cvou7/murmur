// The window's layout: where each movable piece sits, which are
// hidden, and which panels float. Pure data and the steps that change it;
// lib/layout.svelte.ts keeps it and lib/layoutdrag.ts drags it.
//
// Only what differs from the default is stored, and a piece a later version
// adds shows up in its default place in layouts saved before it existed.

/** Every list pieces can sit in, with its pieces in their default order. */
export const ZONES = {
  /** The top bar: either side of it, and the search in its middle. */
  topLeft: ["top.panel", "top.nav"],
  topRight: ["top.settings"],
  search: ["top.search"],
  /** The pages with an icon in the top bar, and those in its "More" menu. */
  pages: ["page.songs", "page.later", "page.discover", "page.downloads", "page.history", "page.stats", "page.resolve"],
  morePages: [],
  /** The library panel's lists. */
  tabs: ["tab.playlists", "tab.albums", "tab.artists"],
  /** The Now Playing panel, top to bottom. */
  cards: ["card.cover", "card.title", "card.lyrics", "card.soundcloud", "card.comments", "card.credits", "card.artists", "card.next"],
  /** The player bar: beside the song, around Play, and the two groups on the right. */
  barLeft: ["bar.rating", "bar.more"],
  barCenter: ["bar.shuffle", "bar.previous", "bar.play", "bar.next", "bar.repeat"],
  barExtras: ["bar.scrobble", "bar.discord", "bar.bass", "bar.waveform", "bar.sound"],
  barRight: ["bar.nowplaying", "bar.queue", "bar.volume", "bar.fullscreen"],
  /** Full screen and the mini full view: what's side by side, and their buttons. */
  view: ["view.song", "view.lyrics"],
  viewButtons: ["view.video", "view.more", "view.effects"],
  /** The panels, left to right. */
  columns: ["panel.library", "panel.page", "panel.playing"],
  /** The window's rows under the top bar, top to bottom. */
  rows: ["row.body", "row.bass", "row.wave", "row.bar"],
} as const satisfies Record<string, readonly string[]>;

export type ZoneId = keyof typeof ZONES;
export type PieceId = (typeof ZONES)[ZoneId][number];
/** The parts of Now Playing. Each can also be a panel of its own. */
export type CardId = (typeof ZONES)["cards"][number];

/** Pieces move freely between zones of the same area. */
const AREAS: readonly (readonly ZoneId[])[] = [
  ["topLeft", "topRight"],
  ["search"],
  ["pages", "morePages"],
  ["tabs"],
  // A part of Now Playing sits in it, or is a panel beside the others.
  ["cards", "columns"],
  ["barLeft", "barCenter", "barExtras", "barRight"],
  ["view"],
  ["viewButtons"],
  ["rows"],
];

export function areaOf(zone: ZoneId): readonly ZoneId[] {
  return AREAS.find((a) => a.includes(zone))!;
}

/** What a piece is called while the layout is edited. */
export const PIECE_NAMES: Record<PieceId, string> = {
  "top.panel": "Library button",
  "top.nav": "Back and Forward",
  "top.settings": "Settings",
  "top.search": "Search",
  "page.songs": "Songs",
  "page.downloads": "Downloads",
  "page.later": "Listen later",
  "page.discover": "Discover",
  "page.history": "History",
  "page.stats": "Stats",
  "page.resolve": "Resolve metadata",
  "tab.playlists": "Playlists",
  "tab.albums": "Albums",
  "tab.artists": "Artists",
  "card.cover": "Cover",
  "card.title": "Title and artist",
  "card.lyrics": "Lyrics",
  "card.soundcloud": "About the song",
  "card.comments": "SoundCloud comments",
  "card.credits": "Credits",
  "card.artists": "About the artist",
  "card.next": "Up next",
  "bar.rating": "Rating",
  "bar.more": "More",
  "bar.shuffle": "Shuffle",
  "bar.previous": "Previous",
  "bar.play": "Play",
  "bar.next": "Next",
  "bar.repeat": "Repeat",
  "bar.scrobble": "Scrobbling",
  "bar.discord": "Show on Discord",
  "bar.bass": "Bass visualizer button",
  "bar.waveform": "Full-width waveform button",
  "bar.sound": "Sound button",
  "bar.nowplaying": "Now Playing button",
  "bar.queue": "Queue button",
  "bar.volume": "Volume",
  "bar.fullscreen": "Full screen",
  "view.song": "Cover and title",
  "view.lyrics": "Lyrics",
  "view.video": "Music video",
  "view.more": "More",
  "view.effects": "Effects",
  "panel.library": "Your library",
  "panel.page": "Page",
  "panel.playing": "Now Playing",
  "row.body": "Panels",
  "row.bass": "Bass visualizer",
  "row.wave": "Full-width waveform",
  "row.bar": "Player bar",
};

/** Without Play there would be no way to start the music with the mouse, and
 *  without Settings, with the palette off, none back to this. */
const ALWAYS_SHOWN: readonly PieceId[] = ["bar.play", "top.settings"];
export const canHide = (id: PieceId) => !ALWAYS_SHOWN.includes(id);

const isPanel = (id: string) => id.startsWith("panel.");
export const isCard = (id: string): id is CardId => id.startsWith("card.");

/** Panels that can float over the window. */
export type FloatId = "panel.library" | "panel.playing" | CardId;
export const FLOATS: readonly FloatId[] = ["panel.library", "panel.playing", ...ZONES.cards];
export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** How much room lists and panels take, and how tall the player bar is. */
export const DENSITIES = ["compact", "normal", "roomy"] as const;
export type Density = (typeof DENSITIES)[number];
export const BARS = ["slim", "normal", "tall"] as const;
export type BarSize = (typeof BARS)[number];

export interface Layout {
  /** Zones that aren't in their default order. */
  zones: Partial<Record<ZoneId, PieceId[]>>;
  /** Panels below the one before them in "columns", instead of beside it. */
  under: PieceId[];
  hidden: PieceId[];
  floats: Partial<Record<FloatId, Box>>;
  /** Widths of columns made of Now Playing's parts, by their first panel. */
  widths: Partial<Record<PieceId, number>>;
  /** Panels' shares of the height of a column they aren't alone in. */
  heights: Partial<Record<PieceId, number>>;
  density: Density;
  bar: BarSize;
}

export const DEFAULT_LAYOUT: Layout = { zones: {}, under: [], hidden: [], floats: {}, widths: {}, heights: {}, density: "normal", bar: "normal" };

const ZONE_IDS = Object.keys(ZONES) as ZoneId[];
const HOME = new Map<string, ZoneId>(ZONE_IDS.flatMap((z) => ZONES[z].map((p) => [p, z] as const)));

/** Every piece of a zone, hidden ones too, in order. */
export function piecesIn(l: Layout, zone: ZoneId): PieceId[] {
  return arrange(l, zone)[zone]!;
}

/** All zones of a zone's area, each piece in exactly one of them. */
function arrange(l: Layout, zone: ZoneId): Partial<Record<ZoneId, PieceId[]>> {
  const area = areaOf(zone);
  const out: Partial<Record<ZoneId, PieceId[]>> = {};
  const seen = new Set<PieceId>();
  for (const z of area) {
    out[z] = (l.zones[z] ?? []).filter((p) => {
      const ok = area.includes(HOME.get(p) as ZoneId) && !seen.has(p) && !(z === "cards" && isPanel(p));
      if (ok) seen.add(p);
      return ok;
    });
  }
  // The rest go where they are by default, after the piece they follow there.
  for (const z of area) {
    const home: readonly PieceId[] = ZONES[z];
    home.forEach((p, i) => {
      if (seen.has(p)) return;
      const list = out[z]!;
      let at = 0;
      for (let j = i - 1; j >= 0; j--) {
        const k = list.indexOf(home[j]);
        if (k >= 0) {
          at = k + 1;
          break;
        }
      }
      list.splice(at, 0, p);
      seen.add(p);
    });
  }
  return out;
}

const sameList = (a: readonly string[], b: readonly string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/** Puts a piece in a zone, just before another (null: at the end). */
export function movePiece(l: Layout, id: PieceId, zone: ZoneId, before: PieceId | null): Layout {
  if (id === before || !areaOf(zone).includes(HOME.get(id)!)) return l;
  if (zone === "cards") return intoCards(l, id, before);
  if (zone === "columns") return intoColumns(l, id, before);
  const all = arrange(l, zone);
  const zones = { ...l.zones };
  for (const z of areaOf(zone)) {
    const list = all[z]!.filter((p) => p !== id);
    if (z === zone) {
      const at = before == null ? -1 : list.indexOf(before);
      list.splice(at < 0 ? list.length : at, 0, id);
    }
    zones[z] = list;
  }
  // An area back in its default order is stored as nothing.
  if (areaOf(zone).every((z) => sameList(zones[z]!, ZONES[z]))) for (const z of areaOf(zone)) delete zones[z];
  const next = { ...l, zones };
  return areaOf(zone).every((z) => sameList(all[z]!, piecesIn(next, z))) ? l : next;
}

/** The panels as columns, left to right, each from top to bottom. */
export function stacks(l: Layout): PieceId[][] {
  const out: PieceId[][] = [];
  for (const p of piecesIn(l, "columns")) {
    if (out.length && l.under.includes(p)) out[out.length - 1].push(p);
    else out.push([p]);
  }
  return out;
}

/** The layout with these columns, and the parts left in Now Playing in this order. */
function build(l: Layout, columns: PieceId[][], cards: PieceId[]): Layout {
  const { cards: _, columns: __, ...zones } = l.zones;
  const flat = columns.flat();
  if (!sameList(flat, ZONES.columns) || !sameList(cards, ZONES.cards)) Object.assign(zones, { cards, columns: flat });
  // Sizes go with the place they were given in.
  const kept = (sizes: Layout["widths"], where: PieceId[][]) =>
    Object.fromEntries(Object.entries(sizes).filter(([p]) => where.flat().includes(p as PieceId))) as Layout["widths"];
  const next = {
    ...l,
    zones,
    under: columns.flatMap((c) => c.slice(1)),
    widths: kept(l.widths, columns),
    heights: kept(l.heights, columns.filter((c) => c.length > 1)),
  };
  const same = sameList(cards, piecesIn(l, "cards")) && sameList(flat, piecesIn(l, "columns")) && sameList(next.under, piecesIn(l, "columns").filter((p, i) => i && l.under.includes(p)));
  return same ? l : next;
}

/** A panel's part put in Now Playing, or moved within it. */
function intoCards(l: Layout, id: PieceId, before: PieceId | null): Layout {
  if (!isCard(id)) return l;
  const cards = piecesIn(l, "cards").filter((p) => p !== id);
  const at = before == null ? -1 : cards.indexOf(before);
  cards.splice(at < 0 ? cards.length : at, 0, id);
  return build(setFloat(l, id, null), without(l, id), cards);
}

const without = (l: Layout, id: PieceId) => stacks(l).map((c) => c.filter((p) => p !== id)).filter((c) => c.length);
const cardsWithout = (l: Layout, id: PieceId) => piecesIn(l, "cards").filter((p) => p !== id);

/** A panel in a column of its own, before the one that holds another (null: last). */
function intoColumns(l: Layout, id: PieceId, before: PieceId | null): Layout {
  const columns = without(l, id);
  const at = before == null ? -1 : columns.findIndex((c) => c.includes(before));
  columns.splice(at < 0 ? columns.length : at, 0, [id]);
  return build(l, columns, cardsWithout(l, id));
}

export type Side = "left" | "right" | "above" | "below";

/** Docks a panel on a side of another: a column beside its column, or right above or below it. */
export function dock(l: Layout, id: PieceId, beside: PieceId, side: Side): Layout {
  if (id === beside) return l;
  const columns = without(l, id);
  const c = columns.findIndex((x) => x.includes(beside));
  if (c < 0) return l;
  if (side === "left" || side === "right") columns.splice(side === "left" ? c : c + 1, 0, [id]);
  else columns[c].splice(columns[c].indexOf(beside) + (side === "above" ? 0 : 1), 0, id);
  return build(FLOATS.some((f) => f === id) ? setFloat(l, id as FloatId, null) : l, columns, cardsWithout(l, id));
}

/** A part of Now Playing as a panel of its own, beside it on the page's side. */
export function popOut(l: Layout, id: CardId): Layout {
  const columns = stacks(l);
  const at = (p: PieceId) => columns.findIndex((c) => c.includes(p));
  return dock(l, id, "panel.playing", at("panel.playing") < at("panel.page") ? "right" : "left");
}

/** Whether a part of Now Playing is a panel of its own. */
export const isOut = (l: Layout, id: CardId) => piecesIn(l, "columns").includes(id);

/** The layout with parts back in their default place in Now Playing, for when
 *  their own panels have no room. */
export function atHome(l: Layout, ids: readonly CardId[]): Layout {
  if (!ids.length) return l;
  return { ...l, zones: { ...l.zones, columns: piecesIn(l, "columns").filter((p) => !ids.some((id) => id === p)) } };
}

/** A part's own panel closed for good: back in Now Playing, in its usual place. */
export function putBack(l: Layout, id: CardId): Layout {
  return build(setFloat(l, id, null), without(l, id), piecesIn(atHome(l, [id]), "cards"));
}

/** A docked panel moved a step by the keyboard: out of its stack or past the
 *  next column, up or down its stack, or into the one beside it. */
export function nudgePanel(l: Layout, id: PieceId, side: Side, shown: (id: PieceId) => boolean): Layout {
  const columns = stacks(l)
    .map((c) => c.filter((p) => p === id || shown(p)))
    .filter((c) => c.length);
  const c = columns.findIndex((x) => x.includes(id));
  if (c < 0) return l;
  const own = columns[c];
  const i = own.indexOf(id);
  if (side === "left" || side === "right") {
    if (own.length > 1) return dock(l, id, own[i ? 0 : 1], side);
    const next = columns[side === "left" ? c - 1 : c + 1];
    return next ? dock(l, id, next[0], side) : l;
  }
  const near = own[side === "above" ? i - 1 : i + 1];
  if (near) return dock(l, id, near, side);
  if (own.length > 1) return l;
  // Alone in its column: to the top or the foot of the one beside it, on the page's side.
  const page = columns.findIndex((x) => x.includes("panel.page"));
  const into = columns[c < page ? c + 1 : c - 1];
  return into ? dock(l, id, side === "above" ? into[0] : into[into.length - 1], side) : l;
}

/** The pages with their own icon when only the main ones have one. */
const MAIN_PAGES: readonly PieceId[] = ["page.songs", "page.later", "page.discover"];

/** Gives every page an icon in the top bar, or only the main ones. */
export function setTopPages(l: Layout, which: "all" | "main"): Layout {
  const list = [...piecesIn(l, "pages"), ...piecesIn(l, "morePages")];
  const up = which === "all" ? list : list.filter((p) => MAIN_PAGES.includes(p));
  if (sameList(up, piecesIn(l, "pages"))) return l;
  const { pages: _, morePages: __, ...zones } = l.zones;
  // The default order is stored as nothing.
  if (sameList(up, ZONES.pages)) return { ...l, zones };
  return { ...l, zones: { ...zones, pages: up, morePages: list.filter((p) => !up.includes(p)) } };
}

/** Which of the two the top bar has, or null for a split of the user's own. */
export function topPages(l: Layout): "all" | "main" | null {
  const up = piecesIn(l, "pages");
  if (!piecesIn(l, "morePages").length) return "all";
  return up.length === MAIN_PAGES.length && up.every((p) => MAIN_PAGES.includes(p)) ? "main" : null;
}

export function setHidden(l: Layout, id: PieceId, hide: boolean): Layout {
  if (hide === l.hidden.includes(id) || (hide && !canHide(id))) return l;
  return { ...l, hidden: hide ? [...l.hidden, id].sort() : l.hidden.filter((p) => p !== id) };
}

/** Floats a panel in a box, or docks it (null). */
export function setFloat(l: Layout, id: FloatId, box: Box | null): Layout {
  const floats = { ...l.floats };
  if (box) floats[id] = box;
  else delete floats[id];
  return { ...l, floats };
}

/** The piece moved one step along its area by the keyboard, or the same layout at an end. */
export function nudge(l: Layout, id: PieceId, zone: ZoneId, step: 1 | -1, shown: (id: PieceId) => boolean): Layout {
  // A part of Now Playing leaves it by its button, not by stepping past the end.
  const area = zone === "cards" ? [zone] : areaOf(zone);
  const list = piecesIn(l, zone).filter((p) => p === id || shown(p));
  const at = list.indexOf(id);
  if (step < 0 && at > 0) return movePiece(l, id, zone, list[at - 1]);
  if (step > 0 && at < list.length - 1) return movePiece(l, id, zone, list[at + 2] ?? null);
  const beside = area[area.indexOf(zone) + step];
  if (!beside) return l;
  return movePiece(l, id, beside, step > 0 ? (piecesIn(l, beside).find(shown) ?? null) : null);
}

/** A box kept inside a window, with its size within reason. */
export function fitBox(b: Box, win: { w: number; h: number }, min: { w: number; h: number }): Box {
  const w = Math.round(Math.min(Math.max(b.w, min.w), win.w));
  const h = Math.round(Math.min(Math.max(b.h, min.h), win.h));
  return {
    x: Math.round(Math.max(0, Math.min(b.x, win.w - w))),
    y: Math.round(Math.max(0, Math.min(b.y, win.h - h))),
    w,
    h,
  };
}

/** A layout read back from storage: anything it can't be is dropped. */
export function readLayout(raw: unknown): Layout {
  const r = (raw && typeof raw === "object" ? raw : {}) as Partial<Record<keyof Layout, unknown>>;
  const known = (list: unknown) => (Array.isArray(list) ? list.filter((p): p is PieceId => HOME.has(p as string)) : []);
  const zones: Layout["zones"] = {};
  const z = (r.zones && typeof r.zones === "object" ? r.zones : {}) as Record<string, unknown>;
  for (const id of ZONE_IDS) if (Array.isArray(z[id])) zones[id] = known(z[id]);
  const floats: Layout["floats"] = {};
  const f = (r.floats && typeof r.floats === "object" ? r.floats : {}) as Record<string, Partial<Box> | undefined>;
  for (const id of FLOATS) {
    const b = f[id];
    if (b && [b.x, b.y, b.w, b.h].every((n) => Number.isFinite(n))) floats[id] = { x: b.x!, y: b.y!, w: b.w!, h: b.h! };
  }
  const sizes = (raw: unknown) =>
    Object.fromEntries(Object.entries(raw && typeof raw === "object" ? raw : {}).filter(([k, n]) => HOME.has(k) && Number.isFinite(n) && (n as number) > 0)) as Partial<Record<PieceId, number>>;
  const one = <T extends string>(of: readonly T[], v: unknown) => of.find((x) => x === v) ?? ("normal" as T);
  return {
    zones,
    under: [...new Set(known(r.under))],
    hidden: [...new Set(known(r.hidden).filter(canHide))].sort(),
    floats,
    widths: sizes(r.widths),
    heights: sizes(r.heights),
    density: one(DENSITIES, r.density),
    bar: one(BARS, r.bar),
  };
}

/** The panels and strips a layout shows: kept by the view, saved with a layout. */
export interface Look {
  panelHidden: boolean;
  panelRail: boolean;
  panelWidth: number | null;
  nowPlaying: boolean;
  rightWidth: number | null;
  wideWaveform: boolean;
  bassStrip: boolean;
}

export const DEFAULT_LOOK: Look = {
  panelHidden: false,
  panelRail: false,
  panelWidth: null,
  nowPlaying: true,
  rightWidth: null,
  wideWaveform: true,
  bassStrip: false,
};

/** Everything a saved layout brings back. */
export interface Snapshot {
  layout: Layout;
  look: Look;
}

export const DEFAULT_SNAPSHOT: Snapshot = { layout: DEFAULT_LAYOUT, look: DEFAULT_LOOK };

/** A layout to start from, picked in Edit layout like a saved one. */
export interface ReadyLayout extends Snapshot {
  name: string;
}

const ready = (name: string, layout: Partial<Layout>, look: Partial<Look> = {}): ReadyLayout => ({
  name,
  layout: { ...DEFAULT_LAYOUT, ...layout },
  look: { ...DEFAULT_LOOK, ...look },
});

export const READY_LAYOUTS: readonly ReadyLayout[] = [
  ready("Lyrics first", { ...dock(DEFAULT_LAYOUT, "card.lyrics", "panel.playing", "right"), widths: { "card.lyrics": 400 } }, { panelRail: true }),
  ready("Queue in sight", dock(DEFAULT_LAYOUT, "card.next", "panel.library", "below")),
  ready("More songs", { density: "compact", bar: "slim" }, { nowPlaying: false, wideWaveform: false }),
  ready(
    "Minimal",
    { bar: "slim", hidden: ["bar.bass", "bar.discord", "bar.scrobble", "bar.sound", "bar.waveform"] },
    { panelHidden: true, nowPlaying: false, wideWaveform: false },
  ),
];

export function readLook(raw: unknown): Look {
  const r = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  const out = { ...DEFAULT_LOOK } as Record<string, unknown>;
  for (const [k, v] of Object.entries(DEFAULT_LOOK)) {
    const ok = typeof v === "boolean" ? typeof r[k] === "boolean" : r[k] === null || Number.isFinite(r[k]);
    if (ok) out[k] = r[k];
  }
  return out as unknown as Look;
}

/** Two snapshots show the same window. */
export function sameSnapshot(a: Snapshot, b: Snapshot): boolean {
  const sizes = (x: Partial<Record<PieceId, number>>) => JSON.stringify(Object.entries(x).sort());
  return (
    a.layout.density === b.layout.density &&
    a.layout.bar === b.layout.bar &&
    sizes(a.layout.widths) === sizes(b.layout.widths) &&
    sizes(a.layout.heights) === sizes(b.layout.heights) &&
    JSON.stringify(stacks(a.layout)) === JSON.stringify(stacks(b.layout)) &&
    ZONE_IDS.every((z) => sameList(piecesIn(a.layout, z), piecesIn(b.layout, z))) &&
    sameList(a.layout.hidden, b.layout.hidden) &&
    FLOATS.every((f) => {
      const [x, y] = [a.layout.floats[f], b.layout.floats[f]];
      return x === y || (!!x && !!y && x.x === y.x && x.y === y.y && x.w === y.w && x.h === y.h);
    }) &&
    (Object.keys(DEFAULT_LOOK) as (keyof Look)[]).every((k) => a.look[k] === b.look[k])
  );
}
