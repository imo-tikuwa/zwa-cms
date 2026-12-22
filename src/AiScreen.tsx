import { useEffect, useState } from "react";
import { BarChart3, Cpu, MessageSquarePlus, Plus, Settings, Trash2 } from "lucide-react";
import {
  AiSettings,
  AiUsageRow,
  CustomPrompt,
  MODEL_LABELS,
  aiSiteEnabled,
  aiStatus,
  aiUsage,
  estimateCost,
  getAiSettings,
  saveAiSettings,
  setAiSiteEnabled,
} from "./lib/ai";
import { Button, Group, Modal, Paper, Radio, Stack, Switch, Table, Text, TextInput, Textarea } from "@mantine/core";
import { Alert } from "./ui/Alert";
import { toast } from "./ui/Toast";
import { Card } from "./ui/Card";
import { Section, SectionLayout } from "./ui/SectionLayout";
import { MessageText } from "./ui/CopyButton";
import { ConfirmDialog } from "./ui/ConfirmDialog";

type Message = { error: boolean; text: string } | null;

type AiSection = "model" | "prompts" | "usage";

const SECTIONS: Section<AiSection>[] = [
  { key: "model", label: "モデルと執筆方針", icon: <Cpu size={16} /> },
  { key: "prompts", label: "独自のプロンプト", icon: <MessageSquarePlus size={16} /> },
  { key: "usage", label: "使用量", icon: <BarChart3 size={16} /> },
];

/** Per-site AI settings and usage. The API key is per PC (app settings). */
export function AiScreen({
  siteTitle,
  hasKey,
  onOpenAppSettings,
}: {
  siteTitle: string;
  hasKey: boolean | null;
  onOpenAppSettings: () => void;
}) {
  const [section, setSection] = useState<AiSection>("model");
  const [enabled, setEnabled] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    aiSiteEnabled()
      .then(setEnabled)
      .catch((err) => setError(String(err)));
  }, []);
  const toggle = async (on: boolean) => {
    setEnabled(on);
    try {
      await setAiSiteEnabled(on);
      setError(null);
      toast(on ? `「${siteTitle}」で AI アシスタントをオンにしました` : `「${siteTitle}」で AI アシスタントをオフにしました`);
    } catch (err) {
      setEnabled(!on);
      setError(String(err));
    }
  };
  const keyNotice = hasKey === false && (
    <Alert
      level="info"
      title="Claude の API キーが登録されていません"
      actions={
        <Button size="xs" leftSection={<Settings size={14} />} onClick={onOpenAppSettings}>
          アプリの設定を開く
        </Button>
      }
    >
      <p>AI アシスタントを使うには、この PC に API キーを登録してください。キーはすべてのサイトで共通です。</p>
    </Alert>
  );
  return (
    <SectionLayout
      title="AI アシスタント"
      description="設定はサイトごとに保存され、どの PC からも同じものが使われます。"
      sections={SECTIONS}
      active={section}
      onSelect={setSection}
      notice={
        <>
          {enabled !== null && (
            <Paper withBorder radius="md" p="md">
              <Switch
                label={`「${siteTitle}」で AI アシスタントを使う`}
                description="オフにすると、記事の編集画面にアシスタントの欄と ✨ ボタンを出しません。"
                checked={enabled}
                onChange={(e) => void toggle(e.currentTarget.checked)}
              />
            </Paper>
          )}
          {error && <Alert level="error">{error}</Alert>}
          {enabled && keyNotice}
        </>
      }
      collapsed={!enabled}
    >
      {section === "usage" ? <UsageCard /> : section === "prompts" ? <PromptList /> : <ModelForm />}
    </SectionLayout>
  );
}

/**
 * Saves part of the AI settings. They are one value in D1, so the rest is
 * read again first and edits made in the other section are not overwritten.
 */
async function saveAiPart(patch: Partial<AiSettings>) {
  const current = await getAiSettings();
  await saveAiSettings({ ...current, ...patch });
}

/** Model and guidelines. */
function ModelForm() {
  const [settings, setSettings] = useState<AiSettings | null>(null);
  const [models, setModels] = useState<string[]>([]);
  const [defaultModel, setDefaultModelState] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<Message>(null);

  useEffect(() => {
    getAiSettings()
      .then(setSettings)
      .catch((err) => setMessage({ error: true, text: String(err) }));
    aiStatus()
      .then((s) => {
        setModels(s.models);
        setDefaultModelState(s.default_model);
      })
      .catch(() => {});
  }, []);

  if (!settings) return message ? <Alert level="error">{message.text}</Alert> : null;

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setMessage(null);
    try {
      await saveAiPart({ model: settings.model, guidelines: settings.guidelines });
      toast("モデルと執筆方針を保存しました");
    } catch (err) {
      setMessage({ error: true, text: String(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <form onSubmit={save}>
      <Stack gap="lg">
        <Card title="モデルと執筆方針">
          <Radio.Group
            label="モデル"
            description="高性能なモデルほど文章の質が上がり、料金も高くなります。"
            value={settings.model}
            onChange={(model) => setSettings({ ...settings, model })}
          >
            <Stack gap="xs" mt="xs">
              <Radio
                value=""
                label="PC の既定のモデルを使う"
                description={
                  defaultModel &&
                  `この PC では ${MODEL_LABELS[defaultModel]?.replace(/（.*）$/, "") ?? defaultModel} です。アプリの設定の「AI アシスタント」で変えられ、PC ごとに違うことがあります。`
                }
              />
              {models.map((m) => (
                <Radio key={m} value={m} label={MODEL_LABELS[m] ?? m} />
              ))}
            </Stack>
          </Radio.Group>
          <Textarea
            label="執筆方針"
            description="AI アシスタントへのすべての依頼に添えます。サイトの文体や読者像を書いておくと、提案がそろいます。"
            autosize
            minRows={4}
            value={settings.guidelines}
            onChange={(e) => setSettings({ ...settings, guidelines: e.target.value })}
            placeholder={"例: です・ます調で書く。専門用語には短い説明を付ける。読者は初心者。"}
          />
        </Card>

        <Group gap="sm">
          <Button type="submit" variant="filled" loading={busy}>
            保存
          </Button>
          {message && (
            <MessageText size="sm" error={message.error}>
              {message.text}
            </MessageText>
          )}
        </Group>
      </Stack>
    </form>
  );
}

const TARGET_LABELS: Record<CustomPrompt["target"], string> = { panel: "読むだけ", body: "本文と入れ替える" };

/** Custom prompts, a list edited one at a time like categories and tags. */
function PromptList() {
  const [prompts, setPrompts] = useState<CustomPrompt[] | null>(null);
  const [form, setForm] = useState<CustomPrompt | null>(null);
  const [isNew, setIsNew] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = () =>
    getAiSettings()
      .then((s) => setPrompts(s.prompts))
      .catch((err) => setError(String(err)));

  useEffect(() => {
    load();
  }, []);

  const edit = (p: CustomPrompt | null) => {
    setError(null);
    setIsNew(p === null);
    setForm(p ?? { id: crypto.randomUUID(), name: "", prompt: "", target: "panel" });
  };

  /** Replaces (or adds, or with `remove` drops) the prompt in the list saved in D1. */
  const write = async (p: CustomPrompt, remove = false) => {
    const current = (await getAiSettings()).prompts;
    const next = remove
      ? current.filter((q) => q.id !== p.id)
      : current.some((q) => q.id === p.id)
        ? current.map((q) => (q.id === p.id ? p : q))
        : [...current, p];
    await saveAiPart({ prompts: next });
    setPrompts(next);
  };

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!form) return;
    setBusy(true);
    setError(null);
    try {
      await write(form);
      toast(`プロンプト「${form.name}」を保存しました`);
      setForm(null);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  /** Errors are left to the confirmation dialog to show. */
  const remove = async () => {
    if (!form) return;
    await write(form, true);
    toast(`プロンプト「${form.name}」を削除しました`);
    setForm(null);
  };

  return (
    <Card
      title="独自のプロンプト"
      description="よく使う指示を、記事の編集画面の「AI アシスタント」にボタンとして追加できます。記事のタイトルと本文が一緒に渡されます。"
      actions={
        <Button size="xs" leftSection={<Plus size={14} />} onClick={() => edit(null)}>
          追加
        </Button>
      }
    >
      {!form && error && <Alert level="error">{error}</Alert>}
      {prompts?.length === 0 && (
        <Text size="sm" c="dimmed">
          まだありません。
        </Text>
      )}
      {prompts && prompts.length > 0 && (
        <Paper withBorder radius="md" style={{ overflow: "hidden" }}>
          <Table highlightOnHover verticalSpacing="xs" horizontalSpacing="md">
            <Table.Thead>
              <Table.Tr>
                <Table.Th>ボタンの名前</Table.Th>
                <Table.Th>回答の使い方</Table.Th>
              </Table.Tr>
            </Table.Thead>
            <Table.Tbody>
              {prompts.map((p) => (
                <Table.Tr key={p.id} onClick={() => edit(p)} style={{ cursor: "pointer" }}>
                  <Table.Td>
                    <Text size="sm" fw={500}>
                      {p.name || "（名前なし）"}
                    </Text>
                  </Table.Td>
                  <Table.Td>
                    <Text size="sm" c="dimmed">
                      {TARGET_LABELS[p.target]}
                    </Text>
                  </Table.Td>
                </Table.Tr>
              ))}
            </Table.Tbody>
          </Table>
        </Paper>
      )}

      <Modal
        opened={form !== null}
        onClose={() => !busy && setForm(null)}
        title={<Text fw={600}>{isNew ? "プロンプトを追加" : "プロンプトを編集"}</Text>}
        size="lg"
      >
        {form && (
          <form onSubmit={submit}>
            <Stack gap="md">
              <TextInput
                label="ボタンの名前"
                required
                value={form.name}
                onChange={(e) => setForm({ ...form, name: e.target.value })}
                placeholder="例: 箇条書きに整理"
                data-autofocus
              />
              <Textarea
                label="AI への指示"
                required
                autosize
                minRows={3}
                value={form.prompt}
                onChange={(e) => setForm({ ...form, prompt: e.target.value })}
                placeholder="例: 本文の要点を箇条書きで 5 つにまとめてください。"
              />
              <Radio.Group
                label="AI の回答をどう使うか"
                value={form.target}
                onChange={(v) => setForm({ ...form, target: v as CustomPrompt["target"] })}
              >
                <Stack gap="xs" mt="xs">
                  <Radio
                    value="panel"
                    label={TARGET_LABELS.panel}
                    description="回答をアシスタントの欄に表示します。本文は変わりません。例: 要約、感想、改善点の指摘"
                  />
                  <Radio
                    value="body"
                    label={TARGET_LABELS.body}
                    description="回答を新しい本文として、変更箇所を確認してから反映します。反映後も元に戻せます。例: 書き直し、整形"
                  />
                </Stack>
              </Radio.Group>
              {error && (
                <MessageText size="sm" error>
                  {error}
                </MessageText>
              )}
              <Group gap="sm">
                {!isNew && (
                  <Button variant="subtle" color="red" leftSection={<Trash2 size={16} />} disabled={busy} onClick={() => setConfirmDelete(true)}>
                    削除
                  </Button>
                )}
                <Group gap="sm" ml="auto">
                  <Button onClick={() => setForm(null)} disabled={busy}>
                    キャンセル
                  </Button>
                  <Button type="submit" variant="filled" loading={busy}>
                    保存
                  </Button>
                </Group>
              </Group>
            </Stack>
          </form>
        )}
      </Modal>
      {confirmDelete && form && (
        <ConfirmDialog
          title="プロンプトを削除しますか？"
          confirmLabel="削除する"
          danger
          onConfirm={remove}
          onClose={() => setConfirmDelete(false)}
        >
          <Text size="sm">「{form.name}」のボタンが編集画面から消えます。</Text>
        </ConfirmDialog>
      )}
    </Card>
  );
}

const fmtTokens = (n: number) => n.toLocaleString("ja-JP");
const fmtUsd = (n: number) => `$${n < 0.01 && n > 0 ? "<0.01" : n.toFixed(2)}`;

/** Tokens recorded in D1 by every PC that used AI on this site. */
function UsageCard() {
  const [rows, setRows] = useState<AiUsageRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    aiUsage()
      .then(setRows)
      .catch((err) => setError(String(err)));
  }, []);

  const months = [...new Set((rows ?? []).map((r) => r.month))];

  return (
    <Card
      title="このサイトの使用量"
      description="使ったトークン数と、そこから計算した料金の目安を月ごとに表示します。実際の請求額は Claude Console の Usage / Billing で確認してください。"
    >
      {error && <Alert level="error">{error}</Alert>}
      {rows?.length === 0 && (
        <Text size="sm" c="dimmed">
          まだ使っていません。
        </Text>
      )}
      {months.map((month) => {
        const items = rows!.filter((r) => r.month === month);
        const costs = items.map(estimateCost);
        const total = costs.every((c) => c !== null) ? costs.reduce<number>((a, c) => a + c!, 0) : null;
        return (
          <Stack key={month} gap={6}>
            <Group gap="xs">
              <Text fw={600} size="sm">
                {month}
              </Text>
              {total !== null && (
                <Text size="sm" c="dimmed">
                  約 {fmtUsd(total)}
                </Text>
              )}
            </Group>
            <Paper withBorder radius="md" style={{ overflow: "hidden" }}>
              <Table verticalSpacing={6} horizontalSpacing="md">
                <Table.Thead>
                  <Table.Tr>
                    <Table.Th>モデル</Table.Th>
                    <Table.Th ta="right">回数</Table.Th>
                    <Table.Th ta="right">入力トークン</Table.Th>
                    <Table.Th ta="right">出力トークン</Table.Th>
                    <Table.Th ta="right">料金の目安</Table.Th>
                  </Table.Tr>
                </Table.Thead>
                <Table.Tbody>
                  {items.map((r, i) => (
                    <Table.Tr key={r.model}>
                      <Table.Td>{MODEL_LABELS[r.model]?.replace(/（.*）$/, "") ?? r.model}</Table.Td>
                      <Table.Td ta="right">{r.requests}</Table.Td>
                      <Table.Td ta="right">{fmtTokens(r.input_tokens + r.cache_read_tokens + r.cache_write_tokens)}</Table.Td>
                      <Table.Td ta="right">{fmtTokens(r.output_tokens)}</Table.Td>
                      <Table.Td ta="right">{costs[i] === null ? "—" : fmtUsd(costs[i]!)}</Table.Td>
                    </Table.Tr>
                  ))}
                </Table.Tbody>
              </Table>
            </Paper>
          </Stack>
        );
      })}
    </Card>
  );
}
