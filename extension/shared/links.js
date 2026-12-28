// What a link points at: a song, an artist or an album on YouTube, YouTube
// Music or SoundCloud. Shared by the pages, the popup and the background, so
// it's a plain script that sets one global. Murmur checks every link again
// with its own rules; this only decides which buttons to show.

(() => {
  const RESERVED = new Set(
    ("discover search stream you charts upload settings messages notifications pages terms-of-use pro mobile jobs " +
      "imprint people tags feed signin logout connect artists creators popular").split(" "),
  );
  const TABS = new Set(
    "sets tracks likes reposts albums popular-tracks followers following comments spotlight toptracks".split(" "),
  );
  const slug = (s) => /^[A-Za-z0-9_-]+$/.test(s);
  const song = (site, url) => ({ kind: "song", site, url });
  const page = (kind, site, id, url) => ({ kind, site, id, url });

  function youtube(u, parts, music) {
    const host = music ? "music.youtube.com" : "www.youtube.com";
    const video = (id) => (/^[A-Za-z0-9_-]{11}$/.test(id ?? "") ? song("youtube", `https://${host}/watch?v=${id}`) : null);
    const [a, b] = parts;
    if (a === "watch") return video(u.searchParams.get("v"));
    if (!music && ["shorts", "live", "embed"].includes(a)) return video(b);
    if ((a === "channel" || a === "browse") && /^UC[A-Za-z0-9_-]{22}$/.test(b ?? ""))
      return page("artist", "youtube", b, `https://${host}/channel/${b}`);
    if (a === "browse" && /^MPREb_[A-Za-z0-9_-]{4,54}$/.test(b ?? ""))
      return page("release", "youtube", b, `https://music.youtube.com/browse/${b}`);
    // A channel by its @name: the page itself says which channel it is.
    if (!music && /^@[^/]+$/.test(decodeURIComponent(a ?? "")))
      return page("artist", "youtube", null, `https://${host}/${a}`);
    return null;
  }

  function soundcloud(parts) {
    const [user, second, third] = parts;
    if (!user || !slug(user) || RESERVED.has(user.toLowerCase())) return null;
    const u = user.toLowerCase();
    const artist = page("artist", "soundcloud", u, `https://soundcloud.com/${u}`);
    if (!second) return artist;
    const s = second.toLowerCase();
    if (s === "sets" && third && slug(third)) {
      const id = `${u}/sets/${third.toLowerCase()}`;
      return page("release", "soundcloud", id, `https://soundcloud.com/${id}`);
    }
    if (TABS.has(s)) return parts.length === 2 ? artist : null;
    if (!slug(second)) return null;
    // A private song's share link keeps its secret part.
    if (parts.length === 3 && /^s-[A-Za-z0-9_-]+$/.test(third)) return song("soundcloud", `https://soundcloud.com/${u}/${s}/${third}`);
    return parts.length === 2 ? song("soundcloud", `https://soundcloud.com/${u}/${s}`) : null;
  }

  /** `{kind: "song"|"artist"|"release", site, url, id?}`, or null. */
  function parse(input) {
    let u;
    try {
      u = new URL(input);
    } catch {
      return null;
    }
    if (!/^https?:$/.test(u.protocol) || u.port || u.username || u.password) return null;
    const host = u.hostname.toLowerCase().replace(/^(www|m)\./, "");
    const parts = u.pathname.split("/").filter(Boolean);
    try {
      if (host === "youtube.com") {
        // Links in descriptions go through a redirect page.
        if (parts[0] === "redirect") return parse(u.searchParams.get("q") ?? "");
        return youtube(u, parts, false);
      }
      if (host === "music.youtube.com") return youtube(u, parts, true);
      if (host === "youtu.be") return parts.length === 1 ? youtube(new URL(`https://youtube.com/embed/${parts[0]}`), ["embed", parts[0]], false) : null;
      if (host === "soundcloud.com") return soundcloud(parts);
      if (host === "on.soundcloud.com" && parts.length === 1 && slug(parts[0]))
        return song("soundcloud", `https://on.soundcloud.com/${parts[0]}`);
    } catch {
      /* a badly encoded address */
    }
    return null;
  }

  globalThis.MurmurLinks = { parse };
})();
