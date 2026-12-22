import { useEffect, useRef, useState } from "react";
import { ActionIcon, Badge, Button, Code, Group, Paper, Stack, Switch, Tabs, Text, TextInput, Tooltip } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import type { EditorView } from "@codemirror/view";
import { ChevronDown, ChevronUp, Plus, Send, SlidersHorizontal, Trash2 } from "lucide-react";
import { DEFAULT_BODY, PLACEHOLDERS, render, request } from "../crates/zwa-core/src/notify.js";
import type { NotifyContext } from "../crates/zwa-core/src/notify.js";
import { Form, NotifyTarget, newFieldId, sendNotifyTest, setFormNotify } from "./lib/forms";
import { RAW_PLACEHOLDERS, check, format, inString } from "./lib/notifyTemplate";
import { CodeEditor } from "./ui/CodeEditor";
import { Alert } from "./ui/Alert";
import { Card } from "./ui/Card";
import { MessageText } from "./ui/CopyButton";
import { Menu } from "./ui/Menu";
import { toast } from "./ui/Toast";

const KINDS: Record<NotifyTarget["kind"], { label: string; placeholder: string; help: string }> = {
  discord: {
    label: "Discord",
    placeholder: "https://discord.com/api/webhooks/…",
    help: "送りたいチャンネルの「チャンネルの編集」→「連携サービス」→「ウェブフック」で作り、「ウェブフック URL をコピー」した URL です。",
  },
  slack: {
    label: "Slack",
    placeholder: "https://hooks.slack.com/services/…",
    help: "Slack アプリ（api.slack.com/apps で作成）の「Incoming Webhooks」をオンにし、「Add New Webhook」で送りたいチャンネルを選ぶと出る URL です。",
  },
  webhook: {
    label: "その他（Webhook）",
    placeholder: "https://…",
    help: "この URL に JSON を POST します。",
  },
};

const SAMPLES: Partial<Record<string, string>> = {
  email: "test@example.com",
  tel: "000-0000-0000",
  textarea: "テスト送信です。\n2 行目",
  checkbox: "on",
  text: "テスト送信",
};

/** What a test sends: the form's own fields with sample values. */
const sampleContext = (form: Form): NotifyContext => ({
  form: form.name,
  formId: form.id,
  page: form.pages[0] ? "https://example.com/contact/" : null,
  receivedAt: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
  values: form.fields.map((f) => ({
    id: f.id,
    label: f.label,
    value: SAMPLES[f.type] ?? (f.options?.length ? f.options[0] : "テスト送信"),
    type: f.type,
    ...(f.options?.length ? { values: [f.options[0]] } : {}),
  })),
});

/** Problems that keep a target from being sent or saved (only webhooks have any). */
const targetErrors = (t: NotifyTarget, form: Form) => (t.kind === "webhook" ? check(t.body ?? "", form.fields) : []);

/** Webhooks always carry their payload; older ones saved without one get the default. */
const withBody = (targets: NotifyTarget[]) =>
  targets.map((t) => (t.kind === "webhook" && !t.body?.trim() ? { ...t, body: DEFAULT_BODY } : t));

type Props = {
  form: Form;
  onSaved: () => void;
  onDirtyChange: (dirty: boolean) => void;
};

/** Where a form's submissions are announced. Takes effect without publishing. */
export function FormNotify({ form, onSaved, onDirtyChange }: Props) {
  const [targets, setTargets] = useState<NotifyTarget[]>(() => withBody(form.notify));
  const [baseline, setBaseline] = useState(() => JSON.stringify(withBody(form.notify)));
  useEffect(() => onDirtyChange(JSON.stringify(targets) !== baseline), [targets, baseline]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  /** As saved: the "customized" badge describes these, not unsaved edits. */
  const saved: NotifyTarget[] = JSON.parse(baseline);
  const update = (i: number, patch: Partial<NotifyTarget>) =>
    setTargets(targets.map((t, j) => (j === i ? { ...t, ...patch } : t)));
  const add = (kind: NotifyTarget["kind"]) =>
    setTargets([
      ...targets,
      { id: newFieldId(), kind, url: "", enabled: true, exclude: [], ...(kind === "webhook" ? { body: DEFAULT_BODY } : {}) },
    ]);

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    const invalid = targets.flatMap((t) => targetErrors(t, form));
    if (invalid.length) {
      setError(invalid.join("\n"));
      return;
    }
    const saved = targets.map((t) => (t.kind === "webhook" ? { ...t, body: format(t.body ?? "") ?? t.body } : t));
    setBusy(true);
    setError(null);
    try {
      await setFormNotify(form.id, saved);
      setTargets(saved);
      setBaseline(JSON.stringify(saved));
      toast("通知の設定を保存しました。公開中のサイトにすぐ効きます");
      onSaved();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card
      title="通知"
      description="問い合わせを受けたときに、Discord・Slack などに通知することができます。"
      onSubmit={save}
    >
      <Alert level="warning" copy={false}>
        通知先には、問い合わせの内容が送られます。URL に間違いがないか確かめてから保存してください。
      </Alert>
      {targets.map((t, i) => (
        <TargetEditor
          key={t.id}
          target={t}
          saved={saved.find((s) => s.id === t.id)}
          form={form}
          onChange={(patch) => update(i, patch)}
          onRemove={() => setTargets(targets.filter((_, j) => j !== i))}
        />
      ))}
      <div>
        <Menu
          label="通知先を追加"
          icon={<Plus size={14} />}
          fullWidth={false}
          items={(Object.keys(KINDS) as NotifyTarget["kind"][]).map((k) => ({
            key: k,
            label: KINDS[k].label,
            onSelect: () => add(k),
          }))}
        />
      </div>
      {error && <Alert level="error">{error}</Alert>}
      <Group gap="sm">
        <Button type="submit" variant="filled" loading={busy}>
          保存
        </Button>
        <Text size="xs" c="dimmed">
          こちらの設定は保存すると、公開中のサイトにすぐに効きます。「サイトに公開」を行う必要はありません。
        </Text>
      </Group>
    </Card>
  );
}

type TargetProps = {
  target: NotifyTarget;
  saved: NotifyTarget | undefined;
  form: Form;
  onChange: (patch: Partial<NotifyTarget>) => void;
  onRemove: () => void;
};

function TargetEditor({ target: t, saved, form, onChange, onRemove }: TargetProps) {
  const kind = KINDS[t.kind];
  const customized =
    !!saved &&
    (saved.kind === "webhook"
      ? !!saved.headers?.length || (format(saved.body ?? "") ?? saved.body) !== DEFAULT_BODY
      : saved.exclude.length > 0);
  const [open, setOpen] = useState(false);
  const [testing, setTesting] = useState(false);
  const [result, setResult] = useState<{ error: boolean; text: string } | null>(null);

  const test = async () => {
    setResult(null);
    const invalid = targetErrors(t, form);
    if (invalid.length) {
      setResult({ error: true, text: invalid.join("\n") });
      return;
    }
    setTesting(true);
    try {
      const req = request(t, sampleContext(form));
      await sendNotifyTest(
        t.kind,
        req.url,
        Object.entries(req.headers).map(([name, value]) => ({ name, value })),
        req.body,
      );
      setResult({ error: false, text: "テストを送りました。届いたか確かめてください" });
    } catch (err) {
      setResult({ error: true, text: String(err) });
    } finally {
      setTesting(false);
    }
  };

  const headers = t.headers ?? [];
  const setHeader = (i: number, patch: Partial<{ name: string; value: string }>) =>
    onChange({ headers: headers.map((h, j) => (j === i ? { ...h, ...patch } : h)) });

  return (
    <Paper withBorder radius="md" p="sm">
      <Stack gap="sm">
        <Group gap="sm" wrap="nowrap">
          <Text fw={600} size="sm">
            {kind.label}
          </Text>
          {customized && (
            <Badge size="sm" variant="light" color="gray">
              カスタマイズあり
            </Badge>
          )}
          <Group gap="xs" ml="auto" wrap="nowrap">
            <Switch label="通知する" checked={t.enabled} onChange={(e) => onChange({ enabled: e.currentTarget.checked })} />
            <ActionIcon variant="subtle" color="red" title="この通知先を削除" aria-label="この通知先を削除" onClick={onRemove}>
              <Trash2 size={16} />
            </ActionIcon>
          </Group>
        </Group>
        <TextInput
          label="Webhook の URL"
          description={kind.help}
          placeholder={kind.placeholder}
          value={t.url}
          onChange={(e) => onChange({ url: e.target.value })}
          // The part after # never reaches the server: likely a page for viewing, not the webhook.
          error={t.url.includes("#") ? "# 以降は送り先に届きません。閲覧用のページの URL ではなく、Webhook の URL を貼り付けてください" : undefined}
          spellCheck={false}
        />
        <Group gap="xs">
          <Button
            size="xs"
            variant="default"
            leftSection={<SlidersHorizontal size={14} />}
            rightSection={open ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
            onClick={() => setOpen(!open)}
          >
            カスタマイズ
          </Button>
          <Button size="xs" variant="default" leftSection={<Send size={14} />} loading={testing} disabled={!t.url.trim()} onClick={test}>
            テスト送信
          </Button>
        </Group>
        {result && <MessageText size="sm" error={result.error}>{result.text}</MessageText>}
        {open && (
          <Stack gap="md" className="notify-custom">
            {t.kind !== "webhook" && (
              <Stack gap={6}>
                <Text size="sm" fw={500}>
                  通知に含める項目
                </Text>
                <Text size="xs" c="dimmed">
                  オフにした項目は通知に含めません。あとで足した項目は含めます。
                </Text>
                {form.fields.map((f) => (
                  <Switch
                    key={f.id}
                    size="sm"
                    label={f.label || "名前のない項目"}
                    checked={!t.exclude.includes(f.id)}
                    onChange={(e) =>
                      onChange({
                        exclude: e.currentTarget.checked ? t.exclude.filter((id) => id !== f.id) : [...t.exclude, f.id],
                      })
                    }
                  />
                ))}
              </Stack>
            )}
            {t.kind === "webhook" && (
              <Tabs defaultValue="payload" keepMounted={false}>
                <Tabs.List mb="sm">
                  <Tabs.Tab value="payload">ペイロード</Tabs.Tab>
                  <Tabs.Tab value="headers" rightSection={headers.length > 0 ? <Badge size="sm" variant="light">{headers.length}</Badge> : undefined}>
                    ヘッダー
                  </Tabs.Tab>
                </Tabs.List>
                <Tabs.Panel value="payload">
                  <PayloadEditor value={t.body ?? ""} form={form} onChange={(body) => onChange({ body })} />
                </Tabs.Panel>
                <Tabs.Panel value="headers">
                  <Stack gap={6}>
                    <Text size="xs" c="dimmed">
                      認証が要る送り先なら、Authorization などを足します。値は D1 に保存され、公開用の Worker が読みます。Content-Type の既定は application/json です。
                    </Text>
                    {headers.map((h, i) => (
                      <Group key={i} gap="xs" wrap="nowrap">
                        <TextInput
                          placeholder="名前"
                          value={h.name}
                          onChange={(e) => setHeader(i, { name: e.target.value })}
                          w={200}
                          spellCheck={false}
                        />
                        <TextInput
                          placeholder="値"
                          value={h.value}
                          onChange={(e) => setHeader(i, { value: e.target.value })}
                          style={{ flex: 1 }}
                          spellCheck={false}
                        />
                        <ActionIcon
                          variant="subtle"
                          color="red"
                          title="ヘッダーを削除"
                          aria-label="ヘッダーを削除"
                          onClick={() => onChange({ headers: headers.filter((_, j) => j !== i) })}
                        >
                          <Trash2 size={16} />
                        </ActionIcon>
                      </Group>
                    ))}
                    <div>
                      <Button size="xs" leftSection={<Plus size={14} />} onClick={() => onChange({ headers: [...headers, { name: "", value: "" }] })}>
                        ヘッダーを追加
                      </Button>
                    </div>
                  </Stack>
                </Tabs.Panel>
              </Tabs>
            )}
          </Stack>
        )}
      </Stack>
    </Paper>
  );
}

const PLACEHOLDER_HELP: Record<string, string> = {
  form: "フォームの名前です。",
  form_id: "フォームの ID です。数値なので \"\" で囲みません。",
  page: "送信されたページの URL です。",
  received_at: "受信日時です。UTC の ISO 8601 形式です。",
  text: "Discord・Slack に送るのと同じ文章です。見出し、ページの URL、全項目が入ります。",
  fields: "全項目の配列です。配列なので \"\" で囲みません。",
};

/** A tooltip cannot scroll, so long examples stop after a few lines. */
const clip = (text: string, lines = 12) => {
  const all = text.split("\n");
  return all.length > lines ? [...all.slice(0, lines), "…"].join("\n") : text;
};

/** What a placeholder becomes when sent, with the test's sample values. */
function example(name: string, ctx: NotifyContext): string {
  const filled = render(`{{${name}}}`, { id: "", kind: "webhook", url: "", enabled: true, exclude: [] }, ctx);
  try {
    // Text comes escaped for a JSON string; arrays and numbers are JSON already.
    return RAW_PLACEHOLDERS.includes(name) ? JSON.stringify(JSON.parse(filled), null, 2) : JSON.parse(`"${filled}"`);
  } catch {
    return filled;
  }
}

/** A webhook's JSON payload, with buttons that insert placeholders at the cursor. */
function PayloadEditor({ value, form, onChange }: { value: string; form: Form; onChange: (value: string) => void }) {
  const fields = form.fields;
  const view = useRef<EditorView | null>(null);
  const [checked] = useDebouncedValue(value, 300);
  const errors = check(checked, fields);
  const sample = sampleContext(form);

  const insert = (name: string) => {
    const placeholder = `{{${name}}}`;
    const v = view.current;
    if (!v) return;
    const { from, to } = v.state.selection.main;
    // Text goes in quotes unless the cursor is already inside a string.
    const text = RAW_PLACEHOLDERS.includes(name) || inString(v.state.doc.toString(), from) ? placeholder : `"${placeholder}"`;
    v.dispatch({ changes: { from, to, insert: text }, selection: { anchor: from + text.length } });
    v.focus();
  };

  const chip = (name: string, help: string) => (
    <Tooltip
      key={name}
      multiline
      w={380}
      withArrow
      label={
        <Stack gap={4}>
          <Text size="xs">{help}</Text>
          <Text size="xs" c="dimmed">
            テスト送信での例
          </Text>
          <pre className="placeholder-example">{clip(example(name, sample))}</pre>
        </Stack>
      }
    >
      <Button size="compact-xs" variant="default" ff="monospace" fullWidth justify="flex-start" onClick={() => insert(name)}>
        {`{{${name}}}`}
      </Button>
    </Tooltip>
  );

  /** Replaces the whole payload; the tooltip shows what with. */
  const replaceButton = (label: string, help: string, template: string) => (
    <Tooltip
      multiline
      w={380}
      withArrow
      label={
        <Stack gap={4}>
          <Text size="xs">{help}</Text>
          <pre className="placeholder-example">{clip(template)}</pre>
        </Stack>
      }
    >
      <Button size="compact-xs" variant="subtle" color="gray" style={{ flexShrink: 0 }} onClick={() => onChange(template)}>
        {label}
      </Button>
    </Tooltip>
  );

  return (
    <Stack gap={6}>
      <Group gap="xs" justify="space-between" wrap="nowrap" align="flex-start">
        <Text size="xs" c="dimmed">
          送る JSON です。<Code>{"{{…}}"}</Code> は、送るときに問い合わせの内容に置き換わります。右のボタンを押すと、カーソルの位置に入ります。保存すると整形します。
        </Text>
        {replaceButton("初期状態に戻す", "最初に入っていた JSON に戻します。", DEFAULT_BODY)}
      </Group>
      <div className="payload-layout">
        <Stack gap={6} className="payload-main">
          <CodeEditor
            path="payload.json"
            value={value}
            onChange={onChange}
            autoClose={false}
            viewRef={view}
            className="code-editor payload-editor"
          />
          {errors.map((e) => (
            <Text key={e} size="xs" c="red">
              {e}
            </Text>
          ))}
        </Stack>
        <Stack gap={4} className="payload-chips payload-chips-values">
          <Text size="xs" c="dimmed">
            共通項目
          </Text>
          {PLACEHOLDERS.map((p) => chip(p, PLACEHOLDER_HELP[p]))}
        </Stack>
        <Stack gap={4} className="payload-chips payload-chips-fields">
          <Text size="xs" c="dimmed">
            フォーム項目
          </Text>
          {fields
            .filter((f) => f.label.trim())
            .map((f) => chip(`field:${f.label.trim().replace(/[{}]/g, "")}`, `「${f.label.trim()}」の値です。`))}
        </Stack>
      </div>
    </Stack>
  );
}
