import { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { Button, Code, Group, List, Paper, PasswordInput, Stack, Stepper, Table, Text, TextInput } from "@mantine/core";
import { ExternalLink, KeyRound, Trash2, Unlink } from "lucide-react";
import { Site, SitesState } from "./lib/sites";
import { DeleteSiteDialog } from "./SiteDelete";
import { GuideImage } from "./ui/GuideImage";
import cloudflareTokenImage from "./assets/guide/cloudflare-token-github.png";
import newRepoImage from "./assets/guide/github-new-repo.png";
import tokenImage from "./assets/guide/github-token.png";
import {
  GitHubStatus,
  TEMPLATE_REPO,
  TOKENS_PAGE,
  TOKENS_PERMISSION,
  githubCheckToken,
  githubLink,
  githubSetToken,
  githubStatus,
  githubSetZwaVersion,
  githubZwaVersion,
  isNewerVersion,
  newRepoUrl,
  templateWorkflowUrl,
  type ZwaVersion,
  tokenName,
  tokenUrl,
} from "./lib/github";
import { TOKEN_PAGE } from "./lib/auth";
import { formatDate } from "./lib/posts";
import { Alert } from "./ui/Alert";
import { Card } from "./ui/Card";
import { Menu } from "./ui/Menu";
import { CopyButton, MessageText } from "./ui/CopyButton";
import { toast } from "./ui/Toast";
import { PageHeader } from "./ui/PageHeader";

/**
 * Shown instead of the site until it has a repository: the second half of
 * making a site (the theme and scheduled posts live there).
 */
export function GitHubSetup({ onDone, ...leave }: LeaveProps & { onDone: (s: GitHubStatus) => void }) {
  const siteId = leave.site.id;
  const [status, setStatus] = useState<GitHubStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    githubStatus().then(setStatus, (e) => setError(String(e)));
  }, []);
  const retry = () =>
    githubStatus().then(
      (s) => {
        setStatus(s);
        if (s.can_make_tokens === false) {
          toast("まだ権限が足りません", { level: "error", description: `${TOKENS_PERMISSION} を追加して保存したか確認してください` });
        }
      },
      (e) => toast("確認できませんでした", { level: "error", description: String(e) }),
    );
  return (
    <div className="setup">
      <PageHeader title="GitHub のリポジトリを用意" />
      <Text size="sm" c="dimmed">
        サイトのテーマは GitHub のリポジトリに置きます。保存ごとにコミットされるので、変更の履歴が GitHub に残ります。予約投稿の公開も、このリポジトリの GitHub Actions で行います。
      </Text>
      <TokenNote />
      {error && <Alert level="error">{error}</Alert>}
      {status &&
        (status.can_make_tokens === false ? (
          <CloudflarePermission onRetry={retry} />
        ) : (
          <SetupSteps siteId={siteId} status={status} onDone={onDone} />
        ))}
      <LeaveCard {...leave} />
    </div>
  );
}

/** Props for leaving a site that will not be set up. */
type LeaveProps = { site: Site; onForget: () => void; onDeleted: (s: SitesState) => void };

/**
 * For a site that will not be set up: right after making a site (D1 and R2
 * exist, GitHub not yet), or one used on another PC that this PC no longer
 * needs.
 */
function LeaveCard({ site, onForget, onDeleted }: LeaveProps) {
  const [deleting, setDeleting] = useState(false);
  return (
    <Card title="このサイトを使わない場合">
      <Group gap="sm" wrap="nowrap">
        <Button flex="none" leftSection={<Unlink size={16} />} onClick={onForget}>
          この PC の一覧から外す
        </Button>
        <Text size="xs" c="dimmed">
          Cloudflare と GitHub のものは残ります。別の PC で使っているサイトなら、こちらを選びます。
        </Text>
      </Group>
      <Group gap="sm" wrap="nowrap">
        <Button flex="none" color="red" variant="light" leftSection={<Trash2 size={16} />} onClick={() => setDeleting(true)}>
          サイトを削除
        </Button>
        <Text size="xs" c="dimmed">
          Cloudflare に作ったもの（D1・R2・Worker など）をすべて削除します。元に戻せません。
        </Text>
      </Group>
      {deleting && <DeleteSiteDialog site={site} onDeleted={onDeleted} onClose={() => setDeleting(false)} />}
    </Card>
  );
}

/** A site linked on another PC: this PC needs its own token to save the theme. */
export function GitHubTokenSetup({ repo, onDone, ...leave }: LeaveProps & { repo: string; onDone: (s: GitHubStatus) => void }) {
  return (
    <div className="setup">
      <PageHeader title="この PC に GitHub のトークンを登録" />
      <Text size="sm" c="dimmed">
        このサイトのテーマは <Code>{repo}</Code> にあります。テーマの読み書きのために、この PC 用のトークンを作って登録してください。GitHub のトークンは作ったときに一度しか表示されないため、PC ごとに作ります。
      </Text>
      <Card title="トークン">
        <TokenStep
          name={repo.split("/").pop() ?? repo}
          tokenName={tokenName(repo, true)}
          submitLabel="登録する"
          onSubmit={async (token) => {
            onDone(await githubSetToken(token));
            toast("トークンを登録しました");
          }}
        />
      </Card>
      <LeaveCard {...leave} />
    </div>
  );
}

/** The "GitHub" section of the site info screen. */
export function GitHubInfo() {
  const [status, setStatus] = useState<GitHubStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    githubStatus().then(setStatus, (e) => setError(String(e)));
  }, []);
  if (!status) return error ? <Alert level="error">{error}</Alert> : <Text c="dimmed">読み込み中…</Text>;
  return (
    <>
      <LinkedCard status={status} onDone={setStatus} />
      <ZwaVersionCard />
      <TokenNote />
    </>
  );
}

/** Which zwa release GitHub Actions uses for scheduled posts. */
function ZwaVersionCard() {
  const [info, setInfo] = useState<ZwaVersion | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    githubZwaVersion().then(setInfo, (e) => setError(String(e)));
  }, []);

  const raise = async (version: string) => {
    setBusy(true);
    setError(null);
    try {
      await githubSetZwaVersion(version);
      setInfo((i) => i && { ...i, version });
      toast(`予約投稿で zwa ${version} を使うようにしました`);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const newer = info?.pinned && info.latest && (!info.version || isNewerVersion(info.latest, info.version)) ? info.latest : null;
  return (
    <Card title="予約投稿で使う zwa">
      {error && <Alert level="error">{error}</Alert>}
      {!info && !error && <Text c="dimmed">読み込み中…</Text>}
      {info?.pinned && (
        <Stack gap="xs">
          <dl className="media-facts">
            <dt>使う版</dt>
            <dd>
              <Code>{info.version ?? "未設定"}</Code>
            </dd>
          </dl>
          {newer ? (
            <Group gap="sm">
              <Button size="xs" loading={busy} onClick={() => void raise(newer)}>
                {newer} にする
              </Button>
              <Text size="xs" c="dimmed">
                リポジトリの zwa-version を書き換えます。次の予約投稿から新しい版で公開します。
              </Text>
            </Group>
          ) : (
            info.latest && (
              <Text size="xs" c="dimmed">
                最新の版です。
              </Text>
            )
          )}
        </Stack>
      )}
      {info && !info.pinned && (
        <Stack gap="xs">
          <Text size="sm">このリポジトリのワークフローは古い形式で、予約投稿のたびに zwa の開発中のコードをビルドします。</Text>
          <Text size="xs" c="dimmed">
            版を選べるようにするには、GitHub でリポジトリの .github/workflows/zwa-publish.yml を、テンプレートの新しい内容に置き換えてください。
          </Text>
          <Group>
            <Button size="xs" variant="default" leftSection={<ExternalLink size={14} />} onClick={() => void openUrl(templateWorkflowUrl())}>
              テンプレートのワークフローを開く
            </Button>
          </Group>
        </Stack>
      )}
    </Card>
  );
}

/** What GitHub gets and what the one token can do. */
function TokenNote() {
  return (
    <Paper withBorder radius="md" p="sm">
      <Group gap={8} mb={6} wrap="nowrap">
        <span className="flow-icon">
          <KeyRound size={18} />
        </span>
        <Text size="sm" fw={600}>
          GitHub で行うこと
        </Text>
      </Group>
      <List size="xs" c="dimmed" spacing={2}>
        <List.Item>テンプレートからリポジトリを作ります。中身はテーマとワークフローで、記事は Cloudflare の D1 にあり、リポジトリには入りません</List.Item>
        <List.Item>そのリポジトリだけを対象にした、期限なしのトークンを作ります。保存先はこの PC のキーチェーンと、Cloudflare の予約用の Worker です</List.Item>
        <List.Item>
          トークンでできるのは、テーマの保存のためのファイルの読み書き、ワークフローの起動、シークレットの上書きです。ワークフローの書き換えと、シークレットの読み出しはできません
        </List.Item>
      </List>
    </Paper>
  );
}

/** The link makes a Cloudflare token for Actions, so the user's token must be able to. */
function CloudflarePermission({ onRetry }: { onRetry: () => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  return (
    <Alert
      level="warning"
      copy={false}
      title="Cloudflare のユーザー API トークンに権限を追加してください"
      actions={
        <>
          <Button size="xs" leftSection={<ExternalLink size={14} />} onClick={() => openUrl(TOKEN_PAGE)}>
            Cloudflare の API トークンの管理画面を開く
          </Button>
          <Button
            size="xs"
            variant="filled"
            loading={busy}
            onClick={async () => {
              setBusy(true);
              await onRetry();
              setBusy(false);
            }}
          >
            もう一度確認
          </Button>
        </>
      }
    >
      <p>
        GitHub Actions から Cloudflare に公開するためのトークンを、アプリが自動で作ります。そのために、アプリに登録した Cloudflare のユーザー API トークンへ次の権限を追加してください。
      </p>
      <ol className="steps">
        <li>Cloudflare の API トークンの管理画面で、このアプリに登録したトークンの「Edit」を開きます</li>
        <li>
          <Code>{TOKENS_PERMISSION}</Code>（日本語の画面では「アカウント / API トークン / 編集」）を追加して保存します
          <GuideImage src={cloudflareTokenImage} alt="Cloudflare の API トークンの編集画面" />
        </li>
        <li>「もう一度確認」を押すと、設定の手順が表示されます</li>
      </ol>
    </Alert>
  );
}

/** What the prefilled GitHub token page should show, field by field. */
function TokenFields({ rows }: { rows: [string, React.ReactNode][] }) {
  return (
    <Table className="token-fields" withTableBorder withColumnBorders verticalSpacing={6} fz="sm">
      <Table.Tbody>
        {rows.map(([k, v]) => (
          <Table.Tr key={k}>
            <Table.Th>{k}</Table.Th>
            <Table.Td>{v}</Table.Td>
          </Table.Tr>
        ))}
      </Table.Tbody>
    </Table>
  );
}

function OpenButton({ url, label, filled }: { url: string; label: string; filled?: boolean }) {
  return (
    <div>
      <Button size="xs" variant={filled ? "filled" : "default"} leftSection={<ExternalLink size={14} />} onClick={() => openUrl(url)}>
        {label}
      </Button>
    </div>
  );
}

/** A value to type into GitHub's form, with a copy button. */
function CopyValue({ value }: { value: string }) {
  return (
    <Group gap={4} wrap="nowrap" component="span" style={{ display: "inline-flex" }}>
      <Code>{value}</Code>
      <CopyButton text={() => value} />
    </Group>
  );
}

function ErrorText({ error }: { error: string | null }) {
  return (
    error && (
      <MessageText size="sm" error>
        {error}
      </MessageText>
    )
  );
}

/** The repository from the template, then the token. */
function SetupSteps({ siteId, status, onDone }: { siteId: string; status: GitHubStatus; onDone: (s: GitHubStatus) => void }) {
  const [active, setActive] = useState(0);
  const [name, setName] = useState(status.repo?.split("/").pop() ?? `zwa-${siteId}`);
  return (
    <Card title="設定の手順">
      <Stepper active={active} onStepClick={setActive} size="sm" allowNextStepsSelect={false}>
        <Stepper.Step label="リポジトリ" description="テンプレートから作る">
          <RepoStep name={name} onName={setName} onNext={() => setActive(1)} />
        </Stepper.Step>
        <Stepper.Step label="トークン" description="作って登録する">
          <TokenStep
            name={name.trim()}
            tokenName={tokenName(name.trim())}
            submitLabel="連携する"
            notice={
              !status.published && (
                <Alert level="info" compact>
                  予約投稿が動くのは、最初に「サイトに公開」したあとからです。予約投稿でサイトが初めて公開されてしまわないようにするためです。
                </Alert>
              )
            }
            onBack={() => setActive(0)}
            onSubmit={async (token) => {
              onDone(await githubLink(token, name.trim()));
              toast("GitHub のリポジトリと連携しました");
            }}
          />
        </Stepper.Step>
      </Stepper>
    </Card>
  );
}

const validName = (name: string) => /^[A-Za-z0-9._-]+$/.test(name);

function RepoStep({ name, onName, onNext }: { name: string; onName: (name: string) => void; onNext: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const check = (next: () => void) => {
    if (!validName(name.trim())) {
      setError("リポジトリ名は英数字・ハイフン・アンダースコア・ピリオドで入力してください");
      return;
    }
    setError(null);
    next();
  };
  return (
    <Stack gap="md" mt="md">
      <TextInput
        label="リポジトリ名"
        description="GitHub に作るリポジトリの名前です。"
        value={name}
        onChange={(e) => onName(e.target.value)}
        error={error}
        spellCheck={false}
      />
      <ol className="steps">
        <li>
          下のボタンで、テンプレートからリポジトリを作るページを開きます
          <Group gap="xs">
            <Button size="xs" leftSection={<ExternalLink size={14} />} onClick={() => check(() => openUrl(newRepoUrl(name.trim())))}>
              テンプレートからリポジトリを作る
            </Button>
            <Button size="xs" variant="subtle" color="gray" onClick={() => openUrl(`https://github.com/${TEMPLATE_REPO}`)}>
              テンプレートを見る
            </Button>
          </Group>
        </li>
        <li>
          開いたページが次のとおりになっていることを確認して、「Create repository」を押します
          <TokenFields
            rows={[
              ["Start with a template", <Code>{TEMPLATE_REPO}</Code>],
              ["Include all branches", "Off のまま"],
              ["Owner", "自分のアカウント"],
              ["Repository name", <CopyValue value={name.trim()} />],
              ["Description", "空欄のままで構いません"],
              [
                "Choose visibility",
                <>
                  Private
                  <Text size="xs" c="dimmed">
                    Public でも構いません。中身はテーマとワークフローで、記事やトークンは入りません
                  </Text>
                </>,
              ],
            ]}
          />
          <GuideImage src={newRepoImage} alt="テンプレートからリポジトリを作るページ" />
        </li>
        <li>リポジトリができたら「次へ」を押します</li>
      </ol>
      <div>
        <Button variant="filled" onClick={() => check(onNext)}>
          次へ
        </Button>
      </div>
    </Stack>
  );
}

function TokenStep({
  name,
  tokenName,
  submitLabel,
  notice,
  onBack,
  onSubmit,
}: {
  /** Repository name (without the owner). */
  name: string;
  tokenName: string;
  submitLabel: string;
  notice?: React.ReactNode;
  onBack?: () => void;
  onSubmit: (token: string) => Promise<void>;
}) {
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Set when the token expires: shown, then the next press goes ahead.
  const [expires, setExpires] = useState<string | null>(null);

  const submit = async () => {
    if (!token.trim()) {
      setError("作ったトークンを貼り付けてください");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      if (!expires) {
        const c = await githubCheckToken(token);
        if (!c.fine_grained) {
          setError("fine-grained のトークンではありません。Tokens (classic) は使えないため、上のボタンから作り直してください。");
          return;
        }
        if (c.expires_at) {
          setExpires(c.expires_at);
          return;
        }
      }
      await onSubmit(token);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Stack gap="md" mt="md">
      {notice}
      <ol className="steps">
        <li>
          下のボタンで GitHub のトークン作成ページを開きます
          <OpenButton url={tokenUrl(tokenName)} label="トークンを作る" />
        </li>
        <li>
          開いたページが次のとおりになっていることを確認して、「Generate token」を押します。名前・期限・権限は入力済みで、自分で選ぶのは Repository access だけです
          <TokenFields
            rows={[
              ["Token name", <CopyValue value={tokenName} />],
              [
                "Expiration",
                <Stack gap={6} py={2}>
                  <b>No expiration</b>
                  <Alert level="warning" compact copy={false}>
                    GitHub の黄色い注意が出ますが、このままにします。期限が切れると、テーマの保存と予約投稿が止まるためです
                  </Alert>
                </Stack>,
              ],
              [
                "Repository access",
                <>
                  <b>Only select repositories</b> に切り替える
                  <br />
                  「Select repositories」で <CopyValue value={name} /> を選ぶ
                </>,
              ],
              [
                "Permissions",
                <>
                  <Code>Contents</Code>・<Code>Actions</Code>・<Code>Secrets</Code> が Read and write
                  <Text size="xs" c="dimmed">
                    <Code>Metadata</Code> の Read-only は自動で付きます
                  </Text>
                </>,
              ],
            ]}
          />
          <GuideImage src={tokenImage} alt="トークン作成ページ" />
          確認のダイアログが出たら、もう一度「Generate token」を押します
        </li>
        <li>表示されたトークンをコピーして、下に貼り付けて「{submitLabel}」を押します</li>
      </ol>
      <PasswordInput
        label="トークン"
        value={token}
        onChange={(e) => {
          setToken(e.target.value);
          setExpires(null);
        }}
        autoComplete="off"
        spellCheck={false}
      />
      {expires && (
        <Alert level="warning" compact copy={false}>
          このトークンの期限は {expires} です。期限が切れると、テーマの保存と予約投稿が止まります。No expiration で作り直すか、このまま「{submitLabel}」を押してください。
        </Alert>
      )}
      <ErrorText error={error} />
      <Group gap="sm">
        {onBack && (
          <Button onClick={onBack} disabled={busy}>
            戻る
          </Button>
        )}
        <Button variant="filled" loading={busy} onClick={submit}>
          {submitLabel}
        </Button>
      </Group>
    </Stack>
  );
}

function LinkedCard({ status, onDone }: { status: GitHubStatus; onDone: (s: GitHubStatus) => void }) {
  const [renewing, setRenewing] = useState(false);
  const repo = status.repo ?? "";
  const repoUrl = `https://github.com/${repo}`;
  return (
    <Card
      title="リポジトリ"
      actions={
        <Menu
          label="GitHub で開く"
          icon={<ExternalLink size={14} />}
          fullWidth={false}
          items={[
            { key: "repo", label: "リポジトリ", onSelect: () => openUrl(repoUrl) },
            { key: "theme", label: "テーマ（theme/）の履歴", onSelect: () => openUrl(`${repoUrl}/commits/HEAD/theme`) },
            { key: "actions", label: "Actions（ワークフローの実行履歴）", onSelect: () => openUrl(`${repoUrl}/actions`) },
          ]}
        />
      }
    >
      <dl className="media-facts">
        <dt>リポジトリ</dt>
        <dd>
          <Code>{repo}</Code>
        </dd>
        <dt>予約投稿</dt>
        <dd>
          5 分ごとに確認
          {!status.published && "。最初の「サイトに公開」の後から動きます"}
        </dd>
        {status.dispatched_at && (
          <>
            <dt>最後の自動公開</dt>
            <dd>{formatDate(status.dispatched_at)} に GitHub Actions を起動。結果は Actions の画面で確認できます</dd>
          </>
        )}
      </dl>
      {status.dispatch_error && (
        <Alert
          level="error"
          title="予約投稿を自動で公開できませんでした"
          actions={
            <Button size="xs" variant="default" leftSection={<ExternalLink size={14} />} onClick={() => openUrl(`${repoUrl}/actions`)}>
              Actions を開く
            </Button>
          }
        >
          {status.dispatch_error}
        </Alert>
      )}
      {renewing ? (
        <TokenStep
          name={repo.split("/").pop() ?? repo}
          tokenName={tokenName(repo, true)}
          submitLabel="登録し直す"
          onBack={() => setRenewing(false)}
          onSubmit={async (token) => {
            onDone(await githubLink(token, repo));
            setRenewing(false);
            toast("トークンを登録し直しました", {
              description: "古いトークンは、GitHub のトークンの一覧から削除してください",
            });
          }}
        />
      ) : (
        <Group gap="sm">
          <Button size="xs" onClick={() => setRenewing(true)}>
            トークンを作り直す
          </Button>
          <Text size="xs" c="dimmed">
            トークンを削除したときや、漏れたおそれがあるときに使います。
          </Text>
          <Button size="xs" variant="subtle" color="gray" leftSection={<ExternalLink size={14} />} onClick={() => openUrl(TOKENS_PAGE)}>
            GitHub のトークンの一覧
          </Button>
        </Group>
      )}
    </Card>
  );
}
