// The update the client will not carry on without.
//
// Most updates are offers: the sidebar notice (UpdateNotice.tsx) says one is
// there, and the player picks the moment. An offer can be put off for ever,
// though, and a client that stays on an old build stays on whatever was wrong
// with it. So an installable release that is overdue (three days after it was
// published, or two releases behind: `is_overdue` in the domain) becomes this
// gate. It is never raised for a release with no installer for this platform,
// nor before a check has found something, and it stands aside during a join
// or matchmaker search and after a failed download the player chose to defer
// (`useGatedUpdate`).

import type { ClientRelease, ClientUpdateState } from "../../ipc/bindings";
import { Modal } from "../../design-system/Modal";
import { Button } from "../../design-system/Button";
import { Icon } from "../../design-system/Icon";
import { ipc } from "../../ipc/client";
import { openHttpsUrl, optionalHttpsUrl } from "../../shared/externalLinks";
import { plainError } from "../../shared/plainError";
import { useAppStore } from "../../store/store";
import { updatePercent } from "../../store/reducers/clientUpdate";
import { formatSize } from "../../shared/format/installerSize";
import { installerRestartsClient } from "./installerCopy";
import { useGatedUpdate } from "./useGatedUpdate";
import "./updates.css";
import { useTranslation } from "../../i18n/useTranslation";

const send = (type: "download" | "install") =>
  ipc.send({ kind: "ClientUpdate", command: { type } });

/** Whether the gate stands, and the release it is standing for. */
export function UpdateGate({ deferredVersion = null, onDefer }: { deferredVersion?: string | null; onDefer?: (version: string) => void }) {
  const update = useAppStore((s) => s.state.clientUpdate);
  const release = useGatedUpdate(deferredVersion);
  if (release === null) return null;
  return <UpdateGateDialog release={release} status={update.status}
    waiting={update.installWaiting === true} onDefer={onDefer ? () => onDefer(release.version) : undefined} />;
}

interface DialogProps {
  release: ClientRelease;
  status: ClientUpdateState["status"];
  /** Install is held until the last game has finished saving. */
  waiting?: boolean;
  /** Carry on without the update for this session; offered after a failure. */
  onDefer?: () => void;
}

/**
 * The gate itself, given everything it shows.
 *
 * Split from the component above so it can be rendered from a test: this
 * repository has no DOM in its test environment, and anything that reads the
 * store renders as though the store were empty.
 */
export function UpdateGateDialog({ release, status, waiting = false, onDefer }: DialogProps) {
  const { t } = useTranslation();
  const title = t("updates.required.title");
  const restarts = installerRestartsClient(release);
  const percent = updatePercent(status);
  const notesUrl = optionalHttpsUrl(release.notesUrl);
  const size = formatSize(release.sizeBytes);
  const failed = status.type === "failed";
  const downloading = status.type === "downloading";
  const statusText = waiting && status.type === "ready" ? t("updates.waitingForGame") : describe(status, restarts, t);

  const primaryAction = status.type === "ready" || status.type === "installing" ? (
    <Button
      variant="primary"
      disabled={status.type === "installing" || (waiting && status.type === "ready")}
      onClick={() => void send("install")}
    >
      {t(restarts ? "updates.updateAndReopen" : "updates.runInstaller")}
    </Button>
  ) : (
    <Button
      variant="primary"
      disabled={downloading}
      onClick={() => void send("download")}
    >
      {failed
        ? t("updates.required.retry")
        : downloading
          ? t("updates.downloading")
          : t("updates.required.install")}
    </Button>
  );

  return (
    <Modal
      onClose={() => undefined}
      dismissible={false}
      initialFocus="panel"
      className="update-gate"
      ariaLabel={title}
    >
      <div className="update-gate-header">
        <span className={`update-gate-icon${failed ? " is-failed" : ""}`} aria-hidden="true">
          <Icon name={failed ? "alert" : "download"} size={18} />
        </span>
        <div className="update-gate-copy">
          <div className="update-gate-title-row">
            <h2 className="update-gate-title">{title}</h2>
            {size && <span className="update-gate-size">{size}</span>}
          </div>
          <p className="update-gate-why">{t("updates.required.why", { version: release.version })}</p>
        </div>
      </div>

      {/* Whatever the client is doing about it right now: download progress,
          post-download status, or a failure paired with its recovery note. A
          failure leaves the gate up and turns the primary button into a retry,
          because failing a download is not a way past an update. */}
      <div className="update-gate-live" role="status">
        {failed ? (
          <div className="update-gate-error">
            <p className="update-gate-error-reason" title={status.payload.reason}>
              {statusText}
            </p>
            <p className="update-gate-error-hint">{t("updates.required.failedHint")}</p>
          </div>
        ) : downloading ? (
          <div className="update-gate-progress-block">
            <p className="update-gate-status">{statusText}</p>
            <div
              className={`update-gate-progress${percent === null ? " is-indeterminate" : ""}`}
              aria-hidden="true"
            >
              <span style={{ transform: `scaleX(${(percent === null ? 35 : Math.min(100, percent)) / 100})` }} />
            </div>
          </div>
        ) : statusText ? (
          <p className="update-gate-status">{statusText}</p>
        ) : null}
      </div>

      <div className="update-gate-actions">
        {/* The way out, and only after a failure: the normal path still
            cannot be waved away, but a download that cannot succeed here must
            not leave the player with no client at all. */}
        {failed && onDefer && (
          <Button className="update-gate-later" onClick={onDefer}>
            {t("updates.required.later")}
          </Button>
        )}
        {notesUrl && (
          <Button onClick={() => void openHttpsUrl(notesUrl)}>
            {failed ? t("updates.required.openPage") : t("updates.whatsNew")}
          </Button>
        )}
        {primaryAction}
      </div>
    </Modal>
  );
}

function describe(
  status: ClientUpdateState["status"],
  restarts: boolean,
  t: ReturnType<typeof useTranslation>["t"],
): string | null {
  switch (status.type) {
    case "downloading": {
      const percent = updatePercent(status);
      return percent === null
        ? t("updates.progress.indeterminate")
        : t("updates.progress.percent", { percent });
    }
    case "ready":
      return t(restarts ? "updates.readyToReopen" : "updates.ready");
    case "installing":
      return t(restarts ? "updates.updating" : "updates.required.closeToFinish");
    case "failed":
      return plainError(status.payload.reason);
    default:
      return null;
  }
}
