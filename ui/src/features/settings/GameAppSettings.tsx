// Settings → the engine app, Android's answer to the desktop's game paths.
//
// The game on Android is an engine app, a port of the game the player
// downloads and installs themselves. The client cannot vouch for one, so it
// never picks one: the player chooses from the apps installed on the device,
// after reading that they use it at their own risk, and the client remembers
// the app with its signing certificate (GameAppPlugin.kt). An app of that
// name signed by anyone else later is not started until it is chosen again.

import { useState } from "react";
import { Button } from "../../design-system/Button";
import { native } from "../../ipc/native";
import { useTranslation } from "../../i18n/useTranslation";
import {
  announceGameAppStatus,
  gameAppStateKey,
  useGameAppStatus,
} from "../../shared/gameApp";
import { GameAppPicker } from "../../shared/components/GameAppPicker";
import { SettingHint } from "./SettingControls";

export function GameAppSettings() {
  const { t } = useTranslation();
  const status = useGameAppStatus();
  const [picking, setPicking] = useState(false);
  const state = status?.state;
  const chosen = !!status && status.state !== "notChosen";
  // Offline games still start in an app without the replay contract: a
  // warning, not a failure.
  const tone =
    state === "ready"
      ? "ok"
      : state === undefined || state === "notChosen"
        ? "unset"
        : state === "noContract" || state === "refusesClient"
          ? "pending"
          : "missing";
  const label =
    status === undefined
      ? t("gameApp.checking")
      : status === null
        ? t("gameApp.unknown")
        : t(gameAppStateKey(status.state));
  const forget = () => {
    native.forgetGameApp().then(announceGameAppStatus, () => undefined);
  };
  return (
    <div className="settings-path-row">
      <div className="settings-path-info">
        <span className="settings-path-label">
          {t("gameApp.title")}
          {!chosen && <SettingHint label={t("gameApp.title")} hint={t("gameApp.installHint")} />}
        </span>
        {chosen && (
          <span className="settings-path-value">
            {t("gameApp.chosen", { app: status.label || status.packageName, package: status.packageName })}
          </span>
        )}
        {status?.versionName && (
          <span className="settings-path-value">
            {t("gameApp.version", { version: status.versionName })}
          </span>
        )}
        {status?.gameVersions != null && (
          <span className="settings-path-value">
            {status.gameVersions.length === 0
              ? t("gameApp.noVersions")
              : t("gameApp.versions", { versions: status.gameVersions.join(", ") })}
          </span>
        )}
        <span className={`settings-path-status is-${tone}`}>{label}</span>
      </div>
      <div className="settings-path-actions">
        <Button onClick={() => setPicking(true)}>
          {t(chosen ? "gameApp.change" : "gameApp.choose")}
        </Button>
        {chosen && <Button onClick={forget}>{t("gameApp.forget")}</Button>}
      </div>
      {picking && <GameAppPicker onClose={() => setPicking(false)} />}
    </div>
  );
}
