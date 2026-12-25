// Notifications of contact form submissions (Discord, Slack, any webhook).
// Used by the site's Worker after saving a submission, and by the app to
// send a test with the same request.

/** Placeholders for a webhook's body. */
export const PLACEHOLDERS = ["form", "form_id", "page", "received_at", "text", "fields"];

export const DEFAULT_BODY = `{
  "form": "{{form}}",
  "page": "{{page}}",
  "received_at": "{{received_at}}",
  "fields": {{fields}}
}`;

const DISCORD_LIMIT = 2000;
const TIMEOUT_MS = 10_000;

const shown = (v) => (v.value === "on" && !v.values ? "チェックあり" : v.value);

/** The submitted values the target includes, without empty ones. */
const included = (target, ctx) =>
  ctx.values.filter((v) => !(target.exclude ?? []).includes(v.id) && v.value !== "");

/** "label: value" lines; a value with line breaks starts on its own line. */
function text(target, ctx, bold = (s) => s) {
  const lines = [`${bold(ctx.form)} に問い合わせがありました`];
  if (ctx.page) lines.push(ctx.page);
  for (const v of included(target, ctx)) {
    const value = shown(v);
    lines.push("", value.includes("\n") ? `${bold(v.label)}\n${value}` : `${bold(v.label)}: ${value}`);
  }
  return lines.join("\n");
}

/** Inside a JSON string, without the quotes. */
const jsonText = (s) => JSON.stringify(String(s)).slice(1, -1);

/** Fills `{{name}}` and `{{field:label}}`; unknown placeholders stay as they are. */
export function render(template, target, ctx) {
  return template.replace(/\{\{\s*(field:([^}]*?)|[a-z_]+)\s*\}\}/g, (all, name, label) => {
    if (label !== undefined) {
      const v = ctx.values.find((v) => v.label === label.trim());
      return jsonText(v ? shown(v) : "");
    }
    switch (name) {
      case "form":
        return jsonText(ctx.form);
      case "form_id":
        return String(ctx.formId);
      case "page":
        return jsonText(ctx.page ?? "");
      case "received_at":
        return jsonText(ctx.receivedAt);
      case "text":
        return jsonText(text(target, ctx));
      case "fields":
        // `values` (the picked choices) only where several can be picked.
        // Every field, empty ones too, so a program always gets the same keys.
        return JSON.stringify(
          ctx.values.filter((v) => !(target.exclude ?? []).includes(v.id)).map((v) => ({ label: v.label, value: shown(v), ...(v.type === "checkboxes" ? { values: v.values ?? [] } : {}) })),
        );
      default:
        return all;
    }
  });
}

/** The request for one target: {url, headers, body}. */
export function request(target, ctx) {
  if (target.kind === "discord") {
    // What visitors typed is shown as typed: no links under other words, no
    // bold that passes for a field name.
    const esc = (s) => s.replace(/[\\`*~|[\]<]/g, "\\$&").replace(/^(\s*)([#>-])/gm, "$1\\$2");
    const escaped = { ...ctx, values: ctx.values.map((v) => ({ ...v, value: esc(v.value) })) };
    let content = text(target, escaped, (s) => `**${s}**`);
    if (content.length > DISCORD_LIMIT) content = content.slice(0, DISCORD_LIMIT - 1) + "…";
    return {
      url: target.url,
      headers: { "content-type": "application/json" },
      // No pings from what visitors typed; no link previews.
      body: JSON.stringify({ content, allowed_mentions: { parse: [] }, flags: 4 }),
    };
  }
  if (target.kind === "slack") {
    // Slack treats <...> as links and mentions (e.g. <!channel>).
    const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
    const escaped = { ...ctx, form: esc(ctx.form), values: ctx.values.map((v) => ({ ...v, label: esc(v.label), value: esc(v.value) })) };
    return {
      url: target.url,
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ text: text(target, escaped, (s) => `*${s}*`) }),
    };
  }
  const headers = { "content-type": "application/json" };
  for (const h of target.headers ?? []) {
    if (h.name.trim()) headers[h.name.trim().toLowerCase()] = h.value;
  }
  return { url: target.url, headers, body: render(target.body?.trim() ? target.body : DEFAULT_BODY, target, ctx) };
}

/** Sends to each enabled target; resolves to the errors, one line each. */
export async function notifyAll(targets, ctx) {
  const errors = await Promise.all(
    targets
      .filter((t) => t.enabled)
      .map(async (t) => {
        const req = request(t, ctx);
        try {
          const res = await fetch(req.url, {
            method: "POST",
            headers: req.headers,
            body: req.body,
            signal: AbortSignal.timeout(TIMEOUT_MS),
          });
          if (res.ok) return null;
          return `${label(t)}: HTTP ${res.status} ${(await res.text()).slice(0, 200)}`;
        } catch (e) {
          return `${label(t)}: ${e}`;
        }
      }),
  );
  return errors.filter(Boolean);
}

function label(t) {
  let host = t.url;
  try {
    host = new URL(t.url).host;
  } catch {
    // Shown as typed.
  }
  return `${t.kind === "discord" ? "Discord" : t.kind === "slack" ? "Slack" : "Webhook"} (${host})`;
}
