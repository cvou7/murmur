<script lang="ts">
  // Asks before songs leave the library. "Remove" keeps their files. For songs
  // with a file there's a second button to delete the file too,
  // which asks once more. The file goes to the Recycle Bin, never deleted for
  // good, so it can be got back there or with Undo.
  import ConfirmDialog from "./ConfirmDialog.svelte";

  let {
    count,
    withFiles,
    onAnswer,
  }: {
    count: number;
    /** How many of the songs have a file on this computer. */
    withFiles: number;
    onAnswer: (yes: boolean, deleteFiles: boolean) => void;
  } = $props();

  let deleting = $state(false);

  const one = $derived(count === 1);
  const oneFile = $derived(withFiles === 1);
  const title = $derived(one ? "Remove this song from your library?" : `Remove ${count} songs from your library?`);
  const leaving =
    "They leave every playlist they're in, and their ratings and plays leave your stats and history. Murmur keeps all of that aside, and it comes back if you add them again.";
  const note = $derived(
    withFiles === 0
      ? `They're streaming-only, so no files are deleted. ${leaving}`
      : `${oneFile ? "The file stays where it is" : "Files stay where they are"}; nothing is deleted from your computer. ${leaving} Dropping a file on the app again adds it back.`,
  );
  const deleteTitle = $derived(!oneFile ? `Delete ${withFiles} files too?` : one ? "Delete the file too?" : "Delete 1 file too?");
  const deleteNote = $derived(
    `${oneFile ? "The file goes" : "The files go"} to the Recycle Bin, and ${one ? "the song leaves" : "the songs leave"} your library. You can get ${oneFile ? "it" : "them"} back with Undo (Ctrl+Z) or from the Recycle Bin.`,
  );
</script>

{#if !deleting}
  <ConfirmDialog
    {title}
    {note}
    confirm="Remove"
    other={withFiles > 0 ? { label: oneFile ? "Delete file too…" : "Delete files too…", run: () => (deleting = true) } : undefined}
    onAnswer={(yes) => onAnswer(yes, false)}
  />
{:else}
  <ConfirmDialog
    title={deleteTitle}
    note={deleteNote}
    confirm={oneFile ? "Delete file" : "Delete files"}
    onAnswer={(yes) => onAnswer(yes, yes)}
  />
{/if}
