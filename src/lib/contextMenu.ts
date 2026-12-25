/**
 * The WebView's own right-click menu offers "Refresh", which reloads the app
 * and loses unsaved edits, and other browser items that make no sense here.
 * Keep it only where it helps: in text fields and editors (cut, copy, paste)
 * and over selected text (copy). Development builds keep it for "Inspect".
 */
export function limitContextMenu() {
  if (import.meta.env.DEV) return;
  document.addEventListener("contextmenu", (e) => {
    const target = e.target as HTMLElement | null;
    const editable = target?.closest("input, textarea, [contenteditable='true'], [contenteditable='']");
    const selected = (window.getSelection()?.toString() ?? "") !== "";
    if (!editable && !selected) e.preventDefault();
  });
}
