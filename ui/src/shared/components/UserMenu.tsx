// Right-click menu for a chat user.
//
// Without this the webview falls back to its own browser menu ("Reload", "Save
// as", "Inspect"), which is meaningless here. The entries are the intersection
// of the two reference clients' player menus: the Java client's
// `ChatUserItemController.onContextMenuRequested` and the Python client's
// `PlayerContextMenu`: narrowed to actions this client can actually perform:
//
//   Java + Python           here
//   ─────────────────────   ────────────────────────────────────────
//   SendPrivateMessage      Private message
//   CopyUsername            Copy username
//   JoinGame                Join game        (only when they host an open one)
//   WatchGame               Watch live       (only when they're in a live game)
//   ViewReplays             View replays     (opens the Replays tab)
//   InvitePlayer            Invite to party  (only when they're free)
//   Add/RemoveFriend        Add/Remove friend
//   Add/RemoveFoe           Add/Remove foe
//   KickFromParty (Python)  Kick from party  (only when we own the party)
//   KickGame (Java)         Kick from game   (moderators, while online)
//   KickLobby (Java)        Kick from FAF    (moderators, while online)
//   BroadcastMessage (Java) Broadcast        (moderators, on any name)
//
// Avatar picker and clan-leader messages remain omitted because they need
// separate backend flows. Player notes are local persisted preferences and are
// available for every resolved FAF account.
//
// Everything that acts on the account is offered whether the player is online
// or not. Friend, foe, note and report address the account by id, which the
// online list has and a replay lineup does not, so for somebody offline the
// caller looks the login up and passes `account`; until the answer is in those
// entries are shown greyed out rather than left out, so the menu does not
// change shape under the pointer. Only what needs them online (join, watch,
// invite, kick) depends on presence.
//
// No "Mute player": the foe list is the one way to stop hearing from somebody,
// as in both reference clients, with Settings > Chat > "Hide foe messages"
// deciding whether a foe's messages are shown. Somebody muted before that
// change can still be unmuted here.

import { OverlayParentContext, useOverlayLayer } from "../../design-system/useOverlayLayer";
import { overlayStack, restoreFocus } from "../../design-system/overlayStack";
import { useMenuKeyboard } from "../hooks/useMenuKeyboard";
import { ColorInput } from "../../design-system/ColorInput";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Game, PlayerProfile } from "../../ipc/bindings";
import type { AccountRef } from "../../store/reducers/social";
import { DEFAULT_COLOR_PICKER_VALUE } from "./nameColors";
import { useTranslation } from "../../i18n/useTranslation";
import { menuPosition, type MenuAnchor } from "../rules/menuPosition";
import type { ModeratorRequest } from "./ModeratorDialog";
import "./user-menu.css";

export interface UserMenuTarget {
  nickname: string;
  profile: PlayerProfile | undefined;
  x: number;
  y: number;
  anchor?: MenuAnchor;
}

export interface UserMenuActions {
  privateMessage: (nickname: string) => void;
  copyUsername: (nickname: string) => void;
  /** Left out on the profile itself, where the entry would reopen the page it is on. */
  viewProfile?: (playerId: number | null, nickname: string) => void;
  joinGame: (game: Game) => void;
  watchGame: (game: Game) => void;
  viewReplays: (username: string) => void;
  inviteToParty: (playerId: number) => void;
  setRelation: (account: AccountRef, relation: "friend" | "foe", member: boolean) => void;
  kickFromParty: (playerId: number) => void;
  setNameColor: (nickname: string, color: string | null) => void;
  setMuted: (nickname: string, muted: boolean) => void;
  reportPlayer: (account: AccountRef) => void;
  editNote: (account: AccountRef) => void;
  /** Opens the moderator tool's question; nothing is sent before its answer. */
  moderate: (request: ModeratorRequest) => void;
}

interface Props {
  target: UserMenuTarget;
  /**
   * The FAF account behind the name: the online profile's, or a lookup's
   * answer for somebody offline. `undefined` while the lookup is out, `null`
   * when there is no such account (an IRC-only nickname).
   */
  account: AccountRef | null | undefined;
  /** Our own nickname: most actions make no sense pointed at ourselves. */
  self: string;
  isFriend: boolean;
  isFoe: boolean;
  isMuted: boolean;
  /** An open game this player hosts, if any. */
  hostedGame: Game | undefined;
  /** A live game this player is in, if any. */
  liveGame: Game | undefined;
  /** Whether we can invite: we're not them, and they're not already with us. */
  canInvite: boolean;
  /** Whether we own the party and they're in it. */
  canKickFromParty: boolean;
  /** Whether we may close their game or connection, as a moderator. */
  canModerate: boolean;
  /** Whether we may send a message to everybody, as a moderator. */
  canBroadcast: boolean;
  nameColor: string | undefined;
  actions: UserMenuActions;
  onClose: () => void;
}

type Entry =
  | { kind: "separator" }
  | { kind: "item"; label: string; onSelect: () => void; danger?: boolean; disabled?: boolean; hint?: string };

export function UserMenu({
  target,
  account,
  self,
  isFriend,
  isFoe,
  isMuted,
  hostedGame,
  liveGame,
  canInvite,
  canKickFromParty,
  canModerate,
  canBroadcast,
  nameColor,
  actions,
  onClose,
}: Props) {
  const { t } = useTranslation();
  const menuRef = useRef<HTMLDivElement>(null);
  const previousFocus = useRef<HTMLElement | null>(null);
  useEffect(() => {
    previousFocus.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  }, []);
  const layer = useOverlayLayer(true, () => {
    onClose();
    restoreFocus(previousFocus.current);
  }, { elementRef: menuRef });
  useMenuKeyboard(menuRef, true, onClose);
  const [position, setPosition] = useState<{ x: number; y: number; maxHeight?: number }>({ x: target.x, y: target.y });

  const { nickname, profile } = target;
  const isSelf = !!self && nickname.localeCompare(self, undefined, { sensitivity: "accent" }) === 0;

  const entries: Entry[] = [];
  const item = (label: string, onSelect: () => void, danger?: boolean, hint?: string) =>
    entries.push({ kind: "item", label, onSelect, danger, hint });
  // An entry that acts on the account: offered for anybody with one, greyed
  // out while an offline player's account is still being looked up.
  const accountItem = (label: string, act: (known: AccountRef) => void, danger?: boolean, hint?: string) => {
    if (account === null) return;
    entries.push({
      kind: "item",
      label,
      onSelect: () => {
        if (account) act(account);
      },
      danger,
      disabled: account === undefined,
      hint: account === undefined ? t("chat.menu.lookingUp") : hint,
    });
  };
  const separator = () => {
    if (entries.length > 0 && entries[entries.length - 1].kind !== "separator") {
      entries.push({ kind: "separator" });
    }
  };

  // The most common actions come first. Double-clicking the source name
  // already opens a private message, so profile lookup leads the menu.
  const { viewProfile } = actions;
  if (viewProfile) item(t("chat.menu.viewProfile"), () => viewProfile(account?.id ?? profile?.id ?? null, nickname));
  if (!isSelf) item(t("chat.menu.privateMessage"), () => actions.privateMessage(nickname));
  item(t("chat.menu.copyUsername"), () => actions.copyUsername(nickname));

  // What they are doing now, and what they have done. Join and watch need
  // them online; replays and the note need only the account, so an IRC-only
  // nickname gets neither.
  separator();
  if (profile && hostedGame) item(t("chat.menu.joinGame"), () => actions.joinGame(hostedGame));
  if (profile && liveGame) item(t("chat.menu.watchLive"), () => actions.watchGame(liveGame));
  if (account !== null) item(t("chat.menu.viewReplays"), () => actions.viewReplays(account?.login || nickname));
  accountItem(t("chat.menu.editNote"), (known) => actions.editNote(known));

  // How you stand with them. Invite and kick act on the party, so they need
  // them online; friend and foe act on the account.
  if (!isSelf) {
    separator();
    if (profile && canInvite) item(t("chat.menu.inviteToParty"), () => actions.inviteToParty(profile.id));
    accountItem(t(isFriend ? "chat.menu.removeFriend" : "chat.menu.addFriend"), (known) =>
      actions.setRelation(known, "friend", !isFriend),
    );
    accountItem(
      t(isFoe ? "chat.menu.removeFoe" : "chat.menu.addFoe"),
      (known) => actions.setRelation(known, "foe", !isFoe),
      false,
      isFoe ? undefined : t("chat.menu.foeHint"),
    );
    if (isMuted) item(t("chat.menu.unmute"), () => actions.setMuted(nickname, false));
    if (profile && canKickFromParty) {
      item(t("chat.menu.kickFromParty"), () => actions.kickFromParty(profile.id), true);
    }
  }

  if (!isSelf && account !== null) {
    separator();
    accountItem(t("chat.menu.reportPlayer"), (known) => actions.reportPlayer(known), true);
  }

  // The moderator tools. The server finds the two it closes something for
  // among the players connected to it, so they need them online; a message to
  // everybody is about nobody in particular.
  separator();
  if (!isSelf && profile && canModerate) {
    const player = { playerId: profile.id, login: profile.login };
    item(t("chat.menu.kickFromGame"), () => actions.moderate({ type: "closeGame", ...player }), true);
    item(t("chat.menu.kickFromFaf"), () => actions.moderate({ type: "disconnect", ...player }), true);
  }
  if (canBroadcast) item(t("chat.menu.broadcast"), () => actions.moderate({ type: "broadcast" }));
  if (entries[entries.length - 1]?.kind === "separator") entries.pop();

  // Keep the menu on screen: flip rather than clip when it would overflow.
  useLayoutEffect(() => {
    const el = menuRef.current;
    if (!el) return;
    const { width, height: drawnHeight } = el.getBoundingClientRect();
    const height = Math.max(drawnHeight, el.scrollHeight + 2);
    const viewportWidth = document.documentElement.clientWidth || window.innerWidth;
    const viewportHeight = document.documentElement.clientHeight || window.innerHeight;
    setPosition(menuPosition(target, target.anchor, { width, height }, { width: viewportWidth, height: viewportHeight }));
  }, [target, entries.length]);

  // Dismiss on anything that isn't a click inside the menu.
  useEffect(() => {
    const onPointerDown = (e: PointerEvent) => {
      if (!overlayStack.contains(layer, e.target as Node)) onClose();
    };
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("resize", onClose);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("resize", onClose);
    };
  }, [layer, onClose]);

  // Rendered into `document.body`, the way every other floating layer in this
  // client is. It is `position: fixed` and was not, which is fine for as long
  // as it is only ever opened from the channel roster: nothing between the
  // roster and the root paints over it. It is opened from a replay's lineup
  // now, and that lineup lives in a modal, so the menu was being drawn inside
  // the workspace *behind* the panel it belongs to and nothing in it could be
  // clicked. A portal takes every ancestor out of the question: no stacking
  // context between here and the root, and no `overflow` to be clipped by.
  const menu = (
    <OverlayParentContext.Provider value={layer}>
      <div
        ref={menuRef}
        className="chat-user-menu"
        role="menu"
        aria-label={t("chat.menu.aria", { nickname })}
        style={{ left: position.x, top: position.y, maxHeight: position.maxHeight }}
        // A right-click inside the menu must not open the webview's own menu.
        onContextMenu={(e) => e.preventDefault()}
      >
        {/* The source name stays visible and highlighted beside the menu. */}
        {entries.map((entry, i) =>
          entry.kind === "separator" ? (
            <hr key={`sep-${i}`} className="chat-user-menu-separator" />
          ) : (
            <button
              key={entry.label}
              type="button"
              role="menuitem"
              className={`chat-user-menu-item${entry.danger ? " is-danger" : ""}`}
              disabled={entry.disabled}
              title={entry.hint}
              onClick={() => {
                entry.onSelect();
                onClose();
              }}
            >
              {entry.label}
            </button>
          ),
        )}
        {/* Last, because it is a setting rather than an action: it is reached
            deliberately, once, and never in a hurry. */}
        <hr className="chat-user-menu-separator" />
        <div className="chat-user-menu-color" role="group" aria-label={t("chat.menu.nameColorGroup", { nickname })}>
          <label>
            <span>{t("chat.menu.customColor")}</span>
            <ColorInput
              className="chat-user-menu-color-swatch"
              showSwatch
              value={nameColor ?? DEFAULT_COLOR_PICKER_VALUE}
              aria-label={t("chat.menu.chooseColor", { nickname })}
              onChange={(next) => actions.setNameColor(nickname, next)}
            />
          </label>
          <button
            type="button"
            disabled={!nameColor}
            onClick={(event) => {
              actions.setNameColor(nickname, null);
              // The button disables itself, which would drop focus out of
              // the menu; the colour swatch beside it takes it instead.
              event.currentTarget.parentElement
                ?.querySelector<HTMLElement>(".chat-user-menu-color-swatch")
                ?.focus();
            }}
          >
            {t("chat.menu.clear")}
          </button>
        </div>
      </div>
    </OverlayParentContext.Provider>
  );

  return typeof document === "undefined" ? menu : createPortal(menu, document.body);
}
