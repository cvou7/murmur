import assert from "node:assert/strict";
import { test } from "node:test";
import { Murmur } from "../shared/murmur.js";

/** Murmur on some ports. `on[port]` answers (method, path, key, body) with [status, json]. */
function setup(on, keys) {
  let kept = keys ? { keys } : {};
  const calls = [];
  const murmur = new Murmur({
    storage: { get: async () => kept, set: async (v) => void (kept = { ...kept, ...v }) },
    fetch: async (url, init) => {
      const u = new URL(url);
      assert.equal(u.hostname, "127.0.0.1");
      const answer = on[u.port];
      if (!answer) throw new TypeError("Failed to fetch");
      const path = u.pathname + u.search;
      calls.push(`${u.port} ${init.method} ${path}`);
      const [status, json] = answer(init.method, path, init.headers["x-murmur-extension"], init.body && JSON.parse(init.body));
      return new Response(JSON.stringify(json), { status });
    },
  });
  return { murmur, calls, keys: () => kept.keys };
}

const song = { kind: "song", site: "youtube", url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ" };

function backend({ modules = ["downloads", "later", "playlists", "playlist_import"], on_add = "ask", site = true } = {}) {
  const sent = {};
  const answer = (method, path, key, body) => {
    if (key !== "k") return [403, { error: "no" }];
    sent[path] = body;
    if (path === "/api/extension/hello") return [200, { modules }];
    if (path === "/api/playlist_import/song")
      return site ? [200, { url: song.url, title: "Site title", artist: "A", duration: 9, source_id: "", library: null }] : [502, { error: "The site didn't answer" }];
    if (path === "/api/tracks") return [201, { track: { id: 7, title: body.title }, added: true }];
    if (path === "/api/later") return [201, { added: true }];
    if (path === "/api/playlists/3/tracks") return [200, { added: 1 }];
    if (path === "/api/downloads/settings") return [200, { on_add }];
    if (path === "/api/downloads") return [202, { result: "queued", job: { id: 5 } }];
    return [404, { error: path }];
  };
  return { answer, sent };
}

test("nothing is asked before a browser is connected", async () => {
  const { murmur, calls } = setup({ 8643: () => [200, {}] });
  await assert.rejects(murmur.hello(), { why: "unconnected" });
  assert.deepEqual(calls, []);
});

test("connecting tries both ports and keeps the key", async () => {
  const { murmur, keys } = setup({ 8653: (m, p, k, b) => (b.code === "123456" ? [200, { key: "k" }] : [403, { error: "wrong" }]) });
  await assert.rejects(murmur.connect("1", "Chrome"), { why: "failed", message: "wrong" });
  await murmur.connect("123456", "Chrome");
  assert.deepEqual(keys(), { 8653: "k" });
  await assert.rejects(setup({}).murmur.connect("1", "x"), { why: "offline" });
});

test("an installed Murmur without the extension doesn't keep a newer one from connecting", async () => {
  const old = () => [403, { error: "browser extensions are not allowed" }];
  const both = setup({ 8643: old, 8653: () => [200, { key: "k" }] });
  await both.murmur.connect("123456", "Chrome");
  assert.deepEqual(both.keys(), { 8653: "k" });
  await assert.rejects(setup({ 8643: old }).murmur.connect("123456", "Chrome"), { message: /Update Murmur/ });
});

test("a key that stopped working is forgotten; a closed Murmur's isn't", async () => {
  const gone = setup({ 8643: () => [403, { error: "x" }] }, { 8643: "old" });
  await assert.rejects(gone.murmur.hello(), { why: "unconnected" });
  assert.deepEqual(gone.keys(), {});
  const closed = setup({}, { 8643: "k" });
  await assert.rejects(closed.murmur.hello(), { why: "offline" });
  assert.deepEqual(closed.keys(), { 8643: "k" });
});

test("adding uses the site's names, and offers or starts the download as Murmur is set", async () => {
  let b = backend();
  let r = await setup({ 8643: b.answer }, { 8643: "k" }).murmur.add("library", song, { title: "Page title" });
  assert.deepEqual(r, { did: "library", title: "Site title", offer: true });
  assert.deepEqual(b.sent["/api/tracks"], { url: song.url, title: "Site title", artist: "A", duration: 9 });

  b = backend({ on_add: "always" });
  r = await setup({ 8643: b.answer }, { 8643: "k" }).murmur.add("playlist", song, null, 3);
  assert.equal(r.did, "playlist");
  assert.equal(r.job, 5);
  assert.deepEqual(b.sent["/api/playlists/3/tracks"], { track_ids: [7] });

  b = backend({ on_add: "never" });
  r = await setup({ 8643: b.answer }, { 8643: "k" }).murmur.add("library", song);
  assert.equal(r.offer, undefined);
  assert.equal(b.sent["/api/downloads"], undefined);
});

test("the page's names are used only when the site can't be asked", async () => {
  const b = backend({ site: false });
  const { murmur } = setup({ 8643: b.answer }, { 8643: "k" });
  await murmur.add("later", song, { title: "Page title" });
  assert.equal(b.sent["/api/later"].title, "Page title");
  await assert.rejects(murmur.add("later", song), { message: "The site didn't answer" });
});
