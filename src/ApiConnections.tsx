import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Badge, Button, Checkbox, CopyButton as MantineCopyButton, ActionIcon, Group, Modal, PasswordInput, Tooltip, Stack, Text, TextInput, Textarea } from "@mantine/core";
import { Check, CircleHelp, Copy, ExternalLink, MoreHorizontal, Plus, RefreshCw, Trash2 } from "lucide-react";
import {
  ApiConnection,
  ApiGitHubCheck,
  WARN_DAYS,
  apiCheckGitHub,
  apiConnectionCode,
  apiConnections,
  apiTokenName,
  apiTokenUrl,
  createApiConnection,
  deleteApiConnection,
  firstExpiry,
  formatDate,
  parseGitHubDate,
} from "./lib/apiConnection";
import { TOKENS_PAGE } from "./lib/github";
import { Site, sitesState } from "./lib/sites";
import { ConnectionFlow } from "./ConnectionFlow";
import { Alert } from "./ui/Alert";
import { Card } from "./ui/Card";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { Menu } from "./ui/Menu";
import { toast } from "./ui/Toast";

/** Matches the check in `zwa_app::api_connection::create`. */
const NAME_MAX = 50;

/** What the form starts from: a new connection, or one being made again. */
type Draft = { id: string | null; name: string; sites: string[] };

/**
 * "外部ツール連携" in the app settings: connections that hand some sites to
 * an external tool running `zwa serve` (an AI agent on its own machine,
 * a script), each with its own tokens. The app's own tokens are never
 * exported.
 */
export function ApiConnections() {
  const [connections, setConnections] = useState<ApiConnection[] | null>(null);
  const [sites, setSites] = useState<Site[]>([]);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [help, setHelp] = useState(false);
  const [sealed, setSealed] = useState<{ name: string; text: string } | null>(null);
  const [deleting, setDeleting] = useState<ApiConnection | null>(null);
  const [error, setError] = useState<string | null>(null);

  const reload = () =>
    Promise.all([apiConnections(), sitesState()]).then(
      ([list, state]) => {
        setConnections(list);
        setSites(state.sites);
      },
      (err) => setError(String(err)),
    );

  useEffect(() => {
    void reload();
  }, []);

  const title = (id: string) => sites.find((s) => s.id === id)?.title ?? id;

  if (sealed) {
    return (
      <Card title={`「${sealed.name}」の接続を作りました`}>
        <Text size="sm">
          次の文字列を、外部ツールの環境で zwa config import に標準入力で渡してください。文字列はその環境の鍵でしか読めないので、チャットで送っても中身は読まれません。
        </Text>
        <Text size="sm" c="dimmed">
          この文字列は 24 時間たつと使えなくなり、一度取り込むと二度目は使えません。この画面を閉じると、もう表示できません。
        </Text>
        <Textarea value={sealed.text} readOnly autosize minRows={4} maxRows={10} styles={{ input: { fontFamily: "var(--mantine-font-family-monospace)", fontSize: 12 } }} />
        <Group>
          <MantineCopyButton value={sealed.text.trim()} timeout={1500}>
            {({ copied, copy }) => (
              <Button variant="filled" leftSection={copied ? <Check size={16} /> : <Copy size={16} />} onClick={copy}>
                {copied ? "コピーしました" : "コピー"}
              </Button>
            )}
          </MantineCopyButton>
          <Button variant="default" onClick={() => setSealed(null)}>
            閉じる
          </Button>
        </Group>
      </Card>
    );
  }

  if (draft) {
    return (
      <ConnectionForm
        draft={draft}
        sites={sites}
        onCancel={() => setDraft(null)}
        onDone={(name, text) => {
          toast(draft.id ? "接続を作り直しました" : "接続を作りました");
          setDraft(null);
          setSealed({ name, text });
          void reload();
        }}
      />
    );
  }

  return (
    <Card
      title="外部ツール連携"
      description="専用のマシンで動く AI エージェントなどに、サイトの操作を任せられます。接続ごとに専用のトークンを作って渡すので、このアプリのトークンは渡しません。"
      actions={
        <>
          {connections && connections.length > 0 && (
            <Tooltip label="しくみ">
              <ActionIcon variant="subtle" color="gray" aria-label="しくみ" onClick={() => setHelp(true)}>
                <CircleHelp size={16} />
              </ActionIcon>
            </Tooltip>
          )}
          <Button size="xs" leftSection={<Plus size={14} />} onClick={() => setDraft({ id: null, name: "", sites: [] })} disabled={sites.length === 0}>
            接続を作る
          </Button>
        </>
      }
    >
      {connections?.length === 0 && (
        <ConnectionFlow />
      )}
      {connections && connections.length > 0 && (
        <Text size="sm" c="dimmed">
          取り込んだ後は、このアプリを起動しておく必要はありません。GitHub のトークンの期限が近づいたときや、任せるサイトを変えるときは「作り直す」を使います。
        </Text>
      )}
      {connections?.map((c) => {
        const expiry = firstExpiry(c);
        const soon = expiry && expiry.getTime() - Date.now() < WARN_DAYS * 86400_000;
        return (
          <Stack key={c.id} gap={6}>
            <Group justify="space-between" wrap="nowrap">
              <Stack gap={2}>
                <Text fw={600}>{c.name}</Text>
                <Text size="sm" c="dimmed">
                  {c.sites.map(title).join("、")}
                </Text>
                <Text size="sm" c="dimmed">
                  {`${formatDate(new Date(c.created_at * 1000))} に作成。`}
                  {expiry && !soon && `GitHub のトークンは ${formatDate(expiry)} まで使えます。`}
                </Text>
              </Stack>
              <div>
                <Menu
                  compact
                  label={c.name}
                  title="操作"
                  icon={<MoreHorizontal size={16} />}
                  items={[
                    { key: "again", label: "作り直す", icon: <RefreshCw size={14} />, onSelect: () => setDraft({ id: c.id, name: c.name, sites: c.sites }) },
                    { key: "delete", label: "削除", icon: <Trash2 size={14} />, danger: true, onSelect: () => setDeleting(c) },
                  ]}
                />
              </div>
            </Group>
            {soon && expiry && (
              <Alert level="warning" compact>
                {`GitHub のトークンの期限が ${formatDate(expiry)} に切れます。「作り直す」で新しいトークンを登録してください。`}
              </Alert>
            )}
          </Stack>
        );
      })}
      {error && <Alert level="error">{error}</Alert>}
      <Modal opened={help} onClose={() => setHelp(false)} size="xl" title={<Text fw={600}>外部ツール連携のしくみ</Text>}>
        <ConnectionFlow />
      </Modal>
      {deleting && (
        <ConfirmDialog
          title={`「${deleting.name}」の接続を削除しますか？`}
          confirmLabel="削除する"
          danger
          onConfirm={async () => {
            const warning = await deleteApiConnection(deleting.id);
            await reload();
            if (warning) setError(`接続は削除しましたが、Cloudflare のトークンを削除できませんでした。後でもう一度試します。${warning}`);
            else toast("接続を削除しました");
          }}
          onClose={() => setDeleting(null)}
        >
          <Stack gap="xs">
            <Text size="sm">Cloudflare の専用トークンを削除します。この接続を取り込んだ外部ツールは、Cloudflare を操作できなくなります。</Text>
            <Text size="sm">GitHub のトークンは、GitHub の設定画面で削除してください。</Text>
            <Group>
              <Button size="xs" variant="default" leftSection={<ExternalLink size={14} />} onClick={() => openUrl(TOKENS_PAGE)}>
                GitHub のトークンの一覧を開く
              </Button>
            </Group>
          </Stack>
        </ConfirmDialog>
      )}
    </Card>
  );
}

type FormProps = {
  draft: Draft;
  sites: Site[];
  onCancel: () => void;
  onDone: (name: string, sealed: string) => void;
};

function ConnectionForm({ draft, sites, onCancel, onDone }: FormProps) {
  const [name, setName] = useState(draft.name);
  const [chosen, setChosen] = useState<string[]>(draft.sites.filter((id) => sites.some((s) => s.id === id)));
  const [tokens, setTokens] = useState<Record<string, string>>({});
  const [checks, setChecks] = useState<Record<string, ApiGitHubCheck | string>>({});
  const [recipient, setRecipient] = useState("");
  const [code, setCode] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const account = sites.find((s) => s.id === chosen[0])?.account_id;
  const otherAccounts = sites.some((s) => account && s.account_id !== account);

  useEffect(() => {
    const key = recipient.trim();
    if (!key) {
      setCode(null);
      return;
    }
    apiConnectionCode(key).then(setCode, () => setCode(null));
  }, [recipient]);

  const check = async (site: string) => {
    setChecks((c) => ({ ...c, [site]: "" }));
    try {
      const result = await apiCheckGitHub(site, tokens[site] ?? "");
      setChecks((c) => ({ ...c, [site]: result }));
    } catch (err) {
      setChecks((c) => ({ ...c, [site]: String(err) }));
    }
  };

  const ready =
    name.trim() !== "" && chosen.length > 0 && chosen.every((id) => (tokens[id] ?? "").trim() !== "") && recipient.trim().startsWith("age1");

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      const github = Object.fromEntries(chosen.map((id) => [id, tokens[id] ?? ""]));
      const created = await createApiConnection({ id: draft.id, name: name.trim(), sites: chosen, github, recipient: recipient.trim() });
      onDone(created.connection.name, created.sealed);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card
      title={draft.id ? `「${draft.name}」を作り直す` : "接続を作る"}
      description={
        draft.id
          ? "新しいトークンで作り直します。前の Cloudflare のトークンは、作り直せたら削除します。"
          : "外部ツールの環境ごとに 1 つ作ります。"
      }
      onSubmit={submit}
    >
      <TextInput
        label="接続の名前"
        description={`Cloudflare と GitHub のトークンの名前に使います。どの外部ツール用かわかる名前にしてください。${NAME_MAX} 文字までです。`}
        placeholder="例: エージェント用"
        value={name}
        onChange={(e) => setName(e.currentTarget.value)}
        maxLength={NAME_MAX}
      />

      <Stack gap={6}>
        <Text size="sm" fw={500}>
          操作するサイト
        </Text>
        {sites.map((s) => (
          <Checkbox
            key={s.id}
            label={s.title}
            checked={chosen.includes(s.id)}
            disabled={!!account && s.account_id !== account}
            onChange={(e) => {
              const on = e.currentTarget.checked;
              setChosen((c) => (on ? [...c, s.id] : c.filter((id) => id !== s.id)));
            }}
          />
        ))}
        <Text size="xs" c="dimmed">
          Cloudflare のトークンはアカウント全体が対象のため、このアカウントの他のサイトにも技術的には届きます。
          {otherAccounts && "別のアカウントのサイトは選べません。"}
        </Text>
      </Stack>

      {chosen.length > 0 && (
        <Stack gap="sm">
          <Stack gap={2}>
            <Text size="sm" fw={500}>
              GitHub のトークン
            </Text>
            <Text size="xs" c="dimmed">
              テーマの読み書きに使います。サイトごとに、この接続のためだけのトークンを作ってください。リポジトリはそのサイトのものだけ、権限は Contents の Read and write だけにします。期限は 1 年です。
            </Text>
          </Stack>
          {chosen.map((id) => {
            const result = checks[id];
            return (
              <Stack key={id} gap={4}>
                <Group align="flex-end" gap="xs" wrap="nowrap">
                  <PasswordInput
                    style={{ flex: 1 }}
                    label={siteTitle(sites, id)}
                    placeholder="github_pat_..."
                    autoComplete="off"
                    spellCheck={false}
                    value={tokens[id] ?? ""}
                    onChange={(e) => {
                      const value = e.currentTarget.value;
                      setTokens((t) => ({ ...t, [id]: value }));
                      setChecks((c) => ({ ...c, [id]: "" }));
                    }}
                  />
                  <Button variant="default" leftSection={<ExternalLink size={14} />} onClick={() => openUrl(apiTokenUrl(apiTokenName(name.trim() || "API")))}>
                    GitHub でトークンを作る
                  </Button>
                  <Button variant="default" disabled={!(tokens[id] ?? "").trim()} onClick={() => void check(id)}>
                    確認
                  </Button>
                </Group>
                {typeof result === "object" && (
                  <Text size="xs" c="green">
                    <Check size={12} /> 確認しました: {result.repo} に書き込めます
                    {parseGitHubDate(result.expires_at) && `。期限 ${formatDate(parseGitHubDate(result.expires_at)!)}`}
                  </Text>
                )}
                {typeof result === "string" && result && <Alert level="error">{result}</Alert>}
              </Stack>
            );
          })}
        </Stack>
      )}

      <Textarea
        label="外部ツールの環境の鍵"
        description="外部ツールの環境で zwa config request を実行し、表示された鍵を貼ってください。トークンはこの鍵で暗号化して渡すので、その環境でしか読めません。"
        placeholder="age1pq1..."
        autosize
        minRows={2}
        maxRows={6}
        spellCheck={false}
        value={recipient}
        onChange={(e) => setRecipient(e.currentTarget.value)}
        styles={{ input: { fontFamily: "var(--mantine-font-family-monospace)", fontSize: 12 } }}
      />
      {code && (
        <Group gap="xs">
          <Text size="sm">外部ツールの環境に表示された確認コードと同じか確かめてください:</Text>
          <Badge variant="light" size="lg" tt="none" ff="monospace">
            {code}
          </Badge>
        </Group>
      )}

      {error && <Alert level="error">{error}</Alert>}
      <Group>
        <Button type="submit" variant="filled" loading={busy} disabled={!ready}>
          {draft.id ? "作り直す" : "接続を作る"}
        </Button>
        <Button variant="default" onClick={onCancel} disabled={busy}>
          やめる
        </Button>
      </Group>
    </Card>
  );
}

const siteTitle = (sites: Site[], id: string) => sites.find((s) => s.id === id)?.title ?? id;
