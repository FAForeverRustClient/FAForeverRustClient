// Which saved lobby preset the game starts with: its options, mods and unit
// restrictions, on the map picked in the dialog. The presets are the ones of the
// game's own lobby, where they are made and changed; the client keeps the list
// and hands the picked one over once the lobby is open. A preset can be copied as
// text and taken over from one, so all games of a tournament start the same.

import { useEffect, useState } from "react";
import { Icon } from "../../../design-system/Icon";
import { Select } from "../../../design-system/Select";
import { useTranslation } from "../../../i18n/useTranslation";
import { ipc } from "../../../ipc/client";
import { useAppStore } from "../../../store/store";
import { LobbyPresetImportModal } from "./LobbyPresetImportModal";
import { lobbyPresetText } from "./lobbyPresetText";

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
  const [importing, setImporting] = useState(false);
  const [copied, setCopied] = useState(false);
  const picked = presets.find((preset) => preset.name === value);
  const copyLabel = t(copied ? "lobby.host.lobbyPresetCopied" : "lobby.host.copyLobbyPreset");
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);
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
      {picked && (
        <button
          type="button"
          className="host-map-fullname-copy"
          aria-label={copyLabel}
          title={copyLabel}
          onClick={() =>
            ipc.run(navigator.clipboard.writeText(lobbyPresetText(picked)).then(() => setCopied(true)))
          }
        >
          <Icon name={copied ? "check" : "copy"} size={13} />
        </button>
      )}
      <button
        type="button"
        className="host-map-fullname-copy"
        aria-label={t("lobby.host.importLobbyPreset")}
        title={t("lobby.host.importLobbyPreset")}
        onClick={() => setImporting(true)}
      >
        <Icon name="download" size={13} />
      </button>
      {importing && (
        <LobbyPresetImportModal
          presets={presets}
          onCancel={() => setImporting(false)}
          onImport={(preset) => {
            ipc.send({ kind: "Settings", command: { type: "saveLobbyPreset", payload: { preset } } });
            onChange(preset.name);
            setImporting(false);
          }}
        />
      )}
    </div>
  );
}
