// Windows media keys and the media overlay. The desktop shell owns the
// system integration; this passes it what's playing and turns key presses
// into player commands. In a plain browser it does nothing.

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { url } from "./api";
import { itemCover, type Player } from "./player.svelte";

export interface MediaInfo {
  title: string | null;
  artist: string | null;
  cover: string | null;
  duration: number | null;
  playing: boolean;
  active: boolean;
}

export function mediaInfo(p: Player): MediaInfo {
  const c = p.current;
  const cover = itemCover(c);
  return {
    title: c?.title ?? null,
    artist: c?.artist ?? null,
    // Windows fetches the cover itself, so it needs a full address.
    cover: cover && cover.startsWith("/") ? url(cover) : cover,
    duration: p.view?.duration ?? null,
    playing: p.playing,
    active: c != null,
  };
}

let last = "";

export function updateMedia(info: MediaInfo) {
  if (!isTauri()) return;
  const key = JSON.stringify(info);
  if (key === last) return;
  last = key;
  invoke("media_update", { info }).catch(() => {
    /* no media overlay on this system */
  });
}

/** Media keys and overlay buttons. Returns a function that stops listening. */
export function listenMediaKeys(p: Player): () => void {
  if (!isTauri()) return () => {};
  const off = listen<string>("media-control", (e) => {
    switch (e.payload) {
      case "play":
        if (!p.playing) p.toggle();
        break;
      case "pause":
      case "stop":
        p.pause();
        break;
      case "toggle":
        p.toggle();
        break;
      case "next":
        p.next();
        break;
      case "previous":
        p.previous();
        break;
    }
  });
  return () => {
    off.then((f) => f());
  };
}
