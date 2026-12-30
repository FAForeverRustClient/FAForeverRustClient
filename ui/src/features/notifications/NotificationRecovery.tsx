import type { ClientNotification } from "../../ipc/bindings";
import { native } from "../../ipc/native";
import { ipc } from "../../ipc/client";
import { useClipboardCopy } from "../../shared/hooks/useClipboardCopy";
import { notificationBody, notificationTitle } from "./notificationText";
import { t } from "../../i18n";

export function NotificationRecovery({ item, onPreview }: { item: ClientNotification; onPreview?: () => void }) {
  const [copied, copy] = useClipboardCopy([...new Set([notificationTitle(item), notificationBody(item), item.body])].join("\n"));
  const logs = item.action?.type === "openGameLog" ? "game" : "client";
  return <div className="notification-recovery">
    <button className="btn-ghost" type="button" onClick={() => onPreview ? onPreview() : ipc.run(native.openLogFolder(logs))}>{t("notifications.openLogs")}</button>
    <button className="btn-ghost" type="button" onClick={() => onPreview ? onPreview() : ipc.run(copy())}>{copied ? t("notifications.copiedDetails") : t("notifications.copyDetails")}</button>
  </div>;
}
