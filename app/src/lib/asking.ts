// Lookups that ask sites outside can take a long time, and the web view opens
// only six connections to the backend, two of them for live updates. A lookup
// made for the song on screen is given a `leave` signal: only a couple run at
// once, and it's dropped when nothing is showing that song any more, so fast
// skipping can't hold up everything else.

const AT_ONCE = 2;
let busy = 0;
let waiting: (() => void)[] = [];
const hurried = new WeakSet<AbortSignal>();
/** How to start the request a signal is queued with, now. */
const queued = new WeakMap<AbortSignal, () => void>();

/** What a dropped lookup fails with. Whoever asked has moved on. */
export function letGo(): DOMException {
  return new DOMException("No longer wanted.", "AbortError");
}

/** Waits for a lookup's turn. Call what it returns when the lookup ends. */
export function turn(leave: AbortSignal): Promise<() => void> {
  return new Promise((go, drop) => {
    if (leave.aborted) return drop(letGo());
    const clear = () => {
      waiting = waiting.filter((w) => w !== start);
      leave.removeEventListener("abort", give);
      queued.delete(leave);
    };
    const start = () => {
      clear();
      busy++;
      go(() => {
        busy--;
        if (busy < AT_ONCE) waiting[0]?.();
      });
    };
    const give = () => {
      clear();
      drop(letGo());
    };
    if (busy < AT_ONCE || hurried.has(leave)) return start();
    waiting.push(start);
    leave.addEventListener("abort", give);
    queued.set(leave, start);
  });
}

/** A controller for lookups that don't queue, for what the user is watching
 *  (the lyrics, a video). They're still dropped on leaving. */
export function urgent(): AbortController {
  const c = new AbortController();
  hurried.add(c.signal);
  return c;
}

/** Something else now waits for this lookup too: it stops queueing. */
function hurry(leave: AbortSignal) {
  hurried.add(leave);
  queued.get(leave)?.();
}

/**
 * One lookup that several places may be waiting for. It's dropped once all
 * of them have left. A caller without a `leave` signal (a page the user
 * opened) never waits a turn, and keeps the lookup going once it joins.
 */
export class Asking<T> {
  readonly answer: Promise<T>;
  #stop = new AbortController();
  #waiting = 0;
  #kept = false;
  #done = false;

  /** `first` is the signal of whoever is asking. `run` gets none when they
   *  gave none: an ordinary request. Call `join` with it too. */
  constructor(run: (leave?: AbortSignal) => Promise<T>, first?: AbortSignal) {
    if (first && hurried.has(first)) hurried.add(this.#stop.signal);
    this.answer = run(first ? this.#stop.signal : undefined);
    const done = () => (this.#done = true);
    this.answer.then(done, done);
  }

  /** Given up on: ask again rather than join. */
  get dropped(): boolean {
    return this.#stop.signal.aborted;
  }

  join(leave?: AbortSignal): Promise<T> {
    if (!leave) {
      this.#kept = true;
      hurry(this.#stop.signal);
      return this.answer;
    }
    if (hurried.has(leave)) hurry(this.#stop.signal);
    this.#waiting++;
    const left = () => {
      if (--this.#waiting === 0 && !this.#kept && !this.#done) this.#stop.abort();
    };
    if (leave.aborted) left();
    else leave.addEventListener("abort", left, { once: true });
    return this.answer;
  }
}
