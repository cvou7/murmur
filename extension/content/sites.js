// Where Murmur's button goes on each site. A site can move things around at
// any time, so every place is a list of guesses, and when none fits the
// button floats in the corner instead of disappearing.

(() => {
  const first = (...selectors) => {
    for (const s of selectors) {
      const e = [...document.querySelectorAll(s)].find((x) => x.getClientRects().length > 0);
      if (e) return e;
    }
    return null;
  };
  const text = (s) => first(s)?.textContent.trim() || undefined;
  const { parse } = globalThis.MurmurLinks;

  /** The channel ID behind an @name, from the page itself. */
  async function channelId(link) {
    const res = await fetch(link.url, { credentials: "omit" });
    return (await res.text()).match(/"externalId":"(UC[A-Za-z0-9_-]{22})"/)?.[1] ?? null;
  }

  const SITES = {
    "www.youtube.com": {
      // Before the like button's row, or in a channel's row of buttons.
      page: {
        place(link) {
          if (link.kind === "song") {
            const row = first("ytd-watch-metadata #actions-inner #menu", "ytd-watch-metadata #actions #menu");
            return row && { parent: row.parentElement, before: row, height: 36 };
          }
          const row = first("yt-page-header-renderer yt-flexible-actions-view-model", "#channel-header #buttons");
          return row && { parent: row, height: 36 };
        },
        names: (link) =>
          link.kind === "song"
            ? { title: text("ytd-watch-metadata h1"), artist: text("ytd-watch-metadata ytd-channel-name a") }
            : { title: text("yt-page-header-renderer h1, #channel-header ytd-channel-name") },
      },
    },
    "music.youtube.com": {
      page: {
        // The player bar has the playing song; this is for artist and album pages.
        link: (link) => (link?.kind === "song" ? null : link),
        place() {
          const row = first(
            "ytmusic-responsive-header-renderer #action-buttons",
            "ytmusic-immersive-header-renderer .buttons",
            "ytmusic-detail-header-renderer .buttons",
          );
          return row && { parent: row, height: 36 };
        },
        names: () => ({
          title: text("ytmusic-responsive-header-renderer h1, ytmusic-immersive-header-renderer .title, ytmusic-detail-header-renderer .title"),
        }),
      },
      player: {
        link: () => parse(document.querySelector("#movie_player a.ytp-title-link, ytmusic-player a.ytp-title-link")?.href ?? "") ?? parse(location.href),
        place() {
          const row = first("ytmusic-player-bar .middle-controls-buttons", "ytmusic-player-bar .middle-controls");
          return row && { parent: row, height: 32 };
        },
        names: () => ({ title: text("ytmusic-player-bar .title"), artist: text("ytmusic-player-bar .byline a") }),
      },
    },
    "soundcloud.com": {
      page: {
        place(link) {
          const row =
            link.kind === "artist"
              ? first(".userInfoBar__buttons .sc-button-group", ".profileHeader .sc-button-group")
              : first(".listenEngagement .soundActions .sc-button-group", ".listenEngagement .sc-button-group");
          return row && { parent: row, height: 32 };
        },
        names: (link) =>
          link.kind === "artist"
            ? { title: text(".profileHeaderInfo__userName") }
            : { title: text(".soundTitle__title"), artist: text(".soundTitle__username") },
      },
      player: {
        link: () => parse(document.querySelector(".playbackSoundBadge__titleLink")?.href ?? ""),
        place() {
          const row = first(".playbackSoundBadge__actions");
          return row && { parent: row, height: 26 };
        },
        names: () => ({ title: document.querySelector(".playbackSoundBadge__titleLink")?.title || undefined, artist: text(".playbackSoundBadge__lightLink") }),
      },
    },
  };

  globalThis.MurmurSites = { here: SITES[location.hostname] ?? {}, channelId };
})();
