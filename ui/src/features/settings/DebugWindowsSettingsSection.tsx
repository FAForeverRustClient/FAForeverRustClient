import type { DebugPreferencesPatch } from "../../ipc/bindings";
import { ipc } from "../../ipc/client";
import { useAppStore } from "../../store/store";
import { SettingRow, SettingsGroup, SettingsSwitch } from "./SettingControls";
import { useTranslation } from "../../i18n/useTranslation";

const save = (patch: DebugPreferencesPatch) =>
  ipc.send({
    kind: "Settings",
    command: { type: "patchDebug", payload: { patch } },
  });

function useDebugPreferences() {
  const preferences = useAppStore((state) => state.state.settings.debug);
  return {
    preferences,
    set: (patch: DebugPreferencesPatch) => void save(patch),
  };
}

/**
 * Debug windows for the ICE adapter and map generator, grouped together under
 * Diagnostics. All four are off by default so console windows stay suppressed
 * during normal play; changes take effect on the next launch.
 */
export function DebugWindowsSettingsSection() {
  const { t } = useTranslation();
  const { preferences, set } = useDebugPreferences();

  return (
    <SettingsGroup title={t("settings.section.debugWindows.title")}>
      <SettingRow
        label={t("settings.debug.iceAdapterDebugWindow")}
        hint={t("settings.debug.iceAdapterDebugWindowHint")}
      >
        <SettingsSwitch
          checked={preferences.iceAdapterDebugWindow}
          onChange={(iceAdapterDebugWindow) => set({ iceAdapterDebugWindow })}
          label={t("settings.debug.iceAdapterDebugWindow")}
        />
      </SettingRow>
      <SettingRow
        label={t("settings.debug.iceAdapterInfoWindow")}
        hint={t("settings.debug.iceAdapterInfoWindowHint")}
      >
        <SettingsSwitch
          checked={preferences.iceAdapterInfoWindow}
          onChange={(iceAdapterInfoWindow) => set({ iceAdapterInfoWindow })}
          label={t("settings.debug.iceAdapterInfoWindow")}
        />
      </SettingRow>
      <SettingRow
        label={t("settings.debug.iceAdapterConsoleWindow")}
        hint={t("settings.debug.iceAdapterConsoleWindowHint")}
      >
        <SettingsSwitch
          checked={preferences.iceAdapterConsoleWindow}
          onChange={(iceAdapterConsoleWindow) => set({ iceAdapterConsoleWindow })}
          label={t("settings.debug.iceAdapterConsoleWindow")}
        />
      </SettingRow>
      <SettingRow
        label={t("settings.debug.mapGeneratorWindow")}
        hint={t("settings.debug.mapGeneratorWindowHint")}
      >
        <SettingsSwitch
          checked={preferences.mapGeneratorWindow}
          onChange={(mapGeneratorWindow) => set({ mapGeneratorWindow })}
          label={t("settings.debug.mapGeneratorWindow")}
        />
      </SettingRow>
    </SettingsGroup>
  );
}
