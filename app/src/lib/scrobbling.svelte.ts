// The player bar's scrobbling switch: one toggle for every
// connected service (Last.fm, ListenBrainz), the same as the "Scrobble"
// switches in Settings. Off pauses everything sent to the services, now
// playing included; Murmur's own play log carries on.

import { getContext, setContext } from "svelte";
import * as lf from "./lastfm";
import type { Library } from "./library.svelte";

const KEY = Symbol("scrobbling");

export function provideScrobbling(s: Scrobbling) {
  setContext(KEY, s);
}

/** The switch, or null when neither service's module is on. */
export function useScrobbling(): Scrobbling | null {
  return getContext<Scrobbling | undefined>(KEY) ?? null;
}

export class Scrobbling {
  statuses = $state<Partial<Record<lf.Service, lf.Status>>>({});
  /** Goes up when the player bar changes the switch, so Settings reads it again. */
  version = $state(0);

  constructor(
    private services: lf.Service[],
    private library: Library,
  ) {}

  /** The services with an account connected. */
  get connected(): lf.Service[] {
    return this.services.filter((s) => this.statuses[s]?.connected);
  }

  /** On while any connected service is being sent plays. */
  get on(): boolean {
    return this.connected.some((s) => this.statuses[s]?.scrobble);
  }

  async load() {
    const got = await Promise.all(this.services.map((s) => lf.status(s).then((st) => [s, st] as const).catch(() => null)));
    const next: Partial<Record<lf.Service, lf.Status>> = {};
    for (const g of got) if (g) next[g[0]] = g[1];
    this.statuses = next;
  }

  async toggle() {
    const want = !this.on;
    try {
      await Promise.all(this.connected.map((s) => lf.setSettings(s, { scrobble: want })));
    } catch (e) {
      this.library.say(e);
    }
    await this.load();
    this.version++;
  }
}
