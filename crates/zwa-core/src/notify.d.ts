// Types for notify.js, which the app imports to send tests.

export type NotifyTarget = {
  id: string;
  kind: "discord" | "slack" | "webhook";
  url: string;
  enabled: boolean;
  /** Field IDs left out of the message. */
  exclude: string[];
  headers?: { name: string; value: string }[];
  /** Webhook only; empty means DEFAULT_BODY. */
  body?: string;
};

export type NotifyContext = {
  form: string;
  formId: number;
  page: string | null;
  receivedAt: string;
  values: { id?: string; label: string; value: string; values?: string[]; type?: string }[];
};

export const PLACEHOLDERS: string[];
export const DEFAULT_BODY: string;
export function render(template: string, target: NotifyTarget, ctx: NotifyContext): string;
export function request(target: NotifyTarget, ctx: NotifyContext): { url: string; headers: Record<string, string>; body: string };
