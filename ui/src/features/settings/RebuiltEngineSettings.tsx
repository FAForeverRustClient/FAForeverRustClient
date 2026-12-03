import { useEffect } from "react";
import type {
  EngineKind,
  RebuiltEngineArch,
  RebuiltEngineChannel,
} from "../../ipc/bindings";
import { ipc } from "../../ipc/client";
import { native } from "../../ipc/native";
import { Button } from "../../design-system/Button";
import { useAppStore } from "../../store/store";
import { useTranslation } from "../../i18n/useTranslation";
import { runsOnWindows } from "../../shared/platform";
import { SettingRow } from "./SettingControls";

export function RebuiltEngineSettings() {
  const { t } = useTranslation();
  const preferences = useAppStore((state) => state.state.settings.game);
  const rebuilt = useAppStore((state) => state.state.rebuiltEngine);

  const engineKind: EngineKind = preferences.engineKind ?? "classic";
  const arch: RebuiltEngineArch = preferences.rebuiltEngineArch ?? "x64";
  const channel: RebuiltEngineChannel = preferences.rebuiltEngineChannel ?? "release";

  useEffect(() => {
    void ipc.send({ kind: "RebuiltEngine", command: { type: "refreshInstalled" } });
  }, []);

  const disableRebuilt = () =>
    ipc.send({
      kind: "Settings",
      command: { type: "patchGame", payload: { patch: { engineKind: "classic" } } },
    });

  const enableRebuilt = (
    nextArch: RebuiltEngineArch,
    nextChannel: RebuiltEngineChannel,
  ) =>
    ipc.send({
      kind: "RebuiltEngine",
      command: { type: "enable", payload: { arch: nextArch, channel: nextChannel } },
    });

  const busy =
    rebuilt.status.type === "checking" ||
    rebuilt.status.type === "downloading" ||
    rebuilt.status.type === "extracting";

  const statusText = (() => {
    switch (rebuilt.status.type) {
      case "checking":
        return t("settings.game.rebuiltEngine.statusChecking");
      case "downloading": {
        const { downloadedBytes, totalBytes } = rebuilt.status.payload;
        if (totalBytes && totalBytes > 0) {
          const pct = Math.min(100, Math.round((downloadedBytes / totalBytes) * 100));
          return t("settings.game.rebuiltEngine.statusDownloadingPct", { pct });
        }
        return t("settings.game.rebuiltEngine.statusDownloading");
      }
      case "extracting":
        return t("settings.game.rebuiltEngine.statusExtracting");
      case "error":
        return t("settings.game.rebuiltEngine.statusError", {
          message: rebuilt.status.payload.message,
        });
      case "ready":
      case "idle":
        if (rebuilt.installed) {
          return rebuilt.latestTag && rebuilt.latestTag !== rebuilt.installed.tag
            ? t("settings.game.rebuiltEngine.statusUpdateAvailable", {
                installed: rebuilt.installed.tag,
                latest: rebuilt.latestTag,
              })
            : t("settings.game.rebuiltEngine.statusInstalled", {
                tag: rebuilt.installed.tag,
              });
        }
        return rebuilt.latestTag
          ? t("settings.game.rebuiltEngine.statusAvailable", { tag: rebuilt.latestTag })
          : t("settings.game.rebuiltEngine.statusNotInstalled");
    }
  })();

  const showStatusRow = engineKind === "rebuilt" || busy || rebuilt.status.type === "error";

  return (
    <>
      <SettingRow
        label={t("settings.game.engineKind")}
        hint={t("settings.game.engineKindHint")}
      >
        <select
          className="settings-select"
          aria-label={t("settings.game.engineKind")}
          disabled={busy}
          value={engineKind}
          onChange={(event) => {
            const next = event.target.value as EngineKind;
            if (next === "rebuilt") {
              void enableRebuilt(arch, channel);
            } else {
              void disableRebuilt();
            }
          }}
        >
          <option value="classic">{t("settings.game.engineKindClassic")}</option>
          <option value="rebuilt">{t("settings.game.engineKindRebuilt")}</option>
        </select>
      </SettingRow>

      {engineKind === "rebuilt" && (
        <>
          {runsOnWindows() ? (
            <SettingRow
              label={t("settings.game.rebuiltEngine.arch")}
              hint={t("settings.game.rebuiltEngine.archHint")}
            >
              <select
                className="settings-select"
                aria-label={t("settings.game.rebuiltEngine.arch")}
                disabled={busy}
                value={arch === "linuxX64" ? "x64" : arch}
                onChange={(event) =>
                  void enableRebuilt(event.target.value as RebuiltEngineArch, channel)
                }
              >
                <option value="x64">x64 (64-bit)</option>
                <option value="x86">x86 (32-bit)</option>
              </select>
            </SettingRow>
          ) : (
            <div className="setting-block">
              <span className="muted">{t("settings.game.rebuiltEngine.linuxNotice")}</span>
            </div>
          )}

          <SettingRow
            label={t("settings.game.rebuiltEngine.channel")}
            hint={t("settings.game.rebuiltEngine.channelHint")}
          >
            <select
              className="settings-select"
              aria-label={t("settings.game.rebuiltEngine.channel")}
              disabled={busy}
              value={channel}
              onChange={(event) =>
                void enableRebuilt(arch, event.target.value as RebuiltEngineChannel)
              }
            >
              <option value="release">{t("settings.game.rebuiltEngine.channelRelease")}</option>
              <option value="nightly">{t("settings.game.rebuiltEngine.channelNightly")}</option>
            </select>
          </SettingRow>
        </>
      )}

      {showStatusRow && (
        <SettingRow label={t("settings.game.rebuiltEngine.versionLabel")} hint={statusText}>
          <div style={{ display: "flex", gap: "0.5rem", flexWrap: "wrap" }}>
            {busy ? (
              <Button
                variant="ghost"
                onClick={() =>
                  void ipc.send({
                    kind: "RebuiltEngine",
                    command: { type: "cancel" },
                  })
                }
              >
                {t("settings.game.rebuiltEngine.cancel")}
              </Button>
            ) : (
              engineKind === "rebuilt" && (
                <>
                  <Button
                    variant="ghost"
                    onClick={() =>
                      void ipc.send({
                        kind: "RebuiltEngine",
                        command: { type: "checkForUpdates" },
                      })
                    }
                  >
                    {t("settings.game.rebuiltEngine.check")}
                  </Button>
                  <Button
                    variant="primary"
                    onClick={() =>
                      void ipc.send({
                        kind: "RebuiltEngine",
                        command: { type: "installOrUpdate" },
                      })
                    }
                  >
                    {t("settings.game.rebuiltEngine.install")}
                  </Button>
                  {rebuilt.canRollback && (
                    <Button
                      variant="ghost"
                      onClick={() =>
                        void ipc.send({
                          kind: "RebuiltEngine",
                          command: { type: "rollback" },
                        })
                      }
                    >
                      {t("settings.game.rebuiltEngine.rollback")}
                    </Button>
                  )}
                  <Button
                    variant="ghost"
                    onClick={() => void ipc.run(native.openRebuiltEngineFolder())}
                  >
                    {t("settings.game.rebuiltEngine.openFolder")}
                  </Button>
                </>
              )
            )}
          </div>
        </SettingRow>
      )}
    </>
  );
}
