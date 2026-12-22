// A webhook's payload template: JSON with {{placeholders}} (see
// crates/zwa-core/src/notify.js). Placeholders inside strings fill in text;
// {{fields}} and {{form_id}} stand for a whole value.

import { PLACEHOLDERS } from "../../crates/zwa-core/src/notify.js";
import { FormField } from "./forms";

/** Placeholders that are a JSON value of their own, not text inside a string. */
export const RAW_PLACEHOLDERS = ["fields", "form_id"];

type Scan = { json: string; parts: string[]; inString: boolean };

/** The template with each placeholder swapped for a marker string, so JSON.parse can read it. */
function scan(template: string): Scan {
  const parts: string[] = [];
  let json = "";
  let inString = false;
  let escaped = false;
  for (let i = 0; i < template.length; ) {
    if (template.startsWith("{{", i)) {
      const end = template.indexOf("}}", i + 2);
      if (end >= 0) {
        const n = parts.push(template.slice(i, end + 2)) - 1;
        json += inString ? `__zwa_${n}__` : `"__zwa_raw_${n}__"`;
        i = end + 2;
        continue;
      }
    }
    const c = template[i];
    json += c;
    if (inString) {
      if (escaped) escaped = false;
      else if (c === "\\") escaped = true;
      else if (c === '"') inString = false;
    } else if (c === '"') {
      inString = true;
    }
    i++;
  }
  return { json, parts, inString };
}

/** Whether the cursor at `pos` is inside a JSON string. */
export const inString = (template: string, pos: number) => scan(template.slice(0, pos)).inString;

/** Problems with the template, as messages; none means it can be saved. */
export function check(template: string, fields: FormField[]): string[] {
  if (!template.trim()) return ["ペイロードを入力してください。項目を送らない場合は {} にします"];
  const { json, parts } = scan(template);
  const errors: string[] = [];
  try {
    JSON.parse(json);
  } catch (err) {
    errors.push(`JSON の形式が正しくありません: ${err instanceof Error ? err.message : String(err)}`);
  }
  const labels = new Set(fields.map((f) => f.label.trim()));
  for (const p of new Set(parts)) {
    const m = p.match(/^\{\{\s*(field:([^}]*?)|[a-z_]+)\s*\}\}$/);
    if (!m || (m[2] === undefined && !PLACEHOLDERS.includes(m[1]))) {
      errors.push(`${p} は差し込めない値です`);
    } else if (m[2] !== undefined && !labels.has(m[2].trim())) {
      errors.push(`${p}: 「${m[2].trim()}」という項目はありません`);
    }
  }
  return errors;
}

/** Indented with 2 spaces, placeholders kept; null when it is not valid JSON. */
export function format(template: string): string | null {
  const { json, parts } = scan(template);
  let parsed: unknown;
  try {
    parsed = JSON.parse(json);
  } catch {
    return null;
  }
  return JSON.stringify(parsed, null, 2)
    .replace(/"__zwa_raw_(\d+)__"/g, (_, n) => parts[Number(n)])
    .replace(/__zwa_(\d+)__/g, (_, n) => parts[Number(n)]);
}
