<script lang="ts">
  // The rules of an auto playlist, opened on its page and reading
  // as a sentence: "Songs that match all of these / where… / and…", with
  // groups that have their own all/any, a sort and an optional limit, and how
  // many songs match as you type. Every picker is Murmur's own menu.
  import Said from "./Said.svelte";
  import { onMount, untrack } from "svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useAutoPlaylists } from "../lib/autoplaylists.svelte";
  import {
    FIELD_LABEL,
    SORT_LABEL,
    SOURCES,
    STORED,
    allRules,
    blankGroup,
    blankRule,
    fieldsFor,
    isGroup,
    needsSecond,
    needsValue,
    opLabel,
    opsFor,
    ruleProblem,
    sortsFor,
    specProblem,
    toRequest,
    valueKind,
    withField,
    type AutoPlaylist,
    type Group,
    type Have,
    type Line,
    type Rule,
    type RuleField,
    type RuleOp,
    type Scope,
    type Spec,
  } from "../lib/autorules";
  import { formatTime } from "../lib/player.svelte";
  import type { Track } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Picker from "./Picker.svelte";

  let {
    existing,
    have,
    onSave,
    onClose,
  }: {
    /** The auto playlist whose rules these are. */
    existing: AutoPlaylist;
    have: Have;
    /** Saves them; false means they didn't save and the card stays open. */
    onSave: (spec: Spec) => Promise<boolean>;
    onClose: () => void;
  } = $props();

  const autos = useAutoPlaylists()!;
  // Null when the playlists module is off: no playlist rule then.
  const playlists = usePlaylists();

  const start = untrack(() => existing);
  const copy = (r: Rule): Rule => ({ ...r, scope: r.scope ? { ...r.scope } : undefined });
  /** No rules yet: the card opens with one ready to fill in. */
  const fresh = start.rules.length === 0 && start.limit == null;
  let spec = $state<Spec>({
    match_all: start.match_all,
    rules: fresh ? [blankRule("title")] : start.rules.map((l) => (isGroup(l) ? { match_all: l.match_all, rules: l.rules.map(copy) } : copy(l))),
    sort: start.sort,
    descending: start.descending,
    limit: start.limit,
  });
  let limitText = $state(start.limit != null ? String(start.limit) : "");
  let card: HTMLElement | undefined = $state();
  let saving = $state(false);

  // Ready to type: the first empty box, else the card itself (for Escape).
  onMount(() => {
    const boxes = [...(card?.querySelectorAll<HTMLInputElement>('input[aria-label="Value"]') ?? [])];
    (boxes.find((b) => !b.value) ?? card)?.focus();
    card?.scrollIntoView?.({ block: "nearest" });
  });

  const names = $derived({
    playlist: (id: number) => playlists?.list.find((p) => p.id === id)?.name ?? null,
    folder: (id: number) => playlists?.folders.find((f) => f.id === id)?.name ?? null,
  });

  // A limit is typed as text; empty means no limit.
  const limit = $derived(limitText.trim() === "" ? null : Number(limitText));
  const full = $derived<Spec>({ ...spec, limit: limit != null && Number.isFinite(limit) ? limit : limitText.trim() === "" ? null : NaN });
  const problem = $derived(specProblem(full));
  const unfinished = $derived(allRules(spec.rules).some((r) => ruleProblem(r)));
  const count = $derived(allRules(spec.rules).length);
  const valid = $derived(problem === null);

  // The live count (and a few titles), asked a moment after the last change.
  type Shown = { state: "idle" } | { state: "busy" } | { state: "ok"; count: number; duration: number; tracks: Track[] } | { state: "error"; message: string };
  let shown = $state<Shown>({ state: "idle" });
  let ask = 0;
  $effect(() => {
    const body = problem === null ? JSON.stringify(toRequest(full)) : null;
    if (body === null) {
      shown = { state: "idle" };
      return;
    }
    const mine = ++ask;
    shown = { state: "busy" };
    const timer = setTimeout(async () => {
      const r = await autos.preview(JSON.parse(body) as Spec);
      if (mine !== ask) return;
      shown = "error" in r ? { state: "error", message: r.error } : { state: "ok", count: r.count, duration: r.duration, tracks: r.tracks };
    }, 300);
    return () => clearTimeout(timer);
  });

  /** The rows a rule sits in: the outer set, or a group's own. */
  type Rows = Line[];

  function setField(rows: Rows, i: number, field: RuleField) {
    rows[i] = withField(rows[i] as Rule, field);
  }

  function setOp(rows: Rows, i: number, op: RuleOp) {
    rows[i] = { ...(rows[i] as Rule), op };
  }

  /** Takes a rule out of a group; a group left empty goes too. */
  function removeInGroup(g: number, i: number) {
    const group = spec.rules[g] as Group;
    group.rules.splice(i, 1);
    if (group.rules.length === 0) spec.rules.splice(g, 1);
  }

  const MATCH = [
    { value: "all", label: "all of these" },
    { value: "any", label: "any of these" },
  ];
  const joiner = (all: boolean) => (all ? "and" : "or");

  function scopeKey(s: Scope | undefined): string {
    return !s || s.kind === "any" ? "any" : `${s.kind}:${s.id}`;
  }

  function scopeLabel(s: Scope | undefined): string {
    if (!s || s.kind === "any") return "All playlists";
    return s.kind === "folder" ? `Folder ${names.folder(s.id) ?? "(deleted)"}` : (names.playlist(s.id) ?? "(deleted)");
  }

  function scopeMenu(rows: Rows, i: number) {
    const set = (scope: Scope) => () => {
      rows[i] = { ...(rows[i] as Rule), scope };
    };
    return [
      ...(playlists && playlists.folders.length
        ? [{ label: "A folder", icon: "folder" as const, items: playlists.folders.map((f) => ({ label: f.name, icon: "folder" as const, run: set({ kind: "folder", id: f.id }) })) }]
        : []),
      ...(playlists && playlists.list.length
        ? [{ label: "One playlist", icon: "playlist" as const, items: playlists.list.map((p) => ({ label: p.name, icon: "playlist" as const, run: set({ kind: "playlist", id: p.id }) })) }]
        : []),
    ];
  }

  async function save() {
    if (!valid || saving) return;
    saving = true;
    const ok = await onSave(toRequest(full));
    saving = false;
    if (ok) onClose();
  }

  const fieldChoices = $derived(fieldsFor({ ...have, playlists: have.playlists && playlists != null }).map((f) => ({ value: f, label: FIELD_LABEL[f] })));
  const sortChoices = $derived(sortsFor(have).map((s) => ({ value: s, label: SORT_LABEL[s] })));
</script>

{#snippet ruleRow(rows: Rows, i: number, rule: Rule, label: string, remove: () => void)}
  {@const kind = valueKind(rule)}
  {@const bad = ruleProblem(rule)}
  <div class="rule" role="group" aria-label={label}>
    <Picker label="Field" value={rule.field} choices={fieldChoices} onPick={(f) => setField(rows, i, f)} />
    <Picker
      label="Comparison"
      value={rule.op}
      choices={opsFor(rule.field).map((o) => ({ value: o, label: opLabel(rule.field, o) }))}
      onPick={(o) => setOp(rows, i, o)}
    />
    {#if needsValue(rule)}
      {#if kind === "text"}
        <input class="value" aria-label="Value" bind:value={rule.value} maxlength="200" />
      {:else if kind === "source"}
        <Picker label="Source" value={String(rule.value ?? "")} choices={SOURCES} onPick={(v) => (rule.value = v)} />
      {:else if kind === "stored"}
        <Picker label="Stored" value={String(rule.value ?? "")} choices={STORED} onPick={(v) => (rule.value = v)} />
      {:else if kind === "date"}
        <input class="value" type="date" aria-label="Date" bind:value={rule.value} />
      {:else}
        <input class="value num" type="number" inputmode="decimal" step={rule.field === "rating" || rule.field === "length" ? "0.1" : "1"} min="0" aria-label="Value" bind:value={rule.value} />
        {#if needsSecond(rule)}
          <span class="and">and</span>
          <input class="value num" type="number" inputmode="decimal" step={rule.field === "rating" || rule.field === "length" ? "0.1" : "1"} min="0" aria-label="Second value" bind:value={rule.value2} />
        {/if}
        {#if rule.field === "added"}<span class="and">days</span>{/if}
      {/if}
    {/if}
    {#if rule.field === "playlists"}
      <span class="and">in</span>
      <Picker
        label="Where"
        value={scopeKey(rule.scope)}
        choices={[{ value: "any", label: "All playlists" }]}
        shown={scopeLabel(rule.scope)}
        extra={scopeMenu(rows, i)}
        onPick={() => (rows[i] = { ...(rows[i] as Rule), scope: { kind: "any" } })}
      />
    {/if}
    <button class="remove" title="Remove this rule" aria-label={`Remove ${label.toLowerCase()}`} onclick={remove}>
      <Icon name="close" size="sm" />
    </button>
    {#if bad}<span class="bad" role="note">{bad}</span>{/if}
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_no_noninteractive_tabindex -->
<section
  class="card"
  aria-label={fresh ? "Add rules" : "Edit rules"}
  tabindex="-1"
  bind:this={card}
  onkeydown={(e) => {
    if (e.key === "Escape" && !(e.target as HTMLElement | null)?.closest?.("[role=menu]")) {
      e.stopPropagation();
      onClose();
    }
  }}
>
    <div class="match">
      <span>Songs that match</span>
      <Picker label="Match" value={spec.match_all ? "all" : "any"} choices={MATCH} onPick={(m) => (spec.match_all = m === "all")} />
    </div>

    <ul class="rules" aria-label="Rules">
      {#each spec.rules as line, i (i)}
        <li class="line">
          <span class="join">{i === 0 ? "where" : joiner(spec.match_all)}</span>
          {#if isGroup(line)}
            <div class="group" role="group" aria-label={`Group ${i + 1}`}>
              <div class="group-head">
                <span>Matching</span>
                <Picker label="Group match" value={line.match_all ? "all" : "any"} choices={MATCH} onPick={(m) => (line.match_all = m === "all")} />
                <button class="remove" title="Remove this group" aria-label={`Remove group ${i + 1}`} onclick={() => spec.rules.splice(i, 1)}>
                  <Icon name="close" size="sm" />
                </button>
              </div>
              <ul class="rules">
                {#each line.rules as rule, j (j)}
                  <li class="line">
                    <span class="join">{j === 0 ? "where" : joiner(line.match_all)}</span>
                    {@render ruleRow(line.rules, j, rule, `Rule ${i + 1}.${j + 1}`, () => removeInGroup(i, j))}
                  </li>
                {/each}
              </ul>
              <button class="add" aria-label={`Add a rule to group ${i + 1}`} onclick={() => line.rules.push(blankRule("title"))} disabled={count >= 20}>
                <Icon name="plus" size="sm" /> Add a rule
              </button>
            </div>
          {:else}
            {@render ruleRow(spec.rules, i, line, `Rule ${i + 1}`, () => spec.rules.splice(i, 1))}
          {/if}
        </li>
      {/each}
    </ul>
    <div class="adds">
      <button class="add" onclick={() => spec.rules.push(blankRule("title"))} disabled={count >= 20}>
        <Icon name="plus" size="sm" /> Add a rule
      </button>
      <button class="add" onclick={() => spec.rules.push(blankGroup(spec.match_all))} disabled={count >= 19}>
        <Icon name="plus" size="sm" /> Add a group
      </button>
    </div>

    <div class="order">
      <span class="label">Sorted by</span>
      <Picker label="Sort by" value={spec.sort} choices={sortChoices} onPick={(s) => (spec.sort = s)} />
      <Picker
        label="Direction"
        value={spec.descending ? "desc" : "asc"}
        choices={[
          { value: "asc", label: "Ascending" },
          { value: "desc", label: "Descending" },
        ]}
        onPick={(d) => (spec.descending = d === "desc")}
      />
      <label class="limit">
        <span class="label">keeping the first</span>
        <input class="value num" inputmode="numeric" aria-label="Limit" placeholder="all" bind:value={limitText} />
        <span class="label">songs</span>
      </label>
    </div>

    <div class="foot">
      <div class="result" aria-live="polite">
        {#if problem}
          <!-- A rule's own problem shows on its row. -->
          <span class={unfinished ? "hint" : "bad"}>{unfinished ? "Finish the rules above to count the songs." : problem}</span>
        {:else if spec.rules.length === 0 && limitText.trim() === ""}
          <span class="hint">Add a rule to choose the songs.</span>
        {:else if shown.state === "busy" || shown.state === "idle"}
          <span class="hint">Counting…</span>
        {:else if shown.state === "error"}
          <span class="bad"><Said text={shown.message} /></span>
        {:else}
          <strong class="tabular">{shown.count} {shown.count === 1 ? "song matches" : "songs match"}</strong>
          {#if shown.duration > 0}<span class="hint tabular">· {formatTime(shown.duration)}</span>{/if}
          {#if shown.tracks.length}
            <p class="sample" title={shown.tracks.slice(0, 5).map((t) => t.title).join(", ")}>
              {shown.tracks.slice(0, 3).map((t) => t.title).join(", ")}{shown.count > 3 ? ` and ${shown.count - 3} more` : ""}
            </p>
          {/if}
        {/if}
      </div>
      <div class="buttons">
        <button class="ghost" onclick={onClose}>Cancel</button>
        <button class="primary" disabled={!valid || saving} onclick={save}>Save</button>
      </div>
    </div>
</section>

<style>
  .card {
    padding: var(--space-5);
    background: var(--color-surface-raised);
    border-radius: var(--radius-lg);
  }
  .card:focus {
    outline: none;
  }
  .label,
  .hint {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  input {
    padding: var(--space-2) var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
  }
  .match {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
    font-weight: var(--font-weight-bold);
  }
  .rules {
    list-style: none;
    margin: 0 0 var(--space-3);
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  /* Each row starts with the word that joins it to the one above. */
  .line {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
  }
  .join {
    flex: none;
    width: var(--space-7);
    line-height: var(--button-height);
    text-align: right;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  /* The word before a group sits level with the group's own first row. */
  .line:has(> .group) > .join {
    padding-top: var(--space-3);
  }
  .line > .rule,
  .group {
    flex: 1;
    min-width: 0;
  }
  /* A group's rules sit in their own frame, with their own all/any. */
  .group {
    padding: var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
  }
  .group-head {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-bottom: var(--space-3);
    font-size: var(--font-size-sm);
  }
  .group-head .remove {
    margin-left: auto;
  }
  /* Lined up under the rules, past the joining words. */
  .adds {
    display: flex;
    gap: var(--space-4);
    padding-left: calc(var(--space-7) + var(--space-3));
  }
  .rule {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .value {
    flex: 0 1 calc(var(--space-8) * 5);
    min-width: calc(var(--space-8) * 2);
  }
  .value.num {
    flex: none;
    width: calc(var(--space-8) * 2);
  }
  .and {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .remove {
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
  }
  .remove:hover {
    color: var(--color-text);
    background: var(--color-surface-active);
  }
  .bad {
    flex-basis: 100%;
    font-size: var(--font-size-sm);
    color: var(--color-danger);
  }
  .add {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--control-size);
    padding: 0;
    border: none;
    background: transparent;
    color: var(--color-text-secondary);
  }
  .add:hover:not(:disabled) {
    color: var(--color-text);
  }
  .add:disabled {
    opacity: 0.5;
  }
  .order {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-4);
    padding-top: var(--space-4);
    border-top: var(--border-width) solid var(--color-border);
  }
  .limit {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-4);
    margin-top: var(--space-4);
    padding-top: var(--space-4);
    border-top: var(--border-width) solid var(--color-border);
  }
  .result {
    flex: 1;
    min-width: calc(var(--space-8) * 4);
  }
  .sample {
    margin: var(--space-1) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-left: auto;
  }
  .buttons button {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
  }
  .ghost {
    background: transparent;
    color: var(--color-text);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .primary:disabled {
    opacity: 0.5;
  }
</style>
