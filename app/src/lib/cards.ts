// The parts of Now Playing, in its panel or in one of their own.

import type { ComponentProps } from "svelte";
import type Icon from "../components/Icon.svelte";
import type { CardId } from "./layout";

export const CARD_ICONS: Record<CardId, ComponentProps<typeof Icon>["name"]> = {
  "card.cover": "image",
  "card.title": "songs",
  "card.lyrics": "lyrics",
  "card.soundcloud": "info",
  "card.comments": "waveform",
  "card.credits": "info",
  "card.artists": "artist",
  "card.next": "queue",
};

/** What a part needs: the modules that are on. */
export interface CardModules {
  lyrics: boolean;
  search: boolean;
  credits: boolean;
  artists: boolean;
}

/** Whether the module behind a part is on. */
export function cardExists(id: CardId, on: CardModules): boolean {
  switch (id) {
    case "card.lyrics":
      return on.lyrics;
    case "card.soundcloud":
    case "card.comments":
      return on.search;
    case "card.credits":
      return on.credits;
    case "card.artists":
      return on.search || on.artists;
    default:
      return true;
  }
}
