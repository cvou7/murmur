// Recently opened pages, kept while the app runs, so going back to an artist
// shows it at once while a fresh copy is asked for quietly behind it.

const KEEP = 60;

export class Recent<T = unknown> {
  #map = new Map<string, T>();
  constructor(private keep = KEEP) {}

  get(key: string): T | undefined {
    const v = this.#map.get(key);
    if (v !== undefined) {
      this.#map.delete(key);
      this.#map.set(key, v);
    }
    return v;
  }

  set(key: string, value: T) {
    this.#map.delete(key);
    this.#map.set(key, value);
    while (this.#map.size > this.keep) {
      const oldest = this.#map.keys().next().value as string;
      this.#map.delete(oldest);
    }
  }

  get size(): number {
    return this.#map.size;
  }
}

/** Artist page sections by their request path (about 20 artists' worth). */
export const recentArtistPages = new Recent();
