import { invoke } from "@tauri-apps/api/core";
import type { NotifyTarget } from "../../crates/zwa-core/src/notify.js";

export type { NotifyTarget };

export type FieldType = "text" | "email" | "tel" | "textarea" | "select" | "radio" | "checkboxes" | "checkbox";

/** Field types by group, in the order the type menu shows them. */
export const FIELD_TYPE_GROUPS: { label: string; types: { type: FieldType; label: string }[] }[] = [
  {
    label: "入力欄",
    types: [
      { type: "text", label: "1 行のテキスト" },
      { type: "email", label: "メールアドレス" },
      { type: "tel", label: "電話番号" },
      { type: "textarea", label: "複数行のテキスト" },
    ],
  },
  {
    label: "選択肢から選ぶ",
    types: [
      { type: "select", label: "プルダウン（1 つ選ぶ）" },
      { type: "radio", label: "ラジオボタン（1 つ選ぶ）" },
      { type: "checkboxes", label: "チェックボックス（いくつでも選ぶ）" },
    ],
  },
  {
    label: "同意",
    types: [{ type: "checkbox", label: "同意のチェック（1 つ）" }],
  },
];

export const FIELD_TYPES = FIELD_TYPE_GROUPS.flatMap((g) => g.types);

/** Types that pick from `options`. */
export const hasOptions = (type: FieldType) => type === "select" || type === "radio" || type === "checkboxes";

export type FormField = {
  id: string;
  label: string;
  type: FieldType;
  required: boolean;
  options?: string[];
  /** Shown as a column in the inbox. */
  list?: boolean;
};

export type Form = {
  id: number;
  name: string;
  fields: FormField[];
  submit_label: string | null;
  success_message: string | null;
  pages: { id: number; title: string }[];
  submissions: number;
  unread: number;
  notify: NotifyTarget[];
};

export type FormInput = Pick<Form, "name" | "fields" | "submit_label" | "success_message"> & { id: number | null };

export type Submission = {
  id: number;
  form_id: number;
  /** `id` and `values` (the picked choices) only on submissions since 2026-11. */
  data: SubmittedValue[] | null;
  page_path: string | null;
  created_at: string;
  read_at: string | null;
  /** Why a notification could not be sent. */
  notify_error: string | null;
};

export type SubmittedValue = { id?: string; label: string; value: string; values?: string[] };

export type SubmissionFilter = {
  unread: boolean;
  /** UTC ISO 8601; `from` inclusive, `to` exclusive. */
  from: string | null;
  to: string | null;
  keyword: string;
  choices: { field_id: string; label: string; value: string }[];
};

export type SubmissionPage = { items: Submission[]; total: number };

export type Inbox = { unread: number; latest_id: number | null };

/** Permission the token needs for forms, as shown on the token page. */
export const FORMS_PERMISSION = "Account · Turnstile · Edit";

export const formsStatus = () => invoke<{ enabled: boolean }>("forms_status");
export const enableForms = () => invoke<"enabled" | "permission">("forms_enable");
/** Resolves to a warning when the Turnstile widget couldn't be deleted. */
export const disableForms = () => invoke<string | null>("forms_disable");
export const listForms = () => invoke<Form[]>("forms_list");
export const saveForm = (input: FormInput) => invoke<number>("form_save", { input });
export const setFormNotify = (id: number, targets: NotifyTarget[]) => invoke<void>("form_set_notify", { id, targets });
export const sendNotifyTest = (kind: string, url: string, headers: { name: string; value: string }[], body: string) =>
  invoke<void>("form_notify_test", { kind, url, headers, body });
export const deleteForm = (id: number) => invoke<void>("form_delete", { id });
export const listSubmissions = (formId: number, filter: SubmissionFilter, limit = 200) =>
  invoke<SubmissionPage>("submissions_list", { formId, filter, limit });
export const setSubmissionRead = (id: number, read: boolean) => invoke<void>("submission_set_read", { id, read });
export const deleteSubmission = (id: number) => invoke<void>("submission_delete", { id });
export const pollSubmissions = (seenId: number | null) => invoke<Inbox>("submissions_poll", { seenId });

/** The fields shown as inbox columns: those chosen, or else the first text and email fields. */
export const listFields = (form: Pick<Form, "fields">): FormField[] => {
  const chosen = form.fields.filter((f) => f.list);
  if (chosen.length) return chosen;
  return [form.fields.find((f) => f.type === "text"), form.fields.find((f) => f.type === "email")].filter(
    (f): f is FormField => !!f,
  );
};

/** A field's value in a submission: by ID, or by label for older submissions. */
export const submittedValue = (s: Submission, f: FormField): SubmittedValue | undefined =>
  s.data?.find((d) => d.id === f.id) ?? s.data?.find((d) => d.id === undefined && d.label === f.label);

/** A short random ID for a new field (the input name is `f_<id>`). */
export const newFieldId = () => crypto.randomUUID().replace(/-/g, "").slice(0, 8);

export const defaultFields = (): FormField[] => [
  { id: newFieldId(), label: "お名前", type: "text", required: true },
  { id: newFieldId(), label: "メールアドレス", type: "email", required: true },
  {
    id: newFieldId(),
    label: "お問い合わせの種類",
    type: "radio",
    required: true,
    options: ["サービスについて", "お見積もりのご依頼", "その他"],
  },
  { id: newFieldId(), label: "お問い合わせ内容", type: "textarea", required: true },
];
