// The player bar's Discord switch: the same on/off as the one in
// Settings, for when you want your status off right now. Only with the
// Discord module on, and only once an application ID is set (without one
// there's nothing to switch).

import { getContext, setContext } from "svelte";
import { get, put } from "./api";
import type { Library } from "./library.svelte";

const KEY = Symbol("discord-presence");

export function provideDiscordPresence(d: DiscordPresence) {
  setContext(KEY, d);
}

/** The switch, or null when the Discord module is off. */
export function useDiscordPresence(): DiscordPresence | null {
  return getContext<DiscordPresence | undefined>(KEY) ?? null;
}

/** What keeps the song playing off Discord (from the backend). */
export type Hidden = { kind: "song" } | { kind: "playlist"; ref: number } | { kind: "folder"; ref: string };

interface Remote {
  enabled: boolean;
  client_id: string;
  /** Murmur has an application ID of its own, so none has to be typed. */
  built_in?: boolean;
  hidden: Hidden | null;
}

export class DiscordPresence {
  enabled = $state(false);
  hasId = $state(false);
  /** Why the song playing isn't shown, when a "Don't show on Discord" list has it. */
  hidden = $state<Hidden | null>(null);
  #timer: ReturnType<typeof setInterval> | undefined;
  /** Goes up when the player bar changes the switch, so Settings reads it again. */
  version = $state(0);

  constructor(private library: Library) {}

  #apply(s: Remote) {
    this.enabled = s.enabled;
    this.hasId = s.built_in === true || s.client_id.trim() !== "";
    this.hidden = s.hidden ?? null;
  }

  /** Keeps `hidden` current as songs change (the backend decides, a moment after each song starts). */
  start() {
    void this.load();
    this.#timer = setInterval(() => void this.load(), 3000);
  }

  stop() {
    clearInterval(this.#timer);
  }

  async load() {
    try {
      this.#apply(await get<Remote>("/api/discord"));
    } catch {
      /* the switch just stays hidden */
    }
  }

  async toggle() {
    try {
      this.#apply(await put<Remote>("/api/discord/settings", { enabled: !this.enabled }));
    } catch (e) {
      this.library.say(e);
    }
    this.version++;
  }
}
