import { useEffect, useState } from "react";
import { ActionIcon, Button } from "@mantine/core";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { updateCheck, type UpdateInfo } from "../lib/app";
import { apiConnections, firstExpiry, formatDate, WARN_DAYS } from "../lib/apiConnection";
import { ArrowUpCircle, KeyRound, Settings } from "lucide-react";
import appIcon from "../../src-tauri/icons/64x64.png";
import { ThemeMenu } from "./ThemeMenu";
import { WindowControls } from "./WindowControls";

/** Draggable title bar that replaces the OS one. */
export function TitleBar({
  subtitle,
  onOpenSettings,
  onOpenConnections,
  recheck,
}: {
  subtitle?: string;
  onOpenSettings?: () => void;
  /** Opens the app settings' external tool connections. */
  onOpenConnections?: () => void;
  /** Read the connections again when this changes (e.g. after the settings were open). */
  recheck?: string;
}) {
  const version = useAppVersion();
  const update = useUpdate();
  const expiry = useTokenExpiry(recheck);
  return (
    <header className="titlebar" data-tauri-drag-region>
      <img src={appIcon} alt="" className="titlebar-icon" data-tauri-drag-region />
      <span className="titlebar-title" data-tauri-drag-region>
        ZWA CMS
        {version && <span className="titlebar-version"> v{version}</span>}
        {subtitle && <span className="titlebar-subtitle"> — {subtitle}</span>}
      </span>
      {update && (
        <Button
          size="compact-xs"
          variant="light"
          className="titlebar-update"
          leftSection={<ArrowUpCircle size={14} />}
          title="ダウンロードのページを開きます"
          onClick={() => void openUrl(update.url)}
        >
          v{update.version} が出ています
        </Button>
      )}
      {expiry && onOpenConnections && (
        <Button
          size="compact-xs"
          variant="light"
          color={expiry.expired ? "red" : "orange"}
          className="titlebar-update"
          leftSection={<KeyRound size={14} />}
          title={`外部ツール連携の GitHub のトークンの期限は ${formatDate(expiry.date)} です。「作り直す」で新しいトークンを登録してください`}
          onClick={onOpenConnections}
        >
          {expiry.expired ? "GitHub のトークンの期限が切れています" : "GitHub のトークンの期限が近づいています"}
        </Button>
      )}
      <span className="titlebar-actions">
        {onOpenSettings && (
          <ActionIcon variant="subtle" color="gray" size="lg" title="アプリの設定" aria-label="アプリの設定" onClick={onOpenSettings}>
            <Settings size={16} />
          </ActionIcon>
        )}
        <ThemeMenu />
      </span>
      <WindowControls />
    </header>
  );
}

/** The app's version (tauri.conf.json), read once. */
let cachedVersion: string | null = null;
function useAppVersion() {
  const [version, setVersion] = useState(cachedVersion);
  useEffect(() => {
    if (cachedVersion) return;
    getVersion()
      .then((v) => {
        cachedVersion = v;
        setVersion(v);
      })
      .catch(() => {});
  }, []);
  return version;
}

/** The earliest GitHub token expiry of this PC's external tool connections, when it is near or past. */
function useTokenExpiry(recheck?: string) {
  const [expiry, setExpiry] = useState<{ date: Date; expired: boolean } | null>(null);
  useEffect(() => {
    let alive = true;
    apiConnections()
      .then((list) => {
        const dates = list.map(firstExpiry).filter((d): d is Date => d !== null);
        const first = dates.sort((a, b) => a.getTime() - b.getTime())[0];
        const near = first && first.getTime() - Date.now() < WARN_DAYS * 86400_000;
        if (alive) setExpiry(near ? { date: first, expired: first.getTime() <= Date.now() } : null);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [recheck]);
  return expiry;
}

/** A newer version on GitHub, asked once per launch. */
let updatePromise: Promise<UpdateInfo | null> | null = null;
function useUpdate() {
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  useEffect(() => {
    updatePromise ??= updateCheck().catch(() => null);
    let alive = true;
    void updatePromise.then((u) => alive && setUpdate(u));
    return () => {
      alive = false;
    };
  }, []);
  return update;
}
