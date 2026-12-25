import { invoke } from "@tauri-apps/api/core";

export type GitHubStatus = {
  /** `owner/name` when linked. */
  repo: string | null;
  /** The scheduler Worker's name when scheduled posts are on. */
  schedule: string | null;
  /** This PC has a token for the repository. */
  has_token: boolean;
  /** The site has been published (the scheduler needs that first). */
  published: boolean;
  /** Forms are on (the Actions token gets Turnstile too). */
  forms: boolean;
  dispatched_at: string | null;
  dispatch_error: string | null;
  /** Before linking: the Cloudflare token has the Account API Tokens permission. */
  can_make_tokens: boolean | null;
};

export const githubStatus = () => invoke<GitHubStatus>("github_status");

/** Which zwa release the repository's workflow uses (zwa-version). */
export type ZwaVersion = {
  /** The workflow reads zwa-version; older repositories build zwa from main instead. */
  pinned: boolean;
  version: string | null;
  latest: string | null;
};
export const githubZwaVersion = () => invoke<ZwaVersion>("github_zwa_version");
export const githubSetZwaVersion = (version: string) => invoke<void>("github_set_zwa_version", { version });
/** The template's workflow, for repositories made before it read zwa-version. */
export const templateWorkflowUrl = () => `https://github.com/${TEMPLATE_REPO}/blob/main/.github/workflows/zwa-publish.yml`;
/** v1.2.3 is newer than v1.2.2. Anything else compares as not newer. */
export const isNewerVersion = (a: string, b: string) => {
  const parse = (v: string) => /^v?(\d+)\.(\d+)\.(\d+)$/.exec(v.trim())?.slice(1).map(Number);
  const x = parse(a);
  const y = parse(b);
  if (!x || !y) return false;
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
};
/** `repo` is `owner/name`, or just the name for the token's own account. */
export const githubLink = (token: string, repo: string) => invoke<GitHubStatus>("github_link", { token, repo });
/** Registers this PC's token for the linked repository. */
export const githubSetToken = (token: string) => invoke<GitHubStatus>("github_set_token", { token });

/** Shown when the user's Cloudflare token cannot make the Actions token. */
export const TOKENS_PERMISSION = "Account · Account API Tokens · Edit";

/** The template repository the site's repository is made from (a separate repository). */
export const TEMPLATE_REPO = "imo-tikuwa/zwa-cms-site-template";
const [templateOwner, templateName] = TEMPLATE_REPO.split("/");

/** GitHub's new-repository form, filled in with the template, the name and private. */
export const newRepoUrl = (name: string) =>
  `https://github.com/new?template_owner=${templateOwner}&template_name=${templateName}&name=${encodeURIComponent(name)}&visibility=private`;

// GitHub fills in the new-token form from these (the repositories have to be picked there).
const NEW_TOKEN = "https://github.com/settings/personal-access-tokens/new";
export const TOKENS_PAGE = "https://github.com/settings/personal-access-tokens";
/**
 * One per site (and per PC): GitHub shows a token only once, and token names
 * must be unique, so later ones get the date.
 */
export const tokenName = (repo: string, dated = false) => {
  const date = new Date().toISOString().slice(0, 10).replace(/-/g, "");
  return `ZWA CMS ${repo.split("/").pop()}${dated ? ` ${date}` : ""}`.slice(0, 40);
};
export const tokenUrl = (name: string) =>
  `${NEW_TOKEN}?name=${encodeURIComponent(name)}&expires_in=none&contents=write&actions=write&secrets=write`;

export type TokenCheck = {
  login: string;
  fine_grained: boolean;
  expires_at: string | null;
};

export const githubCheckToken = (token: string) => invoke<TokenCheck>("github_check_token", { token });
