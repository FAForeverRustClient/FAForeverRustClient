import { lazy, Suspense, useEffect, useState } from "react";
import type { DesktopNotificationStyle, NotificationKind, NotificationPreferences, NotificationPreferencesPatch, ToastPosition } from "../../ipc/bindings";
import { native } from "../../ipc/native";
import { useAppStore } from "../../store/store";
import { useTranslation } from "../../i18n/useTranslation";
import { SettingRow, SettingsSwitch, useSettingsIndexEntry } from "./SettingControls";
import { NumberInput } from "../../design-system/NumberInput";
import { deliveryFor } from "../notifications/notificationDelivery";

const NotificationTestDialog = lazy(() => import("../notifications/NotificationTestDialog").then((module) => ({ default: module.NotificationTestDialog })));

type Update = (patch: NotificationPreferencesPatch) => void;

const CHANNELS = ["sound", "popup", "desktop"] as const;
const POSITIONS: ToastPosition[] = ["bottomRight", "bottomLeft", "topRight", "topLeft"];

const usePreferences = () => useAppStore((state) => state.state.settings.notifications);
const desktopOff = (preferences: NotificationPreferences) => !preferences.enabled || !preferences.desktop;

/**
 * Windows names a display `\\.\DISPLAY2`; the settings show "Display 2". A
 * name in any other shape (Linux, or a future runtime) is shown as it is.
 */
function displayName(name: string, numbered: (number: string) => string): string {
  const number = /DISPLAY(\d+)$/i.exec(name)?.[1];
  return number ? numbered(number) : name;
}

/** Popup or system notification, its test button, and where the popup goes. */
export function DesktopNotificationSettings({ update }: { update: Update }) {
  const { t } = useTranslation();
  const preferences = usePreferences();
  const [displays, setDisplays] = useState<{ name: string; primary: boolean }[]>([]);
  const [testOpen, setTestOpen] = useState(false);
  useEffect(() => { void native.notificationDisplays().then(setDisplays, () => setDisplays([])); }, []);
  const style = preferences.desktopStyle ?? "popup";
  const numbered = (number: string) => t("settings.notifications.displayNumber", { number });
  return <>
    <SettingRow label={t("settings.notifications.desktopStyle")} hint={t("settings.notifications.desktopStyleHint")}>
      <select className="settings-select" value={style} disabled={desktopOff(preferences)}
        aria-label={t("settings.notifications.desktopStyle")} onChange={(e) => update({ desktopStyle: e.target.value as DesktopNotificationStyle })}>
        <option value="popup">{t("settings.notifications.desktopStyle.popup")}</option>
        <option value="system">{t("settings.notifications.desktopStyle.system")}</option>
      </select>
      <button className="btn-ghost" type="button" onClick={() => setTestOpen(true)}>{t("notifications.test.open")}</button>
    </SettingRow>
    {testOpen && <Suspense fallback={null}><NotificationTestDialog onClose={() => setTestOpen(false)} /></Suspense>}
    {style === "popup" && <>
      <SettingRow label={t("settings.notifications.desktopMonitor")}>
        <select className="settings-select" aria-label={t("settings.notifications.desktopMonitor")}
          disabled={desktopOff(preferences)} value={preferences.desktopMonitor ?? ""}
          onChange={(e) => update({ desktopMonitor: e.target.value || null })}>
          <option value="">{t("settings.notifications.primaryMonitor")}</option>
          {preferences.desktopMonitor && !displays.some((d) => d.name === preferences.desktopMonitor)
            && <option value={preferences.desktopMonitor}>{displayName(preferences.desktopMonitor, numbered)}</option>}
          {displays.map((display) => <option key={display.name} value={display.name}>
            {displayName(display.name, numbered)}{display.primary ? ` (${t("settings.notifications.primaryMonitor")})` : ""}
          </option>)}
        </select>
      </SettingRow>
      <SettingRow label={t("settings.notifications.desktopPosition")}>
        <select className="settings-select" aria-label={t("settings.notifications.desktopPosition")}
          disabled={desktopOff(preferences)} value={preferences.desktopPosition ?? "bottomRight"}
          onChange={(e) => update({ desktopPosition: e.target.value as ToastPosition })}>
          {POSITIONS.map((position) => <option key={position} value={position}>{t(`settings.notifications.toastPosition.${position}`)}</option>)}
        </select>
      </SettingRow>
    </>}
  </>;
}

/** How long a card stays, in the client and on the desktop alike. */
export function ToastDurationSetting({ update }: { update: Update }) {
  const { t } = useTranslation();
  const preferences = usePreferences();
  return <SettingRow label={t("settings.notifications.duration")} hint={t("settings.notifications.durationHint")}>
    <NumberInput className="number-input" value={preferences.toastDurationSeconds ?? 5} min={2} max={60} disabled={!preferences.enabled}
      aria-label={t("settings.notifications.duration")} onChange={(seconds) => update({ toastDurationSeconds: Math.min(60, Math.max(2, Math.round(seconds))) })} />
  </SettingRow>;
}

/** Narrows the mention alert to `@name`; sits under the mention row it narrows. */
export function MentionAtSetting({ update }: { update: Update }) {
  const { t } = useTranslation();
  const preferences = usePreferences();
  return <SettingRow label={t("settings.notifications.requireAt")} hint={t("settings.notifications.requireAtHint")}>
    <SettingsSwitch checked={preferences.mentionsRequireAt ?? false} disabled={!preferences.enabled || !preferences.mentions}
      label={t("settings.notifications.requireAt")} onChange={(mentionsRequireAt) => update({ mentionsRequireAt })} />
  </SettingRow>;
}

export function EventChannels({ kind, label, enabled, update }: {
  kind: NotificationKind; label: string; enabled: boolean; update: Update;
}) {
  const { t } = useTranslation();
  const preferences = usePreferences();
  const effective = deliveryFor(kind, preferences);
  useSettingsIndexEntry(...CHANNELS.map(channel => t(`settings.notifications.delivery.${channel}`)));
  const reason = t(preferences.enabled && !enabled ? "settings.notifications.enableEvent" : "settings.category.inactive");
  const anyGlobalOff = !preferences.enabled || !preferences.sound || !preferences.popup || !preferences.desktop;
  return (
    <div className="settings-event-channels">
      {CHANNELS.map(channel => {
        const name = t(`settings.notifications.delivery.${channel}`);
        const globalOff = !preferences.enabled || !preferences[channel];
        const available = enabled && !globalOff;
        return <span key={channel} className={available ? undefined : "muted"} title={available ? undefined : reason}>
          {name}
          <SettingsSwitch disabled={!available} checked={available && effective[channel]}
            label={!available ? `${label}: ${name} (${reason})` : `${label}: ${name}`}
            onChange={checked => update({ delivery: { events: { [kind]: { [channel]: checked } } } })} />
        </span>;
      })}
      {(anyGlobalOff || !enabled) && <span className="muted settings-channel-note">{reason}</span>}
      {preferences.delivery?.[kind] && <button type="button" className="btn-ghost"
        onClick={() => update({ delivery: { events: { [kind]: null } } })}>
        {t("settings.notifications.inherit")}
      </button>}
    </div>
  );
}
