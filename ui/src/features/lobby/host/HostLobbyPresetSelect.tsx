// Which saved lobby preset the game starts with: its options, mods and unit
// restrictions, on the map picked in the dialog. The presets are the ones of the
// game's own lobby, where they are made and changed; the client keeps the list
// and hands the picked one over once the lobby is open.

import { Select } from "../../../design-system/Select";
import { useTranslation } from "../../../i18n/useTranslation";
import { useAppStore } from "../../../store/store";

interface Props {
  /** The picked preset's name, or empty for none. */
  value: string;
  onChange: (name: string) => void;
}

export function HostLobbyPresetSelect({ value, onChange }: Props) {
  const { t } = useTranslation();
  const presets = useAppStore((state) => state.state.settings.browsing.lobbyPresets);
  // A game on Go has no line to this client, so its lobby would never hear.
  const unreachable = useAppStore((state) => state.state.settings.connectivity.adapter === "go");
  const hint = unreachable
    ? t("lobby.host.lobbyPresetGo")
    : presets.length === 0
      ? t("lobby.host.lobbyPresetEmpty")
      : t("lobby.host.lobbyPresetHint");

  return (
    <div className="host-option-item" title={hint}>
      <Select
        className="host-lobby-preset"
        label={t("lobby.host.lobbyPreset")}
        value={unreachable ? "" : value}
        disabled={unreachable || presets.length === 0}
        options={[
          { value: "", label: t("lobby.host.noLobbyPreset") },
          ...presets.map((preset) => ({ value: preset.name, label: preset.name })),
        ]}
        onChange={onChange}
      />
    </div>
  );
}
