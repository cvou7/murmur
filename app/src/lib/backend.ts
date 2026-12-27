// Connecting to the backend. In the desktop app the Tauri side finds the
// backend's port, and starts the backend if nothing is answering. In a plain
// browser (UI development) it only checks the address it's given.

import { invoke, isTauri } from "@tauri-apps/api/core";
import { get, setBaseUrl, setKey, whenRefused } from "./api";

export interface Connection {
  url: string;
  modules: string[];
}

interface Ensured {
  url: string;
  key: string;
  started_by_app: boolean;
}

// A plain browser is only used for UI work, so it talks to the development backend.
const DEV_URL = import.meta.env.VITE_MURMUR_URL ?? "http://127.0.0.1:8653";
// What's in .dev/config.key. Given only when the development server is started
// with it: the server hands its pages to anything that asks, so by default it
// must not know the key. The desktop app never gets it from there.
const DEV_KEY = import.meta.env.VITE_MURMUR_KEY ?? "";

export async function connect(): Promise<Connection> {
  let base = DEV_URL;
  let key: string = DEV_KEY;
  if (isTauri()) {
    // Errors here are plain text written for the user.
    const ensured = await invoke<Ensured>("ensure_backend");
    base = ensured.url;
    key = ensured.key;
    whenRefused(() => void readKeyAgain(key));
  }
  if (!key) {
    throw new Error(
      "A browser needs the backend's key. Start the page with VITE_MURMUR_KEY set to what's in .dev/config.key (see the README).",
    );
  }
  setBaseUrl(base);
  setKey(key);
  const { modules } = await get<{ modules: string[] }>("/api/modules");
  return { url: base, modules };
}

let reading = false;

/**
 * The backend no longer takes the key: its key file was deleted, or another
 * backend took its place while the app was open. With a new key everything on
 * screen, pictures included, needs new addresses, so the page starts over.
 */
async function readKeyAgain(had: string) {
  if (reading) return;
  reading = true;
  try {
    if ((await invoke<Ensured>("ensure_backend")).key !== had) location.reload();
  } catch {
    /* the refused request already said so */
  } finally {
    reading = false;
  }
}

/**
 * Restarts the backend so a restored backup takes effect. False
 * when the app didn't start the backend (development), or isn't the desktop
 * app: the user restarts it then.
 */
export async function restartBackend(): Promise<boolean> {
  if (!isTauri()) return false;
  return invoke<boolean>("restart_backend");
}
