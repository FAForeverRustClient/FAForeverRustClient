// Settings → the engine app, Android's answer to the desktop's game paths.
//
// The game on Android is an engine app, a port of the game the player
// downloads and installs themselves. The client cannot vouch for one, so it
// never picks one: the player chooses from the apps installed on the device,
// after reading that they use it at their own risk, and the client remembers
// the app with its signing certificate (GameAppPlugin.kt). An app of that
// name signed by anyone else later is not started until it is chosen again.

import { useEffect, useState } from "react";
import { Button } from "../../design-system/Button";
import { Modal } from "../../design-system/Modal";
import { StatusNotice } from "../../design-system/StatusNotice";
import { native, type GameAppCandidate } from "../../ipc/native";
import { useTranslation } from "../../i18n/useTranslation";
import {
  announceGameAppStatus,
  gameAppStateKey,
  useGameAppStatus,
} from "../../shared/gameApp";
import { plainError } from "../../shared/plainError";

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
        <span className="settings-path-label">{t("gameApp.title")}</span>
        <span className="settings-path-value">
          {chosen
            ? t("gameApp.chosen", {
                app: status.label || status.packageName,
                package: status.packageName,
              })
            : t("gameApp.installHint")}
        </span>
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

/**
 * Offer scfa-re by default. A player with a differently packaged fork can
 * still look for it under Show all apps.
 *
 * Also opened from the signed-out screen (#857), where Settings cannot be
 * reached: offline games need the engine app before any sign-in.
 */
export function GameAppPicker({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  // `undefined` while listing, `null` when the list failed.
  const [apps, setApps] = useState<GameAppCandidate[] | null | undefined>(undefined);
  const [showAll, setShowAll] = useState(false);
  const [picked, setPicked] = useState<GameAppCandidate | null>(null);
  const [accepted, setAccepted] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    native.gameAppCandidates().then(
      (found) => {
        if (alive) setApps(found);
      },
      () => {
        if (alive) setApps(null);
      },
    );
    return () => {
      alive = false;
    };
  }, []);

  const known = apps?.filter((app) => app.known) ?? [];
  const shown = showAll ? (apps ?? []) : known;

  const pick = (app: GameAppCandidate) => {
    setPicked(app);
    setAccepted(false);
    setError(null);
  };
  const use = () => {
    if (!picked || !accepted) return;
    native.chooseGameApp(picked.packageName).then(
      (status) => {
        announceGameAppStatus(status);
        onClose();
      },
      (reason: unknown) => setError(plainError(String(reason))),
    );
  };

  return (
    <Modal className="confirm-modal" onClose={onClose} ariaLabel={t("gameApp.pickTitle")}>
      <div className="confirm-dialog-content engine-app-picker">
        <h2>{t("gameApp.pickTitle")}</h2>
        {picked === null ? (
          <>
            <p>{t("gameApp.pickHint")}</p>
            {apps === undefined && <p>{t("gameApp.checking")}</p>}
            {apps === null && <StatusNotice tone="error">{t("gameApp.loadFailed")}</StatusNotice>}
            {apps && shown.length === 0 && <p>{t("gameApp.noApps")}</p>}
            {shown.length > 0 && (
              <ul className="engine-app-list">
                {shown.map((app) => (
                  <li key={app.packageName}>
                    <button type="button" className="engine-app-option" onClick={() => pick(app)}>
                      <span className="engine-app-name">{app.label || app.packageName}</span>
                      <span className="engine-app-package">
                        {app.versionName ? `${app.packageName} ${app.versionName}` : app.packageName}
                      </span>
                      {(app.known || app.contract) && (
                        <span className="engine-app-tags">
                          {app.known && <span className="engine-app-tag">{t("gameApp.known")}</span>}
                          {app.contract && (
                            <span className="engine-app-tag">{t("gameApp.takesReplays")}</span>
                          )}
                        </span>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
            )}
            {apps && known.length < apps.length && (
              <label className="engine-app-check">
                <input
                  type="checkbox"
                  checked={showAll}
                  onChange={(event) => setShowAll(event.target.checked)}
                />
                {t("gameApp.showAll")}
              </label>
            )}
            <div className="confirm-dialog-actions">
              <Button onClick={onClose}>{t("common.cancel")}</Button>
            </div>
          </>
        ) : (
          <>
            <p>
              <strong>{picked.label || picked.packageName}</strong>{" "}
              <span className="engine-app-package">{picked.packageName}</span>
            </p>
            <p className="confirm-dialog-warning">
              {t("gameApp.riskBody", { app: picked.label || picked.packageName })}
            </p>
            {!picked.contract && <p>{t("gameApp.offlineOnly")}</p>}
            <label className="engine-app-check">
              <input
                type="checkbox"
                checked={accepted}
                onChange={(event) => setAccepted(event.target.checked)}
              />
              {t("gameApp.riskAccept")}
            </label>
            {error && <StatusNotice tone="error">{error}</StatusNotice>}
            <div className="confirm-dialog-actions">
              <Button onClick={() => setPicked(null)}>{t("gameApp.back")}</Button>
              <Button variant="primary" disabled={!accepted} onClick={use}>
                {t("gameApp.use")}
              </Button>
            </div>
          </>
        )}
      </div>
    </Modal>
  );
}
