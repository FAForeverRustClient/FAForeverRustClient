// Which client to use, asked once after the update that brought both: the
// shared Windows installer carries the native client beside this one
// (`faf_app::infra::client_choice`). Asked before anything else, signed in or
// not, and again when the native client was chosen but did not open.

import { useEffect, useState } from "react";
import { Button } from "../../design-system/Button";
import { Modal } from "../../design-system/Modal";
import { StatusNotice } from "../../design-system/StatusNotice";
import { useTranslation } from "../../i18n/useTranslation";
import type { ClientChoice, ClientKind } from "../../ipc/bindings";
import { native } from "../../ipc/native";
import { plainError } from "../../shared/plainError";
import "./updates.css";

export function ClientChoiceDialog() {
  const { t } = useTranslation();
  const [choice, setChoice] = useState<ClientChoice | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    native.clientChoice().then(
      (answer) => { if (active) setChoice(answer); },
      // No answer is no choice to offer: the client carries on as it is.
      () => undefined,
    );
    return () => { active = false; };
  }, []);

  if (!choice?.available || choice.chosen !== null) return null;

  const choose = (client: ClientKind) => {
    setBusy(true);
    setFailure(null);
    native.chooseClient(client).then(
      // The native client replaces this one, so the dialog stays until then.
      () => { if (client === "classic") setChoice({ ...choice, chosen: client }); },
      (reason) => {
        setBusy(false);
        setFailure(plainError(String(reason)));
      },
    );
  };

  const title = t("clientChoice.title");
  return (
    <Modal onClose={() => undefined} dismissible={false} initialFocus="panel" className="update-gate" ariaLabel={title}>
      <h2 className="update-gate-title">{title}</h2>
      <p className="update-gate-why">{t("clientChoice.body")}</p>
      <p className="update-gate-why">{t("clientChoice.switchLater")}</p>
      {choice.nativeFailed && <StatusNotice tone="error">{t("clientChoice.nativeFailed")}</StatusNotice>}
      {failure && <StatusNotice tone="error">{failure}</StatusNotice>}
      <div className="update-gate-actions">
        <Button variant="primary" disabled={busy} onClick={() => choose("native")}>
          {t("clientChoice.native")}
        </Button>
        <Button disabled={busy} onClick={() => choose("classic")}>
          {t("clientChoice.classic")}
        </Button>
      </div>
    </Modal>
  );
}
