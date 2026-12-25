import { useEffect, useMemo, useRef, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, FilePlus, ImagePlus, RotateCcw, Save, Trash2, Undo2, X } from "lucide-react";
import { previewUrl } from "./lib/media";
import { SiteSettings, getSiteSettings, saveSiteSettings } from "./lib/siteSettings";
import {
  ThemeData,
  ThemeFileData,
  decodeText,
  encodeText,
  isTextFile,
  loadTheme,
  reloadThemePreview,
  renderThemePreview,
  saveTheme,
  themeDefaults,
} from "./lib/themeFiles";
import { githubStatus } from "./lib/github";
import { notifyPublishStatusChange } from "./lib/publishStatus";
import { MediaPicker } from "./MediaPicker";
import {
  Badge,
  Button,
  Code,
  ColorInput,
  Group,
  Input,
  Modal,
  SegmentedControl,
  Stack,
  Switch,
  Text,
  TextInput,
  Textarea,
  Tooltip,
} from "@mantine/core";
import { Alert } from "./ui/Alert";
import { toast } from "./ui/Toast";
import { Card } from "./ui/Card";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { CodeEditor } from "./ui/CodeEditor";

const DESIGN_KEYS = [
  "theme.accent_color",
  "theme.color_mode",
  "theme.brightness",
  "theme.color_switch",
  "theme.logo",
  "theme.favicon",
  "theme.footer_text",
  "theme.custom_css",
  "theme.head_code",
  "theme.body_code",
];
// Values as the site generator reads them (crates/zwa-site, keys::COLOR_MODE …); "" = the default.
const COLOR_MODES = [
  { value: "", label: "閲覧者の OS に合わせる" },
  { value: "light", label: "ライト" },
  { value: "dark", label: "ダーク" },
];
const BRIGHTNESS = [
  { value: "-1", label: "暗め" },
  { value: "", label: "標準" },
  { value: "1", label: "明るめ" },
];
const DEFAULT_ACCENT = "#2f6feb";


/** Edits of the theme files not saved yet: new text, or null for deleted. */
type Draft = Record<string, string | null>;

/** What the screen held when it was left with unsaved changes. */
type Kept = {
  saved: ThemeData;
  draft: Draft;
  designSaved: SiteSettings;
  design: SiteSettings;
  selected: string;
  tab: "files" | "design";
};

/**
 * Unsaved changes per site (D1 database ID), kept while the app runs: there
 * is one theme, so leaving the screen keeps them and coming back goes on
 * from there. Quitting the app asks first (`hasUnsavedTheme`).
 */
const kept = new Map<string, Kept>();
export const hasUnsavedTheme = () => kept.size > 0;

/** `c2410c` → `#c2410c`: the color may be typed without the #. */
const withHash = (v: string) => (/^([0-9a-f]{3}|[0-9a-f]{6})$/i.test(v.trim()) ? `#${v.trim()}` : v.trim());
/** The design settings as saved and as the preview gets them. */
const designValues = (d: SiteSettings) =>
  Object.fromEntries(DESIGN_KEYS.map((k) => [k, k === "theme.accent_color" ? withHash(d[k] ?? "") : (d[k] ?? "")]));

const designDiffers = (a: SiteSettings, b: SiteSettings) => DESIGN_KEYS.some((k) => (a[k] ?? "") !== (b[k] ?? ""));

/**
 * The theme screen: edit the theme files (kept in the site's GitHub
 * repository) and the design settings while the preview beside them
 * rebuilds on every change. Saving the files makes one commit.
 */
export function ThemeScreen({ siteId, onChanged }: { siteId: string; onChanged: () => void }) {
  const restored = kept.get(siteId);
  const [tab, setTab] = useState<"files" | "design">(restored?.tab ?? "files");
  const [saved, setSaved] = useState<ThemeData | null>(restored?.saved ?? null);
  const [defaults, setDefaults] = useState<Record<string, string>>({});
  const [draft, setDraft] = useState<Draft>(restored?.draft ?? {});
  // Design settings (D1) as saved, and as edited.
  const [designSaved, setDesignSaved] = useState<SiteSettings | null>(restored?.designSaved ?? null);
  const [design, setDesign] = useState<SiteSettings | null>(restored?.design ?? null);
  const [selected, setSelected] = useState(restored?.selected ?? "style.css");
  const [repo, setRepo] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [adding, setAdding] = useState(false);
  const [inAppPreview, setInAppPreview] = useState(loadInAppPreview);

  const load = async () => {
    setLoadError(null);
    try {
      const [theme, defs, status, settings] = await Promise.all([loadTheme(), themeDefaults(), githubStatus(), getSiteSettings()]);
      const current = designValues(settings);
      setDesignSaved(current);
      setDesign(current);
      setSaved(theme);
      setDefaults(Object.fromEntries(defs.map((f) => [f.path, decodeText(f.content)])));
      setRepo(status.repo);
      setDraft({});
    } catch (err) {
      setLoadError(String(err));
    }
  };
  useEffect(() => {
    if (restored) {
      // Unsaved changes stay on what was read then, so saving still notices
      // a push made since; only what never changes is read again.
      Promise.all([themeDefaults(), githubStatus()]).then(([defs, status]) => {
        setDefaults(Object.fromEntries(defs.map((f) => [f.path, decodeText(f.content)])));
        setRepo(status.repo);
      }, (err) => setLoadError(String(err)));
    } else {
      void load();
    }
    // Fresh site data for the preview (posts may have changed since last time).
    void reloadThemePreview().catch(() => {});
  }, []);

  const custom = useMemo(() => new Map((saved?.files ?? []).map((f) => [f.path, f.content])), [saved]);
  const changed = Object.keys(draft).sort();
  const designChanged = !!design && !!designSaved && designDiffers(design, designSaved);
  const unsaved = changed.length + (designChanged ? 1 : 0);
  useEffect(() => {
    if (unsaved > 0 && saved && design && designSaved) kept.set(siteId, { saved, draft, designSaved, design, selected, tab });
    else kept.delete(siteId);
  }, [unsaved, saved, draft, design, designSaved, selected, tab]);

  /** The theme as it would be saved: GitHub's files with the draft applied (Base64). */
  const effective = useMemo(() => {
    const files = new Map(custom);
    for (const [path, text] of Object.entries(draft)) {
      if (text === null) files.delete(path);
      else files.set(path, encodeText(text));
    }
    return files;
  }, [custom, draft]);

  const preview = usePreview(saved ? effective : null, design);

  /** Every file to list: the built-in ones and the repository's. */
  const paths = [...new Set([...Object.keys(defaults), ...effective.keys()])].sort();
  const isCustom = (path: string) => effective.has(path);
  const textOf = (path: string): string | null => {
    if (path in draft) return draft[path] ?? defaults[path] ?? "";
    const c = custom.get(path);
    if (c !== undefined) return isTextFile(path) ? decodeText(c) : null;
    return defaults[path] ?? "";
  };
  const edit = (path: string, text: string) => {
    const original = custom.has(path) ? decodeText(custom.get(path)!) : undefined;
    const next = { ...draft };
    if (text === original) delete next[path];
    else next[path] = text;
    setDraft(next);
  };
  /** Back to the built-in file (or, for a file of its own, gone). */
  const revert = (path: string) => {
    const next = { ...draft };
    if (custom.has(path)) next[path] = null;
    else delete next[path];
    setDraft(next);
  };
  const undo = (path: string) => {
    const next = { ...draft };
    delete next[path];
    setDraft(next);
  };

  /** Saves the design settings (D1) and commits the files (GitHub). */
  const save = async () => {
    if (!saved) return;
    setSaving(true);
    setSaveError(null);
    try {
      if (designChanged && design) {
        await saveSiteSettings(designValues(design));
        setDesignSaved(design);
        void reloadThemePreview().catch(() => {});
      }
      if (changed.length > 0) {
        await saveTheme(
          saved.head,
          changed.map((path) => ({ path, content: draft[path] === null ? null : encodeText(draft[path]!) })),
          `テーマを更新（${changed.join(", ")}）`,
        );
        await load();
      }
      toast("テーマを保存しました", { description: "次に「サイトに公開」したときにサイトに反映されます" });
      notifyPublishStatusChange();
      onChanged();
    } catch (err) {
      setSaveError(String(err));
    } finally {
      setSaving(false);
    }
  };

  const text = textOf(selected);
  const builtIn = selected in defaults;
  return (
    <div className="editor theme-editor">
      <div className="editor-bar">
        <Text fw={600} px={8}>
          テーマ
        </Text>
        <SegmentedControl
          size="xs"
          value={tab}
          onChange={(v) => setTab(v as "files" | "design")}
          data={[
            { value: "files", label: "ファイル" },
            { value: "design", label: "デザイン設定" },
          ]}
        />
        <div style={{ flex: 1 }} />
        <Text size="xs" c="dimmed">
          プレビュー
        </Text>
        <SegmentedControl
          size="xs"
          value={inAppPreview ? "on" : "off"}
          onChange={(v) => {
            setInAppPreview(v === "on");
            saveInAppPreview(v === "on");
          }}
          data={[
            { value: "on", label: "ON" },
            { value: "off", label: "OFF" },
          ]}
        />
        <Button
          size="xs"
          variant="subtle"
          color="gray"
          leftSection={<ExternalLink size={14} />}
          disabled={!preview.url}
          onClick={() => openUrl(preview.url!)}
        >
          ブラウザで開く
        </Button>
        {unsaved > 0 && (
          <>
            <Badge variant="outline">未保存 {unsaved} 件</Badge>
            <Button size="xs" variant="subtle" color="gray" leftSection={<Undo2 size={14} />} onClick={() => setConfirmDiscard(true)} disabled={saving}>
              変更を破棄
            </Button>
          </>
        )}
        {repo && (
          <Tooltip label="theme/ のコミットの履歴">
            <Button size="xs" variant="subtle" color="gray" leftSection={<ExternalLink size={14} />} onClick={() => openUrl(`https://github.com/${repo}/commits/HEAD/theme`)}>
              履歴
            </Button>
          </Tooltip>
        )}
        <Button size="xs" variant="filled" leftSection={<Save size={14} />} loading={saving} disabled={unsaved === 0} onClick={save}>
          保存
        </Button>
      </div>
      {loadError && (
        <Alert level="error" actions={<Button size="xs" onClick={load}>読み込み直す</Button>}>
          {loadError}
        </Alert>
      )}
      {saveError && (
        <Alert level="error" title="保存できませんでした" actions={<Button size="xs" onClick={() => setSaveError(null)}>閉じる</Button>}>
          {saveError}
        </Alert>
      )}
      {!inAppPreview && preview.error && (
        <Alert level="error" title="テンプレートのエラー。プレビューは直前の状態のままです">
          {preview.error}
        </Alert>
      )}
      <div className="theme-body">
        <div className={`theme-side${inAppPreview ? "" : " is-wide"}`}>
          {tab === "design" ? (
            <div className="theme-design">
              {design && <DesignSettings values={design} onChange={setDesign} />}
            </div>
          ) : (
            <>
              <div className="theme-files">
                {paths.map((path) => (
                  <button
                    key={path}
                    type="button"
                    className={`theme-file${path === selected ? " is-active" : ""}`}
                    onClick={() => setSelected(path)}
                  >
                    <span className="theme-file-name">{path}</span>
                    {path in draft ? (
                      <span className="theme-file-mark is-draft" title="未保存の変更" />
                    ) : (
                      isCustom(path) && <span className="theme-file-mark" title="既定のテーマから変更済み" />
                    )}
                  </button>
                ))}
                <Button size="xs" variant="subtle" color="gray" leftSection={<FilePlus size={14} />} onClick={() => setAdding(true)} mt={6}>
                  ファイルを追加
                </Button>
              </div>
              <div className="theme-code">
                <div className="theme-code-bar">
                  <Code>{selected}</Code>
                  <Text size="xs" c="dimmed">
                    {selected in draft
                      ? draft[selected] === null
                        ? "削除します。保存すると既定のテーマに戻ります"
                        : "未保存"
                      : isCustom(selected)
                        ? "GitHub に保存済み"
                        : "既定のテーマです。編集すると、このファイルがリポジトリに追加されます"}
                  </Text>
                  <div style={{ flex: 1 }} />
                  {selected in draft && (
                    <Button size="xs" variant="subtle" color="gray" leftSection={<Undo2 size={14} />} onClick={() => undo(selected)}>
                      この変更を取り消す
                    </Button>
                  )}
                  {custom.has(selected) && draft[selected] !== null && (
                    <Button
                      size="xs"
                      variant="subtle"
                      color="gray"
                      leftSection={builtIn ? <RotateCcw size={14} /> : <Trash2 size={14} />}
                      onClick={() => revert(selected)}
                    >
                      {builtIn ? "既定に戻す" : "削除"}
                    </Button>
                  )}
                </div>
                {text === null ? (
                  <Text size="sm" c="dimmed" p="md">
                    画像などのファイルは、ここでは編集できません。GitHub で差し替えてください。
                  </Text>
                ) : (
                  <CodeEditor path={selected} value={text} onChange={(t) => edit(selected, t)} />
                )}
              </div>
            </>
          )}
        </div>
        {inAppPreview && <div className="theme-preview">
          <div className="theme-preview-bar">
            <Text size="xs" c="dimmed" style={{ flex: 1 }}>
              {preview.busy ? "プレビューを更新中…" : "プレビュー: 未保存の変更を含みます"}
            </Text>
          </div>
          {preview.error && (
            <Alert level="error" title="テンプレートのエラー。プレビューは直前の状態のままです">
              {preview.error}
            </Alert>
          )}
          {preview.url && (
            // No allow-top-navigation: a page in the preview must not replace the app.
            <iframe
              className="theme-frame"
              src={preview.url}
              title="プレビュー"
              sandbox="allow-scripts allow-same-origin allow-forms allow-modals allow-popups allow-popups-to-escape-sandbox"
            />
          )}
        </div>}
      </div>
      {adding && (
        <AddFileDialog
          exists={(p) => paths.includes(p)}
          onAdd={(path) => {
            setDraft({ ...draft, [path]: "" });
            setSelected(path);
            setAdding(false);
          }}
          onClose={() => setAdding(false)}
        />
      )}
      {confirmDiscard && (
        <ConfirmDialog
          title="未保存の変更を破棄しますか？"
          confirmLabel="破棄する"
          danger
          onConfirm={() => {
            setDraft({});
            setDesign(designSaved);
          }}
          onClose={() => setConfirmDiscard(false)}
        >
          <Text size="sm">{[...changed, ...(designChanged ? ["デザイン設定"] : [])].join("、")} の変更が消えます。保存済みの内容はそのままです。</Text>
        </ConfirmDialog>
      )}
    </div>
  );
}

// Whether the preview is shown next to the editor, per machine. When hidden
// it is still rebuilt, for a browser tab opened on it.
const IN_APP_PREVIEW_KEY = "zwa.theme.inAppPreview";

function loadInAppPreview() {
  try {
    return localStorage.getItem(IN_APP_PREVIEW_KEY) !== "off";
  } catch {
    return true;
  }
}

function saveInAppPreview(on: boolean) {
  try {
    localStorage.setItem(IN_APP_PREVIEW_KEY, on ? "on" : "off");
  } catch {
    // Not fatal.
  }
}

/**
 * Rebuilds the preview half a second after the files or the design settings
 * stop changing, one build at a time (the latest wins).
 */
function usePreview(files: Map<string, string> | null, design: SiteSettings | null) {
  const [url, setUrl] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const running = useRef(false);
  const queued = useRef<(() => Promise<void>) | null>(null);

  useEffect(() => {
    if (!files) return;
    const list: ThemeFileData[] = [...files].map(([path, content]) => ({ path, content }));
    const settings = design ? designValues(design) : {};
    const job = async () => {
      setBusy(true);
      try {
        const result = await renderThemePreview(list, settings);
        setUrl((u) => u ?? result.url);
        setError(null);
      } catch (err) {
        setError(String(err));
      } finally {
        setBusy(false);
      }
    };
    const timer = setTimeout(async () => {
      if (running.current) {
        queued.current = job;
        return;
      }
      running.current = true;
      let next: (() => Promise<void>) | null = job;
      while (next) {
        queued.current = null;
        await next();
        next = queued.current;
      }
      running.current = false;
    }, url ? 500 : 0);
    return () => clearTimeout(timer);
  }, [files, design]);

  return { url, busy, error };
}

/** A new file in theme/: a template part, a stylesheet or a script. */
function AddFileDialog({ exists, onAdd, onClose }: { exists: (path: string) => boolean; onAdd: (path: string) => void; onClose: () => void }) {
  const [path, setPath] = useState("");
  const p = path.trim();
  const error =
    p === ""
      ? null
      : !/^[A-Za-z0-9_-][A-Za-z0-9_./-]*\.(html|css|js)$/.test(p) || p.split("/").some((s) => s === "" || s.startsWith("."))
        ? "英数字・ハイフン・アンダースコアの名前に .html / .css / .js を付けてください。フォルダは / で区切ります"
        : exists(p)
          ? "同じ名前のファイルがあります"
          : null;
  return (
    <Modal opened onClose={onClose} title={<Text fw={600}>ファイルを追加</Text>} size="md">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (p && !error) onAdd(p);
        }}
      >
        <Stack gap="md">
          <TextInput
            label="ファイル名"
            description={'部品のテンプレートは {% include "header.html" %} のように読み込めます。.css と .js は /theme/<ファイル名> で公開されます。'}
            value={path}
            onChange={(e) => setPath(e.target.value)}
            error={error}
            placeholder="例: header.html"
            spellCheck={false}
            data-autofocus
          />
          <Group gap="sm" justify="flex-end">
            <Button onClick={onClose}>キャンセル</Button>
            <Button type="submit" variant="filled" disabled={!p || !!error}>
              追加
            </Button>
          </Group>
        </Stack>
      </form>
    </Modal>
  );
}

/** A: simple settings applied on top of the theme. */
function DesignSettings({ values, onChange }: { values: SiteSettings; onChange: (values: SiteSettings) => void }) {
  const [picking, setPicking] = useState<"theme.logo" | "theme.favicon" | null>(null);
  const set = (key: string, value: string) => onChange({ ...values, [key]: value });

  const imageField = (key: "theme.logo" | "theme.favicon", label: string, help: string) => (
    <Input.Wrapper label={label} description={help}>
      <Group gap="sm" mt={6}>
        {values[key] ? (
          <>
            <img className="design-thumb" src={previewUrl(values[key])} alt="" />
            <Code>{values[key]}</Code>
            <Button size="xs" onClick={() => setPicking(key)}>
              変更
            </Button>
            <Button size="xs" variant="subtle" color="gray" leftSection={<X size={14} />} onClick={() => set(key, "")}>
              外す
            </Button>
          </>
        ) : (
          <Button size="xs" leftSection={<ImagePlus size={14} />} onClick={() => setPicking(key)}>
            メディアから選ぶ
          </Button>
        )}
      </Group>
    </Input.Wrapper>
  );

  return (
    <Card title="デザイン設定" description="どのテーマでも使える、簡単な見た目の設定です。">
      <Group gap="sm" align="flex-end">
        <ColorInput
          label="強調色"
          description="リンクやボタンなどの色です。空欄なら既定の色です。"
          w={400}
          value={values["theme.accent_color"] ?? ""}
          placeholder={DEFAULT_ACCENT}
          onChange={(v) => set("theme.accent_color", v)}
          onBlur={() => set("theme.accent_color", withHash(values["theme.accent_color"] ?? ""))}
          format="hex"
          withEyeDropper={false}
          error={
            values["theme.accent_color"] && !/^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.test(values["theme.accent_color"].trim())
              ? "#c2410c のような形式で入力してください"
              : undefined
          }
        />
        {values["theme.accent_color"] && (
          <Button variant="subtle" color="gray" size="xs" mb={22} onClick={() => set("theme.accent_color", "")}>
            既定に戻す
          </Button>
        )}
      </Group>
      <Input.Wrapper label="ライト・ダーク">
        <Stack gap="sm" mt={6}>
          <Switch
            label="閲覧者による切り替え"
            description="サイトのヘッダーに、ライト・ダークと明るさを切り替えるボタンを出します。"
            checked={values["theme.color_switch"] === "on"}
            onChange={(e) => set("theme.color_switch", e.currentTarget.checked ? "on" : "")}
          />
          <div className="design-choice">
            <Text size="sm" w={110}>
              {values["theme.color_switch"] === "on" ? "最初の表示" : "表示"}
            </Text>
            <SegmentedControl
              size="xs"
              value={values["theme.color_mode"] ?? ""}
              onChange={(v) => set("theme.color_mode", v)}
              data={COLOR_MODES}
            />
          </div>
          <div className="design-choice">
            <Text size="sm" w={110}>
              {values["theme.color_switch"] === "on" ? "最初の明るさ" : "明るさ"}
            </Text>
            <SegmentedControl
              size="xs"
              value={values["theme.brightness"] ?? ""}
              onChange={(v) => set("theme.brightness", v)}
              data={BRIGHTNESS}
            />
          </div>
          <Text size="xs" c="dimmed">
            {values["theme.color_switch"] === "on"
              ? "閲覧者が切り替えると、次からはその人のブラウザで選んだ表示になります。"
              : "どの閲覧者にもこの表示で見せます。"}
            「閲覧者の OS に合わせる」のときと、閲覧者による切り替えがオンのときは、プレビューをアプリのライト・ダークに合わせて表示します。
          </Text>
        </Stack>
      </Input.Wrapper>
      {imageField("theme.logo", "ロゴ", "ヘッダーのサイト名の左に、高さ 32px で表示します。")}
      {imageField("theme.favicon", "ファビコン（favicon）", "ブラウザのタブに表示するアイコンです。正方形の PNG がおすすめです。")}
      <TextInput
        label="フッターの文言"
        value={values["theme.footer_text"] ?? ""}
        onChange={(e) => set("theme.footer_text", e.target.value)}
        placeholder="空欄の場合は「© サイト名」"
      />
      <Textarea
        label="追加 CSS"
        description="すべてのページの最後に読み込まれます。"
        autosize
        minRows={5}
        value={values["theme.custom_css"] ?? ""}
        onChange={(e) => set("theme.custom_css", e.target.value)}
        placeholder={".site-title { letter-spacing: 0.05em; }"}
        spellCheck={false}
        styles={{ input: { fontFamily: "var(--mantine-font-family-monospace)", fontSize: 13 } }}
      />
      <Textarea
        label="head に追加するコード"
        description="すべてのページの </head> の直前に、そのまま入れます。アクセス解析や所有確認のタグなどに使います。"
        autosize
        minRows={3}
        value={values["theme.head_code"] ?? ""}
        onChange={(e) => set("theme.head_code", e.target.value)}
        placeholder={'<meta name="google-site-verification" content="…">'}
        spellCheck={false}
        styles={{ input: { fontFamily: "var(--mantine-font-family-monospace)", fontSize: 13 } }}
      />
      <Textarea
        label="body の最後に追加するコード"
        description="すべてのページの </body> の直前に、そのまま入れます。"
        autosize
        minRows={3}
        value={values["theme.body_code"] ?? ""}
        onChange={(e) => set("theme.body_code", e.target.value)}
        placeholder={"<script>…</script>"}
        spellCheck={false}
        styles={{ input: { fontFamily: "var(--mantine-font-family-monospace)", fontSize: 13 } }}
      />
      <Text size="xs" c="dimmed">
        追加するコードは中身を確かめずに公開し、プレビューでも動きます。信頼できるコードだけを貼ってください。
      </Text>
      {picking && (
        <MediaPicker
          onPick={(m) => {
            set(picking, `/${m.r2_key}`);
            setPicking(null);
          }}
          onClose={() => setPicking(null)}
        />
      )}
    </Card>
  );
}
