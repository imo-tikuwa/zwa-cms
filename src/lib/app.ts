import { invoke } from "@tauri-apps/api/core";

/** This PC's window behavior (stored in the app's local settings). */
export type WindowPrefs = {
  keep_in_tray: boolean;
  autostart: boolean;
  notify_off: boolean;
  sound_off: boolean;
  update_check_off: boolean;
};

export const windowPrefs = () => invoke<WindowPrefs>("window_prefs_get");
export const setWindowPrefs = (prefs: WindowPrefs) => invoke<void>("window_prefs_set", { prefs });
export const quitApp = () => invoke<void>("app_quit");
/** Opens the app's log folder in the file manager. */
export const openLogDir = () => invoke<void>("log_dir_open");

/** The system sound for a dialog (Windows only; off in the app settings). */
export const playSound = (kind: "warning" | "info") => void invoke<void>("play_sound", { kind }).catch(() => {});

/** A newer version on GitHub, if any (at most one request a day; off in the app settings). */
export type UpdateInfo = { version: string; url: string };
export const updateCheck = () => invoke<UpdateInfo | null>("update_check");
