import { useEffect, useState } from "react";
import type { ClientUpdateState, UpdatePreferencesPatch } from "../../ipc/bindings";
import { native } from "../../ipc/native";
import { ipc } from "../../ipc/client";
import { Button } from "../../design-system/Button";
import { useAppStore } from "../../store/store";
import { isUpdateBusy } from "../../store/reducers/clientUpdate";
import { formatSize } from "../../shared/format/installerSize";
import { SettingRow, SettingsGroup, SettingsSwitch } from "./SettingControls";
import { hourCycleOptions } from "../../shared/format/clock";
import { clientIntlTag } from "../../shared/format/dates";
import { plainError } from "../../shared/plainError";
import "../updates/updates.css";
import { t } from "../../i18n";
import { useTranslation } from "../../i18n/useTranslation";

const save = (patch: UpdatePreferencesPatch) =>
  ipc.send({
    kind: "Settings",
    command: { type: "patchUpdates", payload: { patch } },
  });

const checkNow = () => ipc.send({ kind: "ClientUpdate", command: { type: "check" } });

export function UpdatesSettingsSection() {
  const { t } = useTranslation();
  const preferences = useAppStore((s) => s.state.settings.updates);
  const update = useAppStore((s) => s.state.clientUpdate);
  const size = update.release && formatSize(update.release.sizeBytes);

  return (
    <SettingsGroup>
      <SettingRow label={t("settings.updates.checkUpdatesAt")}>
        <SettingsSwitch
          checked={preferences.automatic}
          onChange={(automatic) => void save({ automatic })}
          label={t("settings.updates.checkUpdatesAt")}
        />
      </SettingRow>
      <SettingRow label={t("settings.updates.backgroundDownload")}
        hint={t("settings.updates.backgroundDownloadHint")}
        detail={size ? t("updates.installerSize", { size }) : undefined}>
        <SettingsSwitch checked={preferences.backgroundDownload}
          onChange={(backgroundDownload) => save({ backgroundDownload })}
          label={t("settings.updates.backgroundDownload")} />
      </SettingRow>
      <SettingRow label={t("settings.updates.includePreReleases")}>
        <SettingsSwitch
          checked={preferences.preRelease}
          onChange={(preRelease) => void save({ preRelease })}
          label={t("settings.updates.includePreReleases")}
        />
      </SettingRow>
      <SettingRow label={t("settings.updates.showWhatsNew")}>
        <SettingsSwitch
          checked={preferences.showWhatsNew}
          onChange={(showWhatsNew) => void save({ showWhatsNew })}
          label={t("settings.updates.showWhatsNew")}
        />
      </SettingRow>
      <SettingRow
        label={t("settings.updates.updateStatus")}
        className="setting-row-update-status"
      >
        {/* The status first and the button at the row's edge, where every
            other row in Settings keeps its control. */}
        <div className="update-settings-status">
          <UpdateStatus update={update} />
          <Button onClick={() => void checkNow()} disabled={isUpdateBusy(update.status)}>
            {t("settings.updates.checkNow")}
          </Button>
        </div>
      </SettingRow>
      <NativeClientRow />
    </SettingsGroup>
  );
}

/** Over to the native client, where the installer brought both. */
function NativeClientRow() {
  const { t } = useTranslation();
  const [available, setAvailable] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  useEffect(() => {
    let active = true;
    native.clientChoice().then(
      (choice) => { if (active) setAvailable(choice.available); },
      () => undefined,
    );
    return () => { active = false; };
  }, []);
  if (!available) return null;
  return (
    <SettingRow label={t("settings.updates.client")} badge={<span className="setting-restart-badge">{t("settings.category.restart")}</span>} hint={t("settings.updates.clientHintClassic")} warning={failure}>
      <Button onClick={() => {
        setFailure(null);
        native.chooseClient("native").catch((reason) => setFailure(plainError(String(reason))));
      }}>
        {t("settings.updates.useNativeClient")}
      </Button>
    </SettingRow>
  );
}

/**
 * The status in two lines: what the check found, then the version running and
 * when we last found it out.
 *
 * The timestamp is the whole point of the second line. Two checks in a row
 * settle on the same status, so the line said exactly the same thing after
 * the second click as after the first, and "Check now" read as a button that
 * does nothing. The timestamp changes every time, which is the visible answer
 * to "did that do anything". Split from the status because one long sentence
 * beside the button wrapped wherever the window put its edge.
 */
function UpdateStatus({ update }: { update: ClientUpdateState }) {
  const { headline, tone } = describeStatus(update);
  const running = update.currentVersion
    ? t("settings.updates.running", { version: update.currentVersion })
    : t("settings.updates.versionUnknown");
  const checked = formatChecked(update.lastChecked);
  return (
    <span className="update-settings-text">
      <span
        className={`update-settings-headline${tone ? ` is-${tone}` : ""}`}
        // A failure's own words on hover, for a bug report; the line says
        // them plainly.
        title={update.status.type === "failed" ? update.status.payload.reason : undefined}
      >
        {headline}
      </span>
      <span className="update-settings-meta">
        {checked ? `${running} · ${t("settings.updates.lastChecked", { time: checked })}` : running}
      </span>
    </span>
  );
}

function describeStatus(update: ClientUpdateState): { headline: string; tone: "ok" | "warn" | "error" | null } {
  switch (update.status.type) {
    case "idle":
      return { headline: t("settings.updates.notCheckedYet"), tone: null };
    case "checking":
      return { headline: t("settings.updates.checking"), tone: null };
    case "upToDate":
      return { headline: t("settings.updates.upToDate"), tone: "ok" };
    case "available":
    case "downloading":
    case "ready":
    case "installing":
      return {
        headline: t("settings.updates.newerAvailable", {
          version: update.release?.version ?? t("settings.updates.aNewerVersion"),
        }),
        tone: "warn",
      };
    case "failed":
      // Shown here even when the banner stays hidden: a background check that
      // keeps failing should be discoverable somewhere rather than nowhere.
      return { headline: plainError(update.status.payload.reason), tone: "error" };
  }
}

/** Empty when nothing has been checked, or when the stamp is unreadable. */
function formatChecked(timestamp: string | undefined): string {
  if (!timestamp) return "";
  const at = new Date(timestamp);
  if (Number.isNaN(at.getTime())) return "";
  // The client's language, never the operating system's, and the player's
  // 24- or 12-hour clock like every other time of day the client prints (#425).
  return new Intl.DateTimeFormat(clientIntlTag(), {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    ...hourCycleOptions(),
  }).format(at);
}
