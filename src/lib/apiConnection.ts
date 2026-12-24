import { invoke } from "@tauri-apps/api/core";

/** A connection for the API server on another machine (`zwa serve`). */
export type ApiConnection = {
  id: string;
  name: string;
  account_id: string;
  /** Site IDs. */
  sites: string[];
  cf_token_id: string;
  /** Unix time, seconds. */
  created_at: number;
  /** GitHub's expiry per site ID, as its header gives it. */
  github_expires: Record<string, string | null>;
};

export type ApiGitHubCheck = { repo: string; login: string; expires_at: string | null };

export type ApiConnectionInput = {
  /** Set to make an existing connection again. */
  id: string | null;
  name: string;
  sites: string[];
  /** GitHub token per site ID. */
  github: Record<string, string>;
  /** The receiving machine's public key. */
  recipient: string;
};

export const apiConnections = () => invoke<ApiConnection[]>("api_connection_list");
export const apiConnectionCode = (recipient: string) => invoke<string>("api_connection_code", { recipient });
export const apiCheckGitHub = (site: string, token: string) =>
  invoke<ApiGitHubCheck>("api_connection_check_github", { site, token });
export const createApiConnection = (input: ApiConnectionInput) =>
  invoke<{ connection: ApiConnection; sealed: string }>("api_connection_create", { input });
/** Resolves to a warning when the Cloudflare token could not be deleted. */
export const deleteApiConnection = (id: string) => invoke<string | null>("api_connection_delete", { id });

/** Days GitHub's token form is filled in with. */
export const GITHUB_DAYS = 365;
/** Warn this many days before a GitHub token expires. */
export const WARN_DAYS = 30;

const NEW_TOKEN = "https://github.com/settings/personal-access-tokens/new";

/**
 * GitHub token names must be unique, so the date is part of it. They are at
 * most 40 characters: a long connection name is cut, the date is kept.
 */
export const apiTokenName = (connection: string) => {
  const date = new Date().toISOString().slice(0, 10).replace(/-/g, "");
  const room = 40 - "ZWA CMS API ".length - ` ${date}`.length;
  return `ZWA CMS API ${[...connection].slice(0, room).join("").trim()} ${date}`;
};

/** Contents read and write only; the repository is picked on GitHub. */
export const apiTokenUrl = (name: string) =>
  `${NEW_TOKEN}?name=${encodeURIComponent(name)}&expires_in=${GITHUB_DAYS}&contents=write`;

/** GitHub's header looks like `2027-12-23 10:00:00 +0900` (or `UTC`). */
export const parseGitHubDate = (value: string | null): Date | null => {
  if (!value) return null;
  const iso = value
    .trim()
    .replace(" ", "T")
    .replace(/ UTC$/, "Z")
    .replace(/ ([+-]\d{2})(\d{2})$/, "$1:$2");
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? null : d;
};

export const formatDate = (d: Date) => `${d.getFullYear()}/${d.getMonth() + 1}/${d.getDate()}`;

/** The earliest GitHub expiry of a connection. */
export const firstExpiry = (c: ApiConnection): Date | null =>
  Object.values(c.github_expires)
    .map(parseGitHubDate)
    .filter((d): d is Date => d !== null)
    .sort((a, b) => a.getTime() - b.getTime())[0] ?? null;
