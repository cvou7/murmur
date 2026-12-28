// The glass surfaces' picture, for the parts that draw it again (a bar
// that stays put needs it behind itself to cover what scrolls under it).
import { getContext, setContext } from "svelte";
import type { Sheet } from "./backdrop";

export interface Glass {
  /** A glass surface is picked. */
  readonly on: boolean;
  /** The playing song's cover, or null. */
  readonly art: string | null;
  /** Another value whenever the picture's look changes. */
  readonly look: unknown;
  /** How strongly liquid glass bends it along the panels' edges; null on frosted glass. */
  readonly bend: number | null;
  /** Where those panels are. */
  readonly sheets: readonly Sheet[];
}

const KEY = Symbol("glass");

export function provideGlass(g: Glass): Glass {
  return setContext(KEY, g);
}

export function useGlass(): Glass | undefined {
  return getContext<Glass | undefined>(KEY);
}
