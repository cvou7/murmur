// Library songs' release dates, as precise as known ("2024", "2024-05",
// "2024-05-16"), for the Released column: from the file's
// date tag, what the site said when the song was added, or the download's
// own metadata. The backend reads file tags in the background, so while it
// says it's still reading, this asks again a little later.
import { get } from "./api";

const AGAIN_MS = 4000;

class TrackYears {
  byId = $state<Record<string, string>>({});
  #loading: Promise<void> | null = null;
  #seenVersion = -1;

  of(id: number): string | null {
    return this.byId[String(id)] ?? null;
  }

  /** Reads the years once per library version (a song added or changed). */
  want(version: number) {
    void this.ready(version);
  }

  /** `want`, resolving when the read under way, if any, has answered. */
  ready(version: number): Promise<void> {
    if (this.#loading) return this.#loading;
    if (version === this.#seenVersion) return Promise.resolve();
    this.#seenVersion = version;
    return this.#load(6);
  }

  #load(tries: number): Promise<void> {
    this.#loading = this.#read(tries).finally(() => (this.#loading = null));
    return this.#loading;
  }

  async #read(tries: number) {
    try {
      const r = await get<{ years: Record<string, string>; reading: boolean }>("/api/tracks/years");
      this.byId = r.years ?? {};
      if (r.reading && tries > 1) setTimeout(() => void this.#load(tries - 1), AGAIN_MS);
    } catch {
      // No years shown; asked again when the library changes.
    }
  }
}

export const trackYears = new TrackYears();
