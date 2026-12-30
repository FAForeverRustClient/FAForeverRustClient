// What a moderator tool asks before it does anything.
//
// The lobby server carries out what it is asked at once and answers nothing,
// neither that it was done nor that it was refused, so the question comes
// first and says so.

import { ConfirmDialog } from "../../design-system/ConfirmDialog";
import { useTranslation } from "../../i18n/useTranslation";
import type { ModeratorAction } from "../../ipc/bindings";
import { ipc } from "../../ipc/client";
import { TextDialog } from "./TextDialog";

/** The tool picked from a player menu, and whom it is for. */
export type ModeratorRequest =
  | { type: "closeGame" | "disconnect"; playerId: number; login: string }
  | { type: "broadcast" };

const moderate = (action: ModeratorAction) =>
  void ipc.send({ kind: "Lobby", command: { type: "moderate", payload: { action } } });

export function ModeratorDialog({ request, onClose }: {
  request: ModeratorRequest;
  onClose: () => void;
}) {
  const { t } = useTranslation();

  if (request.type === "broadcast") {
    return (
      <TextDialog
        title={t("chat.menu.broadcast")}
        hint={t("moderation.broadcast.hint")}
        label={t("moderation.broadcast.label")}
        submitLabel={t("moderation.broadcast.send")}
        onSubmit={(message) => moderate({ type: "broadcast", payload: { message } })}
        onClose={onClose}
      />
    );
  }

  const { type, playerId, login: name } = request;
  const fromGame = type === "closeGame";
  return (
    <ConfirmDialog
      title={t(fromGame ? "moderation.kickGame.title" : "moderation.kickFaf.title", { name })}
      body={t(fromGame ? "moderation.kickGame.body" : "moderation.kickFaf.body", { name })}
      confirmLabel={t(fromGame ? "chat.menu.kickFromGame" : "chat.menu.kickFromFaf")}
      danger
      onConfirm={() => {
        moderate({ type, payload: { playerId } });
        onClose();
      }}
      onCancel={onClose}
    />
  );
}
