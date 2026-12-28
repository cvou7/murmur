// Things the browser extension added while you were in the browser.
// The backend counts them; when Murmur's window comes back into focus and the
// count has moved, the lists are read again. No open connection is needed.

import { get } from "./api";

export class BrowserAdds {
  #seen: number | null = null;

  constructor(private onAdded: () => void) {}

  start() {
    void this.check();
    window.addEventListener("focus", this.check);
  }

  stop() {
    window.removeEventListener("focus", this.check);
  }

  check = async () => {
    try {
      const { changes } = await get<{ changes: number }>("/api/extension");
      const moved = this.#seen !== null && changes !== this.#seen;
      this.#seen = changes;
      if (moved) this.onAdded();
    } catch {
      /* looked at again the next time */
    }
  };
}
