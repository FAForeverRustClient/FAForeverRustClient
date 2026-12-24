// Takes over a lobby preset that someone shared as text.

import { useState } from "react";
import { Button } from "../../../design-system/Button";
import { Modal } from "../../../design-system/Modal";
import { useTranslation } from "../../../i18n/useTranslation";
import type { LobbyPreset } from "../../../ipc/bindings";
import { MAX_LOBBY_PRESETS, readLobbyPreset } from "./lobbyPresetText";

interface Props {
  presets: LobbyPreset[];
  onCancel: () => void;
  onImport: (preset: LobbyPreset) => void;
}

export function LobbyPresetImportModal({ presets, onCancel, onImport }: Props) {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  const preset = readLobbyPreset(text);
  const replaces = presets.some(
    (existing) => existing.name.toLocaleLowerCase() === preset?.name.toLocaleLowerCase(),
  );
  const full = !replaces && presets.length >= MAX_LOBBY_PRESETS;

  const status = !text.trim()
    ? ""
    : !preset
      ? t("lobby.host.lobbyPresetUnreadable")
      : full
        ? t("lobby.host.lobbyPresetFull", { count: MAX_LOBBY_PRESETS })
        : replaces
          ? t("lobby.preset.willOverwrite", { name: preset.name })
          : preset.name;

  return (
    <Modal className="lobby-preset-import" onClose={onCancel} ariaLabel={t("lobby.host.importLobbyPreset")}>
      <div className="play-dialog-head">
        <div>
          <h2>{t("lobby.host.importLobbyPreset")}</h2>
          <p>{t("lobby.host.importLobbyPresetHint")}</p>
        </div>
      </div>
      <textarea
        className="lobby-preset-text"
        aria-label={t("lobby.host.lobbyPresetText")}
        value={text}
        rows={6}
        autoFocus
        spellCheck={false}
        onChange={(event) => setText(event.target.value)}
      />
      <div className="preset-dialog-footer">
        <span className="preset-footer-hint" role="status">
          {status}
        </span>
        <div className="preset-footer-actions">
          <Button onClick={onCancel}>{t("common.cancel")}</Button>
          <Button variant="primary" disabled={!preset || full} onClick={() => preset && onImport(preset)}>
            {t("lobby.host.importLobbyPresetAction")}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
