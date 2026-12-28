import { afterEach, describe, expect, it } from "vitest";
import { searchSettings } from "./settingssearch";

const page = `
  <div data-section="playback" data-name="Playback">
    <section>
      <h3>Sound</h3>
      <div class="toggle-row" id="crossfade">Crossfade</div>
      <details><summary>Advanced</summary><div class="setting" id="speed">Playback speed</div></details>
    </section>
  </div>
  <div data-section="devices" data-name="Devices">
    <section id="phone">
      <h3 data-words="subsonic">Phone apps</h3>
      <div class="toggle-row" id="connect">Let phone apps connect</div>
    </section>
    <section id="extension"><h3>Browser extension</h3><p>Add songs from web pages.</p></section>
  </div>`;

let stop = () => {};
afterEach(() => stop());

function search(query: string) {
  stop();
  document.body.innerHTML = page;
  let found: Set<string> | null = null;
  const s = searchSettings(document.body, query, (ids) => (found = ids));
  stop = s.stop;
  const shown = (id: string) => !document.getElementById(id)!.closest("[data-miss]");
  return { sections: () => [...(found ?? [])], shown, stop: s.stop };
}

describe("search in Settings", () => {
  it("shows the settings that match, wherever they are", () => {
    const r = search("cross");
    expect(r.sections()).toEqual(["playback"]);
    expect([r.shown("crossfade"), r.shown("speed"), r.shown("phone")]).toEqual([true, false, false]);
  });

  it("opens the fold a match is in, and closes it afterwards", () => {
    const r = search("speed");
    const fold = document.querySelector("details")!;
    expect(fold.open).toBe(true);
    r.stop();
    expect(fold.open).toBe(false);
  });

  it("finds a whole part by its heading, extra words or its section's name", () => {
    expect(search("subsonic").shown("connect")).toBe(true);
    expect(search("devices").shown("extension")).toBe(true);
    const r = search("web pages");
    expect([r.shown("extension"), r.shown("phone")]).toEqual([true, false]);
  });

  it("matches the start of words only", () => {
    expect(search("fade").sections()).toEqual([]);
  });

  it("says when nothing matches", () => {
    expect(search("zebra").sections()).toEqual([]);
  });
});
