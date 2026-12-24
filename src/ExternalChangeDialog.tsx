import { Button, Group, Modal, Stack, Text } from "@mantine/core";
import { RefreshCw } from "lucide-react";
import { ExternalChange } from "./lib/externalChange";

/**
 * Shown when an external tool (`zwa serve`) changed or is publishing the
 * open site. It cannot be dismissed: what the app shows may be out of date,
 * so the only way on is to read everything again.
 */
export function ExternalChangeDialog({
  change,
  publishing,
  unsaved,
  onReload,
}: {
  change: ExternalChange | null;
  publishing: boolean;
  unsaved: boolean;
  onReload: () => void;
}) {
  return (
    <Modal
      opened
      onClose={() => {}}
      withCloseButton={false}
      closeOnClickOutside={false}
      closeOnEscape={false}
      centered
      title={<Text fw={600}>{publishing ? "外部ツールがサイトを公開しています" : "外部ツールがサイトを変更しました"}</Text>}
    >
      <Stack gap="md">
        {publishing ? (
          <Text size="sm">公開が終わるまでお待ちください。終わったら、最新の内容を読み込み直せます。</Text>
        ) : (
          change && (
            <Text size="sm">
              {`「${change.connection}」の接続から、${formatTime(change.at)} に「${change.action}」がありました。最新の内容を読み込み直してから操作してください。`}
            </Text>
          )
        )}
        {unsaved && (
          <Text size="sm" c="dimmed">
            保存していない変更は失われます。残したい部分は、コピーしてから読み込み直してください。
          </Text>
        )}
        <Group justify="flex-end">
          <Button variant="filled" leftSection={<RefreshCw size={14} />} disabled={publishing} onClick={onReload} data-autofocus>
            読み込み直す
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}

/** "12:34", or "12/23 12:34" when not today. */
function formatTime(at: string) {
  const d = new Date(at);
  if (Number.isNaN(d.getTime())) return at;
  const time = d.toLocaleTimeString("ja-JP", { hour: "2-digit", minute: "2-digit" });
  return d.toDateString() === new Date().toDateString() ? time : `${d.getMonth() + 1}/${d.getDate()} ${time}`;
}
