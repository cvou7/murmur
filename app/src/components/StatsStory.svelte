<script lang="ts">
  // The moving view of a period's stats: one thing to a screen. Each page plays
  // its own animation when you reach it, scrolling only turns the page, and the
  // page's song plays in the ordinary player, as if it had been picked there.
  // The effects that answer the music are the app's own (React module): covers
  // and backdrop here only carry the classes it looks for.
  import { useMenus } from "../lib/entitymenu.svelte";
  import { onMount, untrack } from "svelte";
  import { accentOf } from "../lib/accent";
  import { coverUrl } from "../lib/api";
  import { nameKey, useArtists } from "../lib/artists.svelte";
  import { usePlayer } from "../lib/player.svelte";
  import { rowSpec } from "../lib/pages";
  import { artistsOf, counted, duration, statRow, type Report, type SongCount, type Summary } from "../lib/stats";
  import { bands, clamp, ease } from "../lib/storymotion";
  import { playSolo, prepare, releaseSolo } from "../lib/solo";
  import type { ItemSpec, Track } from "../lib/types";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";

  let { sum, report, library, title, onEnd }: { sum: Summary; report: Report; library: Map<number, Track>; title: string; onEnd?: () => void } = $props();

  const artists = useArtists();
  const player = usePlayer();

  const cover = (s: SongCount | undefined) => (s?.song.track_id != null ? coverUrl(s.song.track_id) : null);
  const by = (name: string) => sum.songs.filter((s) => artistsOf(s.song, artists).some((n) => nameKey(n) === nameKey(name)));

  // Fifth first, so the favourite arrives last.
  const top = $derived(sum.songs.slice(0, 5).reverse());
  const star = $derived(sum.artists[0]);
  const starSongs = $derived(star ? by(star.name) : []);
  const leaders = $derived(sum.artists.slice(0, 5));
  const leaderSongs = $derived(leaders.map((a) => by(a.name)));
  const river = $derived.by(() => {
    const mine = leaderSongs.map((songs) => new Set(songs.map((s) => s.index)));
    const daily = bands(report.events, (song, n) => mine[n].has(song), mine.length);
    // A long history is drawn in longer steps, so the bands stay readable.
    const step = Math.max(1, Math.ceil(daily.days.length / 40));
    const days = daily.days.filter((_, i) => i % step === 0);
    const plays = daily.plays.map((v) => days.map((_, i) => v.slice(i * step, (i + 1) * step).reduce((a, b) => a + b, 0)));
    return { days, plays };
  });
  const big = $derived.by(() => {
    if (!sum.busiest) return null;
    const on = sum.busiest.day.toDateString();
    const count = new Map<number, number>();
    const hours = Array<number>(24).fill(0);
    for (const e of report.events) {
      const d = new Date(e.at * 1000);
      if (e.skip || d.toDateString() !== on) continue;
      count.set(e.song, (count.get(e.song) ?? 0) + 1);
      hours[d.getHours()]++;
    }
    const songs = [...count].sort((a, b) => b[1] - a[1]).flatMap(([i]) => sum.songs.find((s) => s.index === i) ?? []);
    return { ...sum.busiest, songs, hours, most: Math.max(1, ...hours) };
  });
  const wall = $derived(sum.songs.filter((s) => s.song.track_id != null).slice(0, 18));
  const numbers = $derived(
    [
      [sum.plays, sum.plays === 1 ? "play" : "plays"],
      [sum.songs.length, "different songs"],
      [sum.artists.length, "artists"],
      sum.newArtists ? [sum.newArtists.length, "new artists"] : null,
      sum.busiest ? [sum.streak, "days in a row"] : null,
      sum.skips ? [sum.skips, "skips"] : null,
      sum.rated.length ? [sum.rated.length, "songs rated"] : null,
    ].filter((n) => n != null) as [number, string][],
  );

  // The columns are at least as wide as the longest figure, which is often
  // wider than a column in full screen once a count reaches the thousands.
  const widest = $derived(Math.max(...numbers.map(([v]) => v.toLocaleString().length)));

  const shortDay = (d: Date) => d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
  const longDay = (d: Date) => d.toLocaleDateString(undefined, { month: "long", day: "numeric" });

  // ----- Colours and waveforms of the songs on show ------------------------

  let colors = $state<Record<number, string>>({});
  const featured = $derived([...top, starSongs[0], ...leaderSongs.map((s) => s[0]), big?.songs[0]].filter((s): s is SongCount => !!s));

  $effect(() => {
    for (const s of featured) {
      const src = cover(s);
      if (src) void accentOf(src).then((c) => c && (colors[s.index] = c));
    }
  });
  const colorOf = (s: SongCount | undefined) => (s && colors[s.index]) || "var(--color-text-secondary)";

  // ----- Sound --------------------------------------------------------------

  /** The page's song, once its page has stayed put. */
  let sounding = $state<SongCount | null>(null);
  /** The last song asked for, and its place in the queue once that's known. */
  let played: { index: number; uid: number | null } | null = null;
  let full = $state(false);

  function specOf(s: SongCount): ItemSpec | null {
    const spec = rowSpec(statRow(s, library, artists));
    // A song only a service knows has nothing to play.
    return "url" in spec && spec.url?.startsWith("murmur:") ? null : spec;
  }

  // Left alone if it's already the song playing: the next page may share it.
  function play(s: SongCount) {
    const spec = specOf(s);
    if (!player || !spec) return;
    if (played?.index === s.index && (played.uid == null || (player.current?.uid === played.uid && player.playing))) return;
    const asked = { index: s.index, uid: null as number | null };
    played = asked;
    void playSolo(spec).then(
      (uid) => (asked.uid = uid),
      (e) => {
        if (played === asked) played = null;
        player.say(e instanceof Error ? e.message : String(e));
      },
    );
  }

  // Gets every song's waveform going, so it's there when its page is.
  $effect(() => {
    if (!player) return;
    void library;
    const specs = featured.filter((f, i) => featured.findIndex((g) => g.index === f.index) === i).flatMap((s) => specOf(s) || []);
    untrack(() => {
      for (let i = 0; i < specs.length; i += 8) void prepare(specs.slice(i, i + 8));
    });
  });

  // The cover behind, as in full screen; the last one stays under the next.
  const art = $derived(cover(sounding ?? sum.songs[0]));
  let under = $state<string | null>(null);
  let lastArt: string | null = null;
  $effect(() => {
    if (art === lastArt) return;
    under = lastArt;
    lastArt = art;
  });

  function leaveFull(e: KeyboardEvent) {
    if (!full || e.key !== "Escape") return;
    e.stopPropagation();
    full = false;
  }

  // ----- Motion -------------------------------------------------------------

  let story: HTMLElement;

  onMount(() => {
    const calm = window.matchMedia?.("(prefers-reduced-motion: reduce)");
    let candidate: SongCount | null = null;
    let held = 0;
    let frame = 0;
    let tall = story.clientHeight;
    // The top songs: one page that stays put, a song brought in per notch.
    let shown = { from: -1, to: -1, at: 0, start: 0 };
    // When each page on screen was reached; its animation runs from then.
    const reached = new Map<Element, number>();
    const lasts: Record<string, number> = { intro: 900, numbers: 1600, top: 800, artist: 1500, bands: 5000, day: 2000, end: 1500 };

    const all = (el: Element, part: string) => [...el.querySelectorAll<HTMLElement>(`[data-part="${part}"]`)];
    const styled = (n: HTMLElement | undefined, transform: string, opacity?: number) => {
      if (!n) return;
      n.style.transform = transform;
      if (opacity != null) n.style.opacity = String(opacity);
    };

    function draw(now: number) {
      const vh = story.clientHeight;
      const quiet = calm?.matches ?? false;
      // A slow float of the pages' own; what answers the music is React's.
      const float = (by: number, place = 0) => (quiet ? "" : `translateY(${(Math.sin(now / 1200 + place) * by).toFixed(2)}px)`);

      let song: SongCount | null = null;
      // A new height (full screen, a resized window) keeps the same page.
      const resized = vh && tall && vh !== tall ? Math.round(story.scrollTop / tall) : null;
      tall = vh;
      const current = resized ?? (vh ? Math.round(story.scrollTop / vh) : 0);
      for (const sec of story.querySelectorAll<HTMLElement>("section")) {
        const count = Number(sec.dataset.screens ?? 1);
        sec.style.height = `${count * vh}px`;
        for (const child of sec.children) (child as HTMLElement).style.height = `${vh}px`;
        const first = vh ? Math.round(sec.offsetTop / vh) : 0;
        // A page that has gone off screen plays again on the way back.
        if (story.scrollTop <= sec.offsetTop - vh || story.scrollTop >= sec.offsetTop + count * vh) reached.delete(sec);
        const active = current >= first && current < first + count;
        if (active && !reached.has(sec)) reached.set(sec, now);
        if (current < first - 1 || current > first + count) continue;
        const kind = sec.dataset.scene!;
        const since = reached.get(sec);
        const p = since == null ? 0 : quiet ? 1 : clamp((now - since) / lasts[kind]);
        if (kind === "intro") {
          all(sec, "drift").forEach((c, i) => styled(c, `translateY(${(i % 2 ? 1 : -1) * (quiet ? 0 : (now / 90) % 200) - 100}px)`));
          styled(all(sec, "title")[0], `translateY(${(1 - ease(p)) * 60}px)`, ease(p));
        } else if (kind === "numbers") {
          all(sec, "number").forEach((n, i) => {
            const t = ease((p - i * 0.07) / 0.4);
            // Counts up by itself as the page comes in.
            const b = n.firstElementChild as HTMLElement;
            b.textContent = Math.round(Number(b.dataset.value) * t).toLocaleString();
            styled(n, `translateY(${(1 - t) * 90}px)`, t);
          });
        } else if (kind === "top") {
          // Each notch brings the next cover in (or takes it back) by itself.
          const step = Math.round(clamp(current - first, 0, top.length - 1));
          if (since == null) shown = { from: -1, to: -1, at: -1, start: now };
          else if (step !== shown.to) shown = { from: shown.to < 0 ? step - 1 : shown.at, to: step, at: shown.at, start: now };
          if (since != null) shown.at = shown.from + (shown.to - shown.from) * (quiet ? 1 : ease((now - shown.start) / 700));
          const at = since == null ? -1 : shown.at;
          all(sec, "card").forEach((c, i) => {
            const t = clamp(at - i + 1);
            const under = clamp(at - i, 0, 4);
            const tilt = (i % 2 ? 1 : -1) * 3.5 * Math.min(1, under);
            const from = 1 - t;
            styled(c, `translate(${from * 30 - under * 8}px, ${from * 1.05 * vh - under * 3}px) rotate(${from * 14 + tilt}deg) scale(${1 - under * 0.05}) ${i === step && active ? float(5) : ""}`, t > 0.01 ? 1 : 0);
            c.style.filter = `brightness(${1 - under * 0.19})`;
          });
          all(sec, "info").forEach((n, i) => styled(n, `translateY(${(i - at) * 60}px)`, clamp(1 - Math.abs(i - at) * 1.6)));
          if (active) song = top[step] ?? null;
        } else if (kind === "artist") {
          const t = ease(p / 0.45);
          styled(all(sec, "name")[0], `translateX(${(1 - t) * -60}%)`, t);
          all(sec, "tile").forEach((n, i) => {
            const k = ease((p - i * 0.07) / 0.35);
            styled(n, `translateX(${(1 - k) * 300}%) ${float(7, i)} rotate(${(1 - k) * 20}deg)`, k);
          });
          const count = all(sec, "count")[0];
          if (count && star) count.textContent = `${counted(Math.round(star.plays * ease(p / 0.7)), "play")} across ${counted(star.songs, "song")}`;
          if (active) song = starSongs[0] ?? null;
        } else if (kind === "bands") {
          const fill = clamp((p - 0.04) / 0.82);
          const day = Math.round(fill * (river.days.length - 1));
          let lead = 0;
          river.plays.forEach((v, j) => v[day] > river.plays[lead][day] && (lead = j));
          const date = all(sec, "date")[0];
          if (date) date.textContent = shortDay(river.days[day]);
          all(sec, "legend").forEach((n, j) => styled(n, j === lead ? "scale(1.12)" : "", j === lead ? 1 : 0.45));
          paint(sec.querySelector("canvas"), fill, quiet ? null : now);
          if (active) song = leaderSongs[0]?.[0] ?? null;
        } else if (kind === "day") {
          styled(all(sec, "title")[0], `scale(${0.7 + 0.3 * ease(p / 0.3)})`);
          all(sec, "tile").forEach((n, i) => {
            const k = ease((p - i * 0.045) / 0.3);
            styled(n, `translateY(${(1 - k) * -0.6 * vh}px) rotate(${(1 - k) * (i % 2 ? 40 : -40)}deg) ${active ? float(5, i * 1.3) : ""}`, k);
          });
          all(sec, "bar").forEach((n, i) => styled(n, `scaleY(${ease((p - 0.2 - i * 0.012) / 0.25)})`));
          if (active) song = big?.songs[0] ?? null;
        } else if (kind === "end") {
          all(sec, "tile").forEach((n, i) => {
            const k = ease((p - (i % 6) * 0.03 - Math.floor(i / 6) * 0.1) / 0.45);
            const a = i * 2.4;
            styled(n, `translate(${Math.cos(a) * (1 - k) * 500}%, ${Math.sin(a) * (1 - k) * 500}%) rotate(${(1 - k) * 90}deg)`, k);
          });
        }
      }

      if (resized != null) story.scrollTop = resized * vh;

      // A song plays once its page has stayed put, not while scrolling past.
      if (song?.index !== candidate?.index) {
        candidate = song;
        held = now;
      }
      if (candidate?.index !== sounding?.index && now - held > 250) {
        sounding = candidate;
        if (candidate) untrack(() => play(candidate!));
      }
      frame = requestAnimationFrame(draw);
    }

    /** The bands, filled in as far as `fill` (0 to 1). */
    function paint(cv: HTMLCanvasElement | null, fill: number, now: number | null) {
      const g = cv?.getContext?.("2d");
      const n = river.days.length;
      if (!cv || !g || n < 2) return;
      const r = window.devicePixelRatio || 1;
      const W = cv.clientWidth * r;
      const H = cv.clientHeight * r;
      if (cv.width !== W || cv.height !== H) [cv.width, cv.height] = [W, H];
      g.clearRect(0, 0, W, H);
      g.save();
      g.beginPath();
      g.rect(0, 0, W * fill, H);
      g.clip();
      const smooth = river.plays.map((v) => v.map((x, i) => 0.25 * (v[i - 1] ?? x) + 0.5 * x + 0.25 * (v[i + 1] ?? x)));
      const total = river.days.map((_, i) => smooth.reduce((s, v) => s + v[i], 0));
      const scale = (H * 0.92) / Math.max(1, ...total);
      let base = total.map((t) => (H - t * scale) / 2);
      const x = (i: number) => (i * W) / (n - 1);
      const curve = (ys: number[], order: number[]) => {
        for (let k = 1; k < order.length; k++) {
          const a = order[k - 1];
          const b = order[k];
          const mid = (x(a) + x(b)) / 2;
          g.bezierCurveTo(mid, ys[a], mid, ys[b], x(b), ys[b]);
        }
      };
      const forward = river.days.map((_, i) => i);
      const back = [...forward].reverse();
      const ground = getComputedStyle(cv).getPropertyValue("--color-bg");
      smooth.forEach((v, j) => {
        const wave = (i: number) => (now == null ? 0 : Math.sin(now / 900 + (i / n) * 14 + j) * 2 * r);
        const upper = base.map((b, i) => b + wave(i));
        const lower = base.map((b, i) => b + v[i] * scale + wave(i));
        g.beginPath();
        g.moveTo(0, upper[0]);
        curve(upper, forward);
        g.lineTo(x(n - 1), lower[n - 1]);
        curve(lower, back);
        g.closePath();
        const color = colors[leaderSongs[j]?.[0]?.index];
        // Without a cover's colour, bands are told apart by shade.
        g.fillStyle = color ?? getComputedStyle(cv).color;
        g.globalAlpha = color ? 0.92 : 0.9 - j * 0.16;
        g.fill();
        g.globalAlpha = 1;
        g.strokeStyle = ground;
        g.lineWidth = r;
        g.stroke();
        base = base.map((b, i) => b + v[i] * scale);
      });
      g.restore();
    }

    // One turn of the wheel is one page: left to snapping alone, a single notch
    // can spring back to where it was.
    let turned = 0;
    let wheeled = 0;
    function wheel(e: WheelEvent) {
      const vh = story.clientHeight;
      if (e.ctrlKey || !e.deltaY || !vh) return;
      e.preventDefault();
      const now = performance.now();
      // A trackpad keeps sending after the fingers lift; only a new push, or a
      // long hard one, turns again.
      const again = now - wheeled > 150 || (now - turned > 700 && Math.abs(e.deltaY) >= 50);
      wheeled = now;
      if (!again) return;
      turned = now;
      story.scrollTo({ top: (Math.round(story.scrollTop / vh) + Math.sign(e.deltaY)) * vh, behavior: calm?.matches ? "auto" : "smooth" });
    }
    story.addEventListener("wheel", wheel, { passive: false });

    frame = requestAnimationFrame(draw);
    return () => {
      story.removeEventListener("wheel", wheel);
      cancelAnimationFrame(frame);
      // The song carries on; the queue follows it as usual again.
      if (played) void releaseSolo();
    };
  });

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();

  /** A right-click on a song's picture opens that song's menu. */
  function songMenu(e: MouseEvent) {
    const id = (e.target as Element).closest<HTMLElement>("[data-song]")?.dataset.song;
    if (!id) return;
    const t = library.get(Number(id));
    void menus?.song(e, { track_id: Number(id), title: t?.title, artist: t?.artist });
  }
</script>

<svelte:window onkeydowncapture={leaveFull} />

<div class="outer night" class:full style:--accent={sounding ? colors[sounding.index] : colors[sum.songs[0]?.index ?? -1]}>
  <div class="backdrop" aria-hidden="true">
    {#if under}
      <div class="glow one" style:background-image={`url("${under}")`}></div>
    {/if}
    {#key art}
      {#if art}
        <div class="glows">
          <div class="glow one" style:background-image={`url("${art}")`}></div>
          <div class="glow two" style:background-image={`url("${art}")`}></div>
        </div>
      {/if}
    {/key}
    <div class="shade"></div>
    <div class="beat"></div>
  </div>
  <div class="corner">
    <button class="enlarge" title={full ? "Exit full screen (Esc)" : "Full screen"} aria-label={full ? "Exit full screen" : "Full screen"} onclick={() => (full = !full)}>
      <Icon name={full ? "fullscreen-exit" : "fullscreen"} />
    </button>
  </div>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="story" oncontextmenu={songMenu} bind:this={story} tabindex="0" role="group" aria-label="Your stats, scroll through">
    <section data-scene="intro">
      <div class="pin">
        <div class="wall" aria-hidden="true">
          {#each [0, 1, 2, 3, 4, 5] as c (c)}
            <div data-part="drift">
              {#each wall.length ? [0, 1, 2, 3, 4, 5] : [] as i (i)}
                <Cover trackId={wall[(c * 5 + i) % wall.length].song.track_id} size="fill" />
              {/each}
            </div>
          {/each}
        </div>
        <div class="front" data-part="title">
          <p class="kicker">{title}</p>
          <h2 class="huge">Your stats</h2>
          <p class="hint">Scroll</p>
        </div>
      </div>
    </section>

    <section data-scene="numbers">
      <div class="pin">
        <dl class="numbers" style="--widest: {widest}">
          {#each numbers as [value, label] (label)}
            <div data-part="number">
              <dd class="tabular" data-value={value}>{value.toLocaleString()}</dd>
              <dt>{label}</dt>
            </div>
          {/each}
        </dl>
        {#if sum.heard > 0}
          <p class="kicker">{duration(sum.heard)} of listening{sum.unmeasured ? ", from the plays that were measured" : ""}</p>
        {/if}
      </div>
    </section>

    {#if top.length}
      <section data-scene="top" data-screens={top.length}>
        <div class="pin held">
          <p class="kicker">Your top songs</p>
          <div class="split">
            <div class="stack">
              {#each top as s (s.index)}
                <div class="card" data-part="card" data-song={s.song.track_id}><Cover trackId={s.song.track_id} size="fill" pulse roomy={full} /></div>
              {/each}
            </div>
            <div class="infos">
              {#each top as s, n (s.index)}
                <div class="info" data-part="info">
                  <p class="rank" style="color: {colorOf(s)}">#{top.length - n}</p>
                  <p class="name">{s.song.title}</p>
                  <p class="kicker">{[s.song.artist, counted(s.plays, "play")].filter(Boolean).join(" · ")}</p>
                </div>
              {/each}
            </div>
          </div>
        </div>
        <!-- Somewhere for each notch to come to rest while the page stays. -->
        {#each top.slice(1) as s (s.index)}
          <div class="stop" aria-hidden="true"></div>
        {/each}
      </section>
    {/if}

    {#if star}
      <section data-scene="artist">
        <div class="pin">
          <p class="kicker">Your top artist</p>
          <p class="huge artist" data-part="name">{star.name}</p>
          <div class="row">
            {#each starSongs.filter((s) => s.song.track_id != null).slice(0, 5) as s (s.index)}
              {@const playing = s.index === starSongs[0].index}
              <div data-part="tile" data-song={s.song.track_id}><Cover trackId={s.song.track_id} size="fill" pulse={playing} roomy={playing && full} /></div>
            {/each}
          </div>
          <p class="name" data-part="count">{counted(star.plays, "play")} across {counted(star.songs, "song")}</p>
        </div>
      </section>
    {/if}

    {#if river.days.length > 1 && leaders.length}
      <section data-scene="bands">
        <div class="pin">
          <p class="kicker">Who had your days</p>
          <p class="name" data-part="date">{shortDay(river.days[0])}</p>
          <canvas aria-label="Plays of your top artists, day by day"></canvas>
          <div class="legend">
            {#each leaders as a, j (a.key)}
              <span data-part="legend">
                <i style="border-color: {colorOf(leaderSongs[j][0])}"><Cover trackId={a.trackId} size="fill" pulse={j === 0} /></i>
                {a.name}
              </span>
            {/each}
          </div>
        </div>
      </section>
    {/if}

    {#if big}
      <section data-scene="day">
        <div class="pin">
          <p class="kicker">Your biggest day</p>
          <p class="huge" data-part="title">{longDay(big.day)}</p>
          <p class="kicker">{counted(big.plays, "play")}{big.songs[0] ? `. ${big.songs[0].song.title} the most.` : ""}</p>
          <div class="row">
            {#each big.songs.filter((s) => s.song.track_id != null).slice(0, 8) as s (s.index)}
              {@const playing = s.index === big.songs[0].index}
              <div data-part="tile" data-song={s.song.track_id}><Cover trackId={s.song.track_id} size="fill" pulse={playing} roomy={playing && full} /></div>
            {/each}
          </div>
          <div class="hours" style="color: {colorOf(big.songs[0])}">
            {#each big.hours as plays, h (h)}
              <div data-part="bar" title={`${h}:00, ${counted(plays, "play")}`} style="height: {(plays / big.most) * 100}%"></div>
            {/each}
          </div>
        </div>
      </section>
    {/if}

    <section data-scene="end">
      <div class="pin">
        <p class="kicker">That was</p>
        <p class="name">{title}</p>
        <div class="grid">
          {#each wall.slice(0, 12) as s (s.index)}
            <div data-part="tile" data-song={s.song.track_id}><Cover trackId={s.song.track_id} size="fill" /></div>
          {/each}
        </div>
        {#if onEnd}
          <button class="end" onclick={onEnd}>See it all on one page</button>
        {/if}
      </div>
    </section>
  </div>
</div>

<style>
  .outer {
    flex: 1;
    min-height: 0;
    position: relative;
    display: flex;
    flex-direction: column;
  }
  .outer.full {
    position: fixed;
    inset: 0;
    z-index: 100;
    background: var(--color-bg);
  }
  .backdrop {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
    container-type: size;
    background: radial-gradient(circle at 30% 40%, var(--accent, var(--color-surface-raised)), var(--color-bg) 75%);
  }
  .glows,
  .shade,
  .beat {
    position: absolute;
    inset: 0;
  }
  .glows {
    animation: arrive var(--duration-slow) ease;
  }
  .glow {
    position: absolute;
    width: 120cqmax;
    height: 120cqmax;
    background-size: cover;
    background-position: center;
    filter: blur(var(--full-blur)) saturate(1.6) brightness(0.6);
    border-radius: 50%;
  }
  .glow.one {
    left: -40cqmax;
    top: -50cqmax;
  }
  .glow.two {
    right: -45cqmax;
    bottom: -60cqmax;
    transform: rotate(180deg);
    opacity: 0.8;
  }
  .shade {
    background: var(--full-shade);
  }
  /* The React module's backdrop flash, as in full screen. */
  .beat {
    background: var(--accent, var(--color-text));
    mix-blend-mode: screen;
    opacity: min(0.7, calc(var(--react-back, 0) * 0.12));
  }
  @media (prefers-reduced-motion: no-preference) {
    .glow.one {
      animation: drift var(--duration-drift) ease-in-out infinite alternate;
    }
    .glow.two {
      animation: drift-back var(--duration-drift) ease-in-out infinite alternate;
    }
  }
  @keyframes arrive {
    from {
      opacity: 0;
    }
  }
  @keyframes drift {
    to {
      transform: translate(12cqmax, 8cqmax) rotate(40deg);
    }
  }
  @keyframes drift-back {
    from {
      transform: translate(0, 0) rotate(180deg);
    }
    to {
      transform: translate(-10cqmax, -6cqmax) rotate(140deg);
    }
  }
  .corner {
    position: absolute;
    top: var(--space-3);
    right: var(--space-6);
    z-index: 1;
  }
  .enlarge {
    display: flex;
    border: none;
    background: none;
    color: var(--color-text-secondary);
  }
  .story {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden auto;
    outline: none;
    scroll-snap-type: y mandatory;
  }
  section,
  .stop {
    scroll-snap-align: start;
    scroll-snap-stop: always;
  }
  .pin.held {
    position: sticky;
    top: 0;
  }
  .pin {
    position: relative;
    box-sizing: border-box;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: min(var(--space-5), 2cqh);
    /* Clear of the full screen button above. */
    padding: var(--pill-height) min(var(--space-6), 4cqw) var(--space-3);
    text-align: center;
    container-type: size;
  }
  p,
  h2,
  dl,
  dd {
    margin: 0;
  }
  .huge {
    font-size: var(--font-size-story);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .artist {
    width: 100%;
    overflow-wrap: anywhere;
    text-transform: uppercase;
  }
  .name {
    font-size: clamp(var(--font-size-lg), 11cqh, var(--font-size-xxl));
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    overflow-wrap: anywhere;
  }
  .kicker,
  .hint,
  dt {
    color: var(--color-text-secondary);
    font-size: var(--font-size-lg);
  }
  dt {
    font-weight: var(--font-weight-regular);
  }
  .wall {
    position: absolute;
    inset: -20% -4%;
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: var(--space-4);
    opacity: 0.34;
    transform: rotate(-7deg) scale(1.08);
  }
  .wall > div {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  .front {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    text-shadow: var(--shadow-story-text);
  }
  .numbers {
    display: grid;
    /* `ch` is one digit of the figures, so this is set at their size. */
    grid-template-columns: repeat(auto-fit, minmax(min(100%, max(var(--story-number), (var(--widest) - 0.5) * 1ch)), 1fr));
    font-size: var(--font-size-story);
    font-weight: var(--font-weight-heavy);
    gap: min(var(--space-7), 4cqh) var(--space-4);
    width: min(100%, var(--story-width));
  }
  .numbers dd {
    font-size: var(--font-size-story);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .split {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: var(--space-6);
    box-sizing: border-box;
    width: min(100%, var(--story-width));
    /* Room for the covers underneath, which fan out to the left. */
    padding: 0 var(--space-7);
  }
  .stack {
    position: relative;
    width: min(46cqw, 46cqh);
    aspect-ratio: 1;
  }
  .card {
    position: absolute;
    inset: 0;
    box-shadow: var(--shadow-art);
  }
  .infos {
    position: relative;
    flex: 0 1 var(--story-info-width);
    min-height: min(var(--story-info), 32cqh);
  }
  .info {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: min(var(--space-4), 1cqh);
  }
  .rank {
    font-size: var(--font-size-story);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .row {
    display: flex;
    justify-content: center;
    gap: var(--space-4);
    box-sizing: border-box;
    width: min(100%, var(--story-width));
    padding: 0 var(--space-6);
  }
  .row > div {
    flex: 0 1 30cqh;
    min-width: 0;
    aspect-ratio: 1;
  }
  canvas {
    width: min(100%, var(--story-width));
    height: 50cqh;
    color: var(--color-text);
  }
  .legend {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-4) var(--space-6);
  }
  .legend span {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .legend i {
    width: var(--pill-height);
    border-bottom: var(--space-2) solid;
  }
  .hours {
    display: grid;
    grid-template-columns: repeat(24, minmax(0, 1fr));
    align-items: end;
    gap: var(--space-2);
    width: min(100%, var(--story-width));
    height: 20cqh;
  }
  .hours div {
    background: currentColor;
    transform-origin: bottom;
    min-height: var(--space-2);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: var(--space-4);
    width: min(100%, var(--story-width), 110cqh);
  }
  .end {
    height: var(--pill-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font: inherit;
  }
</style>
