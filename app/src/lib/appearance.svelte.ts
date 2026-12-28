// The look the user picked, on the page: theme.ts works out the tokens, this
// lays them over the stylesheet's and keeps up with the playing cover.
import { getContext, setContext } from "svelte";
import { look, type Look } from "./theme";
import type { View } from "./view.svelte";

export class Appearance {
  #view: View;
  /** The playing cover's color; the shell passes it on from the player. */
  cover = $state<string | null>(null);
  /** The cover's color counts only where the look follows it. */
  readonly look: Look = $derived.by(() => {
    const v = this.#view;
    return look({
      theme: v.theme,
      surface: v.surface,
      tuning: v.tuning,
      main: v.customMain,
      accent: v.customAccent,
      cover: v.theme === "cover" ? this.cover : null,
    });
  });

  constructor(view: View) {
    this.#view = view;
  }

  /** The full view is always dark, in the cover's own color. */
  get night(): boolean {
    return this.#view.fullScreen;
  }

  /** The one bright color in use: the cover's, made to read on this theme, or the theme's own. */
  get accent(): string | null {
    return this.night ? this.cover : this.look.accentFor(this.cover);
  }

  /** Read by whatever paints with the tokens' values, so it paints again when they change. */
  get painted(): unknown {
    void this.night;
    void this.accent;
    return this.look;
  }
}

const KEY = Symbol("appearance");

export function provideAppearance(a: Appearance): Appearance {
  return setContext(KEY, a);
}

export function useAppearance(): Appearance | undefined {
  return getContext<Appearance | undefined>(KEY);
}

let laid: string[] = [];

/** Lays a look's tokens on the page, taking off the last one's. */
export function layTokens(tokens: Record<string, string>, on: HTMLElement = document.documentElement) {
  for (const name of laid) if (!(name in tokens)) on.style.removeProperty(`--${name}`);
  for (const [name, value] of Object.entries(tokens)) on.style.setProperty(`--${name}`, value);
  laid = Object.keys(tokens);
}
