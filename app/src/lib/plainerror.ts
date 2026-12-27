// Errors in plain words: what happened and what to do,
// with the technical text only under Details. Murmur's own sentences are
// already plain and pass through; text from mpv, yt-dlp, the system or the
// database is replaced.

export interface PlainError {
  text: string;
  /** What was really said, when `text` replaces it. */
  raw: string | null;
}

// yt-dlp and ffmpeg shout; "Error:" in a sentence isn't them.
const LOUD = /\b(ERROR|WARNING):\s/;
const TECHNICAL =
  /^\s*(mpv:|mpv (isn't|stopped|didn't|is too old|exited|started)|starting mpv|database error)|\(os error \d+\)|urlopen error|\[errno|error sending request|http error \d{3}|traceback \(|database is locked|constraint failed|disk i\/o|yt-dlp (failed|took too long)|(reading|running|starting) yt-dlp|at line \d+ column \d+|no space left|dns error/i;

/** The first that fits wins. */
const CAUSES: readonly [RegExp, string][] = [
  [/no space left|disk( is)? full|not enough (disk )?space|os error 112/i, "The disk is full. Free some space, then try again."],
  [/permission denied|access is denied|readonly database/i, "Murmur isn't allowed to open or save that file. Check the folder's permissions."],
  [/no such file|cannot find the (file|path)|os error [23]\b/i, "A file couldn't be found. It may have been moved or deleted."],
  [/database|constraint failed|disk i\/o/i, "Murmur couldn't read or save its library. Try again, and restart Murmur if it keeps happening."],
  [/DRM/, "This song is protected and can't be played in Murmur."],
  [/confirm your age|age.?restricted/i, "This song is age-restricted on YouTube, so it can't be had without signing in."],
  [/\b403\b|forbidden|sign in|not a bot|confirm you/i, "The site turned the request away (it may think it's a bot). Try again later, or without your VPN or on another server."],
  [/urlopen error|name resolution|getaddrinfo|error sending request|dns error|network|timed? ?out|took too long|connection (refused|reset|closed|aborted|failed)|unreachable/i, "Couldn't reach the site. Check your internet connection or VPN, then try again."],
  [/\b404\b|unavailable|private|removed|deleted|video not found/i, "The song seems to be gone or unavailable on the site. Try another copy."],
  [/too old/i, "mpv is too old for Murmur. Update it, then try again."],
  [/audio output|audio device|\bao\b/i, "The audio output couldn't be opened. Check the output device in Settings."],
  [/unrecognized file format|unsupported|demuxer|failed to recognize/i, "No playable stream came back. It's usually brief, so try again."],
  [/\bmpv\b/i, "The audio player stopped working. Try again, and restart Murmur if it keeps happening."],
  [/yt-dlp/i, "The site couldn't be read. Try again, and update yt-dlp if it keeps happening."],
];

/** The raw text behind each sentence that replaced one, for Details. */
const replaced = new Map<string, string>();

export function plainError(raw: string): PlainError {
  if (!LOUD.test(raw) && !TECHNICAL.test(raw)) return { text: raw, raw: null };
  const text = CAUSES.find(([re]) => re.test(raw))?.[1] ?? "That didn't work. Try again.";
  replaced.set(text, raw);
  return { text, raw };
}

/** The technical text a shown sentence stands for, if it stands for one. */
export function rawOf(text: string | null | undefined): string | null {
  return (text && replaced.get(text)) || null;
}
