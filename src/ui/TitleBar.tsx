import { useEffect, useState } from "react";
import { ActionIcon, Button } from "@mantine/core";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { updateCheck, type UpdateInfo } from "../lib/app";
import { ArrowUpCircle, Settings } from "lucide-react";
import appIcon from "../../src-tauri/icons/64x64.png";
import { ThemeMenu } from "./ThemeMenu";
import { WindowControls } from "./WindowControls";

/** Draggable title bar that replaces the OS one. */
export function TitleBar({ subtitle, onOpenSettings }: { subtitle?: string; onOpenSettings?: () => void }) {
  const version = useAppVersion();
  const update = useUpdate();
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
