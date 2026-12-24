import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

/** The last change made through `zwa serve` (zwa_app::external_change). */
export type ExternalChange = { connection: string; action: string; id: string; at: string };
type ExternalState = { change: ExternalChange | null; publishing: boolean };

const POLL_MS = 30_000;

/**
 * Watches the open site for changes made through `zwa serve`. `change` is
 * set once one arrives after the site was opened (until `reset`);
 * `publishing` while the API server publishes.
 */
export function useExternalChange(siteId: string | null) {
  const [change, setChange] = useState<ExternalChange | null>(null);
  const [publishing, setPublishing] = useState(false);
  // The change already there when the site was opened (or last reloaded).
  const seen = useRef<string | null | undefined>(undefined);

  useEffect(() => {
    setChange(null);
    setPublishing(false);
    seen.current = undefined;
    if (!siteId) return;
    let stopped = false;
    const check = async () => {
      try {
        const s = await invoke<ExternalState>("external_change_state");
        if (stopped) return;
        const id = s.change?.id ?? null;
        if (seen.current === undefined) seen.current = id;
        else if (id !== seen.current) setChange(s.change);
        setPublishing(s.publishing);
      } catch {
        // Offline or locked: try again next time.
      }
    };
    void check();
    const timer = window.setInterval(check, POLL_MS);
    const onFocus = () => void check();
    window.addEventListener("focus", onFocus);
    return () => {
      stopped = true;
      window.clearInterval(timer);
      window.removeEventListener("focus", onFocus);
    };
  }, [siteId]);

  const reset = () => {
    seen.current = change?.id ?? seen.current;
    setChange(null);
  };
  return { change, publishing, reset };
}
