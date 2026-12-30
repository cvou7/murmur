// Opening Murmur when the user signs in to Windows. The desktop shell reads and
// writes it (startup.rs); a plain browser has no such thing.

import { invoke, isTauri } from "@tauri-apps/api/core";

export interface Startup {
  supported: boolean;
  /** Whether this copy of Murmur may change it. */
  installed: boolean;
  on: boolean;
  minimized: boolean;
}

/** Null where there is no such setting. */
export async function startupState(): Promise<Startup | null> {
  if (!isTauri()) return null;
  try {
    const state = await invoke<Startup>("startup_state");
    return state?.supported ? state : null;
  } catch {
    return null;
  }
}

export function setStartup(on: boolean, minimized: boolean): Promise<Startup> {
  return invoke<Startup>("set_startup", { on, minimized });
}
