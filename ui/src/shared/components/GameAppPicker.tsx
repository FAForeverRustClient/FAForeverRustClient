// The dialog that chooses the engine app on Android. Shared because the
// settings and the signed-out screen both open it.

import { useEffect, useState } from "react";
import { Button } from "../../design-system/Button";
import { Modal } from "../../design-system/Modal";
import { StatusNotice } from "../../design-system/StatusNotice";
import { native, type GameAppCandidate } from "../../ipc/native";
import { useTranslation } from "../../i18n/useTranslation";
import { announceGameAppStatus } from "../gameApp";
import { plainError } from "../plainError";
import "./game-app-picker.css";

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

  // Listed again whenever the client comes back to the front: a player who
  // finds no app here leaves to install one, with this dialog still open.
  useEffect(() => {
    let alive = true;
    const list = () => {
      if (document.visibilityState !== "visible") return;
      native.gameAppCandidates().then(
        (found) => {
          if (alive) setApps(found);
        },
        () => {
          if (alive) setApps(null);
        },
      );
    };
    list();
    document.addEventListener("visibilitychange", list);
    return () => {
      alive = false;
      document.removeEventListener("visibilitychange", list);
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
