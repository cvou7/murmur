<script lang="ts">
  // The saved mark on a search card: this artist, album or
  // playlist is already in the library, as a small check (the user didn't like
  // the computer-screen mark here). It sits in the line under the name,
  // never on the picture.
  import Icon from "./Icon.svelte";
</script>

<span class="saved" role="img" aria-label="In your library" title="In your library"><Icon name="check" size="sm" /></span>

<style>
  .saved {
    display: inline-flex;
    vertical-align: middle;
    margin-right: var(--space-1);
    color: var(--color-text);
  }
</style>
