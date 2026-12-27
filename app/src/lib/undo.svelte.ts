// Undo for edits to a list, one mechanism for all of them: whatever makes an
// edit pushes how to take it back, and Ctrl+Z (or the toast's Undo button)
// takes back the latest one. Playlist edits use it today (removing songs,
// reordering); other edits can push the same way.

interface Step {
  /** What was done, for the toast ("Removed 3 songs from Gym"). */
  text: string;
  /** Takes it back; throws if it can't. */
  run: () => Promise<void>;
}

/** Steps remembered; the oldest drop off. */
const KEEP = 20;

export class Undo {
  #steps: Step[] = [];
  /** The toast offering Undo for the latest step, until it's used or fades. */
  toast = $state<{ text: string; id: number } | null>(null);
  #n = 0;
  /** What a failed undo says. */
  onError: (e: unknown) => void = () => {};

  get canUndo(): boolean {
    return this.#steps.length > 0;
  }

  /** Remembers a step; `toast` offers Undo for it on screen (otherwise it's Ctrl+Z only). */
  push(text: string, run: () => Promise<void>, toast = true) {
    this.#steps.push({ text, run });
    if (this.#steps.length > KEEP) this.#steps.shift();
    this.toast = toast ? { text, id: ++this.#n } : null;
  }

  /** Takes back the latest step. False when there's nothing to undo. */
  async undo(): Promise<boolean> {
    const step = this.#steps.pop();
    this.toast = null;
    if (!step) return false;
    try {
      await step.run();
    } catch (e) {
      this.onError(e);
    }
    return true;
  }

  dismiss() {
    this.toast = null;
  }
}
