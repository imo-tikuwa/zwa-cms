import { useState } from "react";
import { Code, Text, TextInput } from "@mantine/core";
import { Site, SitesState, deleteSite } from "./lib/sites";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { toast } from "./ui/Toast";

/** Deletes the site and what the app made for it, after the site ID is typed. */
export function DeleteSiteDialog({ site, onDeleted, onClose }: { site: Site; onDeleted: (s: SitesState) => void; onClose: () => void }) {
  const [typedId, setTypedId] = useState("");
  return (
    <ConfirmDialog
      title={`「${site.title}」を削除しますか？`}
      confirmLabel="削除する"
      danger
      confirmDisabled={typedId !== site.id}
      onConfirm={async () => {
        const { state, warnings } = await deleteSite(site.id);
        toast(`「${site.title}」を削除しました`, {
          level: warnings.length ? "error" : "success",
          description: warnings.join("\n") || undefined,
        });
        onDeleted(state);
      }}
      onClose={onClose}
    >
      <Text size="sm">次のものを削除します。元に戻せません。</Text>
      <ul className="steps">
        <li>
          Worker <Code>{site.worker_name}</Code>（公開中のサイト）
        </li>
        <li>
          R2 バケット <Code>{site.r2_bucket}</Code>（画像）
        </li>
        <li>
          D1 データベース <Code>{site.d1_database_name}</Code>（記事・設定・受信した問い合わせ）
        </li>
        <li>予約用の Worker と GitHub Actions 用のトークン、問い合わせフォームのボット対策（Turnstile のウィジェット）</li>
      </ul>
      <Text size="sm">GitHub のリポジトリとトークンは残ります。不要なら GitHub で削除してください。</Text>
      <TextInput
        mt="sm"
        label={
          <>
            確認のため、サイト ID <Code>{site.id}</Code> を入力してください
          </>
        }
        value={typedId}
        spellCheck={false}
        autoComplete="off"
        onChange={(e) => setTypedId(e.target.value)}
      />
    </ConfirmDialog>
  );
}
