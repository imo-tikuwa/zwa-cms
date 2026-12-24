import { ArrowLeftRight, ArrowRight } from "lucide-react";
import { Text } from "@mantine/core";

/**
 * How a connection gets from this app to an external tool, and what runs
 * afterwards. Shown in "外部ツール連携" before the first connection and
 * from its help button.
 */
export function ConnectionFlow() {
  return (
    <div className="flow">
      <div className="flow-section">
        <Text size="sm" fw={600}>
          最初の準備
        </Text>
        <div className="flow-row">
          <Step n={1} place="外部ツールの環境" command="zwa config request">
            鍵と確認コードを出します
          </Step>
          <ArrowRight className="flow-arrow" size={18} aria-hidden />
          <Step n={2} place="このアプリ" accent>
            鍵を貼って「接続を作る」を押します
          </Step>
          <ArrowRight className="flow-arrow" size={18} aria-hidden />
          <Step n={3} place="外部ツールの環境" command="zwa config import">
            アプリが出した文字列を取り込みます
          </Step>
        </div>
        <Text size="xs" c="dimmed">
          文字列は外部ツールの環境の鍵で暗号化されているので、チャットで送ってかまいません。
        </Text>
      </div>
      <div className="flow-section">
        <Text size="sm" fw={600}>
          その後
        </Text>
        <div className="flow-row">
          <div className="flow-box">
            <Text size="xs" c="dimmed">
              外部ツールの環境
            </Text>
            <code className="flow-command">zwa serve</code>
            <Text size="sm">API で記事を書き、公開します</Text>
          </div>
          <ArrowLeftRight className="flow-arrow" size={18} aria-hidden />
          <div className="flow-box">
            <Text size="xs" c="dimmed">
              Cloudflare と GitHub
            </Text>
            <Text size="sm">サイトのデータ、テーマ、公開先</Text>
          </div>
        </div>
        <Text size="xs" c="dimmed">
          最初の準備以降は、このアプリは起動していなくてかまいません。
        </Text>
      </div>
    </div>
  );
}

function Step({
  n,
  place,
  command,
  accent,
  children,
}: {
  n: number;
  place: string;
  command?: string;
  accent?: boolean;
  children: React.ReactNode;
}) {
  return (
    <div className={`flow-box${accent ? " is-accent" : ""}`}>
      <Text size="xs" c="dimmed">
        <span className="flow-number">{n}</span>
        {place}
      </Text>
      {command && <code className="flow-command">{command}</code>}
      <Text size="sm">{children}</Text>
    </div>
  );
}
