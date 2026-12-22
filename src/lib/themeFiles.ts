import { invoke } from "@tauri-apps/api/core";

/** A file below `theme/` in the site's repository; `content` is Base64. */
export type ThemeFileData = { path: string; content: string };
/** The theme as read from GitHub, with the commit it was read from. */
export type ThemeData = { head: string; files: ThemeFileData[] };
/** New contents (Base64), or null to delete the file. */
export type ThemeChange = { path: string; content: string | null };

export const loadTheme = () => invoke<ThemeData>("theme_load");
/** Commits the changes on top of `base` and returns the new commit. */
export const saveTheme = (base: string, changes: ThemeChange[], message: string) =>
  invoke<string>("theme_save", { base, changes, message });

/** The built-in theme's files. */
export const themeDefaults = () => invoke<ThemeFileData[]>("theme_defaults");

export type PreviewResult = { url: string; files: number; warnings: string[] };
/** Reads the site data again for the theme editor's preview. */
export const reloadThemePreview = () => invoke<void>("theme_preview_reload");
/** Rebuilds the preview with these theme files and design settings (the editor's draft). */
export const renderThemePreview = (files: ThemeFileData[], settings: Record<string, string>) =>
  invoke<PreviewResult>("theme_preview_render", { files, settings });

/** Base64 of UTF-8 text, and back. */
export function encodeText(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let bin = "";
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}
export function decodeText(base64: string): string {
  return new TextDecoder().decode(Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)));
}

/** Files the editor shows as text (the rest, e.g. images, can only be deleted). */
export const isTextFile = (path: string) => /\.(html|css|js|json|txt|svg|xml|md)$/i.test(path);
