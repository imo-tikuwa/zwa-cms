import { useEffect, useRef } from "react";
import { EditorView, basicSetup } from "codemirror";
import { EditorState, Prec } from "@codemirror/state";
import { keymap } from "@codemirror/view";
import { indentWithTab } from "@codemirror/commands";
import { html } from "@codemirror/lang-html";
import { css } from "@codemirror/lang-css";
import { json } from "@codemirror/lang-json";

/** Colors from the app's tokens, so it follows light/dark. */
const look = EditorView.theme({
  "&": { height: "100%", fontSize: "13px", backgroundColor: "var(--surface)", color: "var(--text)" },
  ".cm-scroller": { fontFamily: "ui-monospace, SFMono-Regular, Consolas, monospace", lineHeight: "1.55" },
  ".cm-gutters": { backgroundColor: "var(--surface-2)", color: "var(--muted)", borderRight: "1px solid var(--border)" },
  // See-through, so a selection on the cursor's line still shows.
  ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--text) 4%, transparent)" },
  ".cm-activeLineGutter": { backgroundColor: "var(--surface-2)" },
  "&.cm-focused": { outline: "none" },
  ".cm-cursor": { borderLeftColor: "var(--text)" },
});

const language = (path: string) =>
  path.endsWith(".css") ? [css()] : path.endsWith(".html") ? [html()] : path.endsWith(".json") ? [json()] : [];

/**
 * A code editor for one file. Recreated when `path` changes; `value`
 * changes from outside (e.g. reverting the file) replace the text.
 */
export function CodeEditor({
  path,
  value,
  onChange,
  onBlur,
  viewRef,
  className = "code-editor",
  autoClose = true,
}: {
  path: string;
  value: string;
  onChange: (value: string) => void;
  onBlur?: () => void;
  /** The editor, for inserting at the cursor. */
  viewRef?: React.MutableRefObject<EditorView | null>;
  className?: string;
  /** Typing an opening bracket or quote adds the closing one. */
  autoClose?: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const change = useRef(onChange);
  change.current = onChange;
  const blur = useRef(onBlur);
  blur.current = onBlur;

  useEffect(() => {
    const v = new EditorView({
      parent: host.current!,
      state: EditorState.create({
        doc: value,
        extensions: [
          basicSetup,
          keymap.of([indentWithTab]),
          EditorView.lineWrapping,
          look,
          ...language(path),
          ...(autoClose ? [] : [Prec.highest(EditorState.languageData.of(() => [{ closeBrackets: { brackets: [] } }]))]),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) change.current(u.state.doc.toString());
            if (u.focusChanged && !u.view.hasFocus) blur.current?.();
          }),
        ],
      }),
    });
    view.current = v;
    if (viewRef) viewRef.current = v;
    return () => {
      v.destroy();
      if (viewRef) viewRef.current = null;
    };
  }, [path]);

  useEffect(() => {
    const v = view.current;
    if (v && v.state.doc.toString() !== value) {
      v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: value } });
    }
  }, [value]);

  return <div ref={host} className={className} />;
}
