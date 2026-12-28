// The first-open tour: whether it's showing, what its steps are and where its
// card goes. A new install gets it once, after the welcome; the backend keeps
// whether it's still owed. Settings and Ctrl+K start it again.

import { del, get } from "./api";
import { isOn } from "./modules";

export const tour = $state({ open: false });

export function startTour() {
  tour.open = true;
}

/** Starts the tour if this install is owed one and the welcome is out of the way. */
export async function offerTour() {
  try {
    const w = await get<{ pending: boolean; tour?: boolean }>("/api/welcome");
    if (!w.pending && w.tour === true) startTour();
  } catch {
    /* the app works without it */
  }
}

/** Finished or skipped: it doesn't come back by itself. */
export function endTour() {
  tour.open = false;
  // If this doesn't arrive, the tour is offered once more on the next start.
  void del("/api/welcome/tour").catch(() => {});
}

export interface TourStep {
  id: string;
  text: string;
  /** What to point at: the first of these `data-tour` names that's on screen. */
  targets: string[];
  /** A smaller second line. */
  tip?: string;
  /** Something to do in the app itself: the card waits in a corner, out of the
   *  way of what comes up, and nothing is dimmed. */
  aside?: boolean;
}

/** What's in the player: a streamed song, one with a file, or nothing. */
export type TourSong = "stream" | "track" | null;

/**
 * The steps for the modules that are on; a part that's off isn't mentioned.
 * They speak of the song in the player when there is one. `pages` names a few
 * of the icons in the top bar. `gone` holds the `data-tour` names the user has
 * hidden: a step with nothing left to point at isn't shown.
 */
export function tourSteps(modules: readonly string[], song: TourSong = null, pages: readonly string[] = [], gone: readonly string[] = []): TourStep[] {
  const on = (m: string) => isOn(modules, m);
  const steps: TourStep[] = [];
  if (on("search")) {
    steps.push({
      id: "search",
      text: on("playback")
        ? "Try it: search for a song you like up here, then double-click it to play."
        : "Search for a song or artist up here, or paste a link.",
      targets: ["search"],
      aside: on("playback"),
    });
  }
  if (on("search") || on("playback")) {
    const lists = on("playlists");
    let text: string;
    if (song === "stream" && on("downloads")) text = "Right-click your song here to download it and keep it.";
    else if (song) text = lists ? "Right-click your song here to add it to a playlist, and more." : "Right-click your song here to see what you can do with it.";
    else if (on("downloads")) text = lists ? "Right-click any song to download it or add it to a playlist." : "Right-click any song to download it and keep it.";
    else text = "Right-click any song to see what you can do with it.";
    steps.push({ id: "save", text, targets: song ? ["now-song"] : [] });
  }
  if (on("playback")) {
    const lyrics = on("lyrics");
    const whose = song ? "your song's cover" : "the cover of the song that's on";
    steps.push({
      id: "nowplaying",
      text: lyrics ? `Now Playing shows ${whose}, with lyrics when they can be found.` : `Now Playing shows ${whose}.`,
      targets: ["nowplaying", "nowplaying-button"],
    });
    const big = lyrics ? "a big cover and lyrics" : "a big cover";
    steps.push({
      id: "fullscreen",
      text: song ? `Try Full screen for ${big}; Esc brings you back.` : `While a song plays, Full screen gives you ${big}.`,
      targets: ["fullscreen-button"],
    });
  }
  if (on("playlists")) {
    steps.push({
      id: "playlists",
      text: on("playlist_import")
        ? "Press + for a new playlist, or to bring one from Spotify, Apple Music, YouTube or SoundCloud by its link."
        : "Your playlists live here: make one with +, then drag songs onto it.",
      targets: ["library", "library-toggle"],
    });
  }
  if (steps.length && pages.length) {
    const named = pages.length > 1 ? `${pages.slice(0, -1).join(", ")} and ${pages[pages.length - 1]}` : pages[0];
    steps.push({
      id: "pages",
      text: `The icons up here are your pages, like ${named}; point at one for its name.`,
      targets: ["tabs"],
      ...(on("palette") ? { tip: "Tip: Ctrl+K finds your songs, pages and actions." } : {}),
    });
  }
  return steps.filter((s) => !s.targets.length || s.targets.some((t) => !gone.includes(t)));
}

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * Where the card goes: below what it points at, else above, right or left
 * (beside it first when it's tall), and always inside the window. With nothing to point at, the middle.
 */
export function placeCard(target: Box | null, card: { width: number; height: number }, view: { width: number; height: number }, gap: number): { left: number; top: number } {
  const clampX = (x: number) => Math.max(gap, Math.min(x, view.width - card.width - gap));
  const clampY = (y: number) => Math.max(gap, Math.min(y, view.height - card.height - gap));
  const middle = { left: clampX((view.width - card.width) / 2), top: clampY((view.height - card.height) / 2) };
  if (!target) return middle;
  const right = target.left + target.width;
  const bottom = target.top + target.height;
  const alongX = clampX(target.left + target.width / 2 - card.width / 2);
  const alongY = clampY(target.top + target.height / 2 - card.height / 2);
  const below = bottom + gap + card.height + gap <= view.height ? { left: alongX, top: bottom + gap } : null;
  const above = target.top - gap - card.height >= gap ? { left: alongX, top: target.top - gap - card.height } : null;
  const after = right + gap + card.width + gap <= view.width ? { left: right + gap, top: alongY } : null;
  const before = target.left - gap - card.width >= gap ? { left: target.left - gap - card.width, top: alongY } : null;
  // A full-height panel is pointed at from its side, not from under its foot.
  const tall = target.height > view.height / 2;
  return (tall ? (after ?? before ?? below ?? above) : (below ?? above ?? after ?? before)) ?? middle;
}
