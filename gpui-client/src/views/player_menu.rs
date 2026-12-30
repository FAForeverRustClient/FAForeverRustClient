//! The menu behind a player's name, one for the whole client as the web's
//! `UserMenu.tsx` and `usePlayerMenu.tsx`: profile, message and name first,
//! what they play and have played, how you stand with them, the report, a
//! moderator's tools, and last the colour of their name.

use std::cell::Cell;
use std::rc::Rc;

use faf_domain::state::settings::PreferenceList;
use faf_domain::state::{
    ChatCommand, ChatStatus, Game, LiveReplayTarget, LobbyCommand, LobbyStatus, NavCommand,
    Relation, ReplayCommand, ReplayQuery, ReplaysSection, SettingsCommand, SocialCommand, Tab,
};
use gpui_kit::base::actions::Confirm;
use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::WindowExt;
use gpui_kit::prelude::*;
use gpui_kit::*;

use super::leaderboard::player_card;
use super::moderation::{self, Kick};
use crate::core::Core;
use crate::i18n::{t, t_args};
use crate::theme::{hex_color, tokens, Tokens};

/// What the picker shows for a name without a colour of its own, as
/// `DEFAULT_COLOR_PICKER_VALUE`.
const DEFAULT_COLOR: &str = "#808080";
/// An entry of the menu: with the kit's 2 px between them, the web's 32.
const ENTRY_HEIGHT: Pixels = px(30.);

type Leave = Rc<dyn Fn(&mut Window, &mut App)>;
type JoinGame = Rc<dyn Fn(&Game, &mut Window, &mut App)>;

/// A name in a list as the web's `game-team-player`: the profile on a click,
/// this menu on a right click, and a line under it while pointed at.
pub(in crate::views) fn player_name(
    id: impl Into<ElementId>,
    core: &Entity<Core>,
    name: &str,
    player_id: Option<i32>,
    color: Hsla,
) -> AnyElement {
    let hint = t_args("lobby.browser.openProfile", &[("name", name)]);
    let (click_core, click_name) = (core.clone(), name.to_owned());
    let entry = PlayerMenu::new(core, name).id(player_id);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(hint.clone())
        .min_w_0()
        .truncate()
        .text_color(color)
        .cursor_pointer()
        .tooltip(move |window, cx| Tooltip::new(hint.clone()).build(window, cx))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            player_card::open(&click_core, player_id, click_name.clone(), None, window, cx);
        })
        // On the text alone: the menu is drawn inside the name and would take
        // the line over.
        .child(
            div()
                .id("text")
                .truncate()
                .hover(|style| style.underline())
                .child(name.to_owned()),
        )
        .context_menu(move |menu, _, cx| entry.build(menu, cx))
        .into_any_element()
}

#[derive(Clone)]
pub(in crate::views) struct PlayerMenu {
    core: Entity<Core>,
    name: String,
    known_id: Option<i32>,
    game_id: Option<i32>,
    leave: Option<Leave>,
    join: Option<JoinGame>,
    on_profile: bool,
}

/// Everything the menu asks the state, read at once.
struct Facts {
    /// The account, once known.
    id: Option<i32>,
    /// The account's id while they are online.
    online: Option<i32>,
    /// Not looked up yet, or looked up and nobody: an IRC-only nickname.
    pending: bool,
    no_account: bool,
    is_self: bool,
    chat: bool,
    friend: bool,
    foe: bool,
    muted: bool,
    in_party: bool,
    owns_party: bool,
    /// The moderator tools this account holds, while the lobby that carries
    /// them is there.
    may_kick: bool,
    may_broadcast: bool,
    hosted: Option<Game>,
    live: Option<Game>,
    color: Option<String>,
}

impl PlayerMenu {
    pub fn new(core: &Entity<Core>, name: impl Into<String>) -> Self {
        Self {
            core: core.clone(),
            name: name.into(),
            known_id: None,
            game_id: None,
            leave: None,
            join: None,
            on_profile: false,
        }
    }

    /// The account, when the place the menu opens from already knows it.
    pub fn id(mut self, id: Option<i32>) -> Self {
        self.known_id = id;
        self
    }

    /// The game a line-up belongs to, which a report then arrives with.
    pub fn game(mut self, id: Option<i32>) -> Self {
        self.game_id = id;
        self
    }

    /// Runs before an entry opens another view, to close the dialog the menu
    /// was opened in.
    pub fn leaving(mut self, leave: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.leave = Some(Rc::new(leave));
        self
    }

    /// How "Join game" joins, where the view asks for a password first.
    pub fn joining(mut self, join: impl Fn(&Game, &mut Window, &mut App) + 'static) -> Self {
        self.join = Some(Rc::new(join));
        self
    }

    /// Opened on the profile itself, where "View profile" would only reopen
    /// the page.
    pub fn on_profile(mut self) -> Self {
        self.on_profile = true;
        self
    }

    fn facts(&self, cx: &App) -> Facts {
        let name = self.name.as_str();
        self.core.read(cx).read(|state| {
            let social = &state.social;
            let own = state.auth.player.as_ref();
            let online = social.player(name).map(|player| player.id);
            let lookup = social
                .login_lookups
                .iter()
                .rev()
                .find(|item| item.login.eq_ignore_ascii_case(name));
            let contact = || {
                social
                    .contacts
                    .entries
                    .iter()
                    .find(|entry| {
                        entry
                            .login
                            .as_deref()
                            .is_some_and(|login| login.eq_ignore_ascii_case(name))
                    })
                    .map(|entry| entry.player_id)
            };
            let id = self
                .known_id
                .or(online)
                .or_else(contact)
                .or_else(|| lookup.and_then(|item| item.id));
            let own_name = if state.chat.username.is_empty() {
                own.map_or("", |player| player.name.as_str())
            } else {
                &state.chat.username
            };
            let party = &state.lobby.party;
            let moderator = own.filter(|_| state.lobby.status == LobbyStatus::Connected);
            let chat = &state.settings.chat;
            Facts {
                id,
                online,
                pending: id.is_none() && lookup.is_none(),
                no_account: id.is_none() && lookup.is_some(),
                is_self: (!own_name.is_empty() && name.eq_ignore_ascii_case(own_name))
                    || (id.is_some() && id == own.map(|player| player.id)),
                chat: state.chat.status == ChatStatus::Connected,
                friend: social.is_friend(name),
                foe: social.is_foe(name),
                muted: chat
                    .muted_players
                    .iter()
                    .any(|login| login.eq_ignore_ascii_case(name)),
                in_party: online
                    .is_some_and(|id| party.members.iter().any(|member| member.player_id == id)),
                owns_party: own.is_some_and(|player| party.owner_id == Some(player.id)),
                may_kick: moderator.is_some_and(|player| player.may_kick_players()),
                may_broadcast: moderator.is_some_and(|player| player.may_broadcast()),
                hosted: state
                    .lobby
                    .games
                    .iter()
                    .find(|game| game.host.eq_ignore_ascii_case(name))
                    .cloned(),
                live: crate::directory::game_for(&[], &state.lobby.live_games, name)
                    .map(|(game, _)| game.clone()),
                color: chat
                    .name_colors
                    .players
                    .iter()
                    .find(|(login, _)| login.eq_ignore_ascii_case(name))
                    .map(|(_, color)| color.clone())
                    .filter(|color| !color.is_empty()),
            }
        })
    }

    pub fn build(&self, mut menu: PopupMenu, cx: &App) -> PopupMenu {
        let facts = self.facts(cx);
        let Facts {
            id,
            online,
            pending,
            no_account,
            is_self,
            ..
        } = facts;
        if pending {
            self.core.read(cx).dispatch(SocialCommand::LookUpLogin {
                login: self.name.clone(),
            });
        }
        let account = !no_account;
        menu = menu.min_w(px(195.));

        // The most common actions come first.
        if !self.on_profile {
            menu = menu.item(
                self.leaves("chat.menu.viewProfile", move |this, window, cx| {
                    player_card::open(&this.core, id, this.name.clone(), None, window, cx);
                }),
            );
        }
        if !is_self {
            menu = menu.item(self.does_when(
                "chat.menu.privateMessage",
                facts.chat,
                |this, window, cx| {
                    this.left(window, cx);
                    this.send(
                        ChatCommand::JoinChannel {
                            channel: this.name.clone(),
                        },
                        cx,
                    );
                    this.send(
                        ChatCommand::SelectChannel {
                            channel: this.name.clone(),
                        },
                        cx,
                    );
                    this.send(NavCommand::Select { tab: Tab::Chat }, cx);
                },
            ));
        }
        menu = menu.item(self.does("chat.menu.copyUsername", |this, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(this.name.clone()));
        }));

        // What they are doing now, and what they have done. Join and watch
        // need them online; replays and the note only the account.
        let hosted = facts.hosted.filter(|_| online.is_some());
        let live = facts.live.filter(|_| online.is_some());
        if hosted.is_some() || live.is_some() || account {
            menu = menu.separator();
        }
        if let Some(game) = hosted {
            menu = menu.item(self.leaves("chat.menu.joinGame", move |this, window, cx| {
                if let Some(join) = &this.join {
                    join(&game, window, cx);
                    return;
                }
                super::play::join_progress::remember_join_request(game.id);
                this.send(
                    LobbyCommand::Join {
                        id: game.id,
                        password: None,
                        replace_mods: false,
                    },
                    cx,
                );
            }));
        }
        if let Some(game) = live {
            menu = menu.item(self.leaves("chat.menu.watchLive", move |this, _, cx| {
                this.send(
                    ReplayCommand::WatchLive(LiveReplayTarget {
                        uid: game.id,
                        mod_name: game.mod_name.clone(),
                        map: game.map.clone(),
                    }),
                    cx,
                );
            }));
        }
        if account {
            menu = menu
                .item(self.leaves("chat.menu.viewReplays", |this, _, cx| {
                    this.send(
                        NavCommand::SelectReplaysSection {
                            section: ReplaysSection::Online,
                        },
                        cx,
                    );
                    this.send(NavCommand::Select { tab: Tab::Replays }, cx);
                    this.send(
                        ReplayCommand::SearchVault {
                            query: Box::new(ReplayQuery {
                                player: this.name.clone(),
                                exact_player: true,
                                ..ReplayQuery::default()
                            }),
                        },
                        cx,
                    );
                }))
                .item(self.does_when(
                    "chat.menu.editNote",
                    id.is_some(),
                    move |this, window, cx| {
                        if let Some(id) = id {
                            super::replays::roster::open_player_note_dialog(
                                &this.core,
                                id,
                                this.name.clone(),
                                window,
                                cx,
                            );
                        }
                    },
                ));
        }

        // How you stand with them. Invite and kick act on the party, so they
        // need them online; friend and foe act on the account.
        if !is_self {
            let invite = online.filter(|_| !facts.in_party);
            let kick = online.filter(|_| facts.in_party && facts.owns_party);
            if account || invite.is_some() || kick.is_some() || facts.muted {
                menu = menu.separator();
            }
            if let Some(player_id) = invite {
                menu = menu.item(self.does("chat.menu.inviteToParty", move |this, _, cx| {
                    this.send(LobbyCommand::InviteToParty { player_id }, cx);
                }));
            }
            if account {
                let (friend, foe) = (facts.friend, facts.foe);
                menu = menu
                    .item(self.does_when(
                        if friend {
                            "chat.menu.removeFriend"
                        } else {
                            "chat.menu.addFriend"
                        },
                        id.is_some(),
                        move |this, _, cx| this.relate(id, Relation::Friend, !friend, cx),
                    ))
                    .item(if foe || id.is_none() {
                        self.does_when(
                            if foe {
                                "chat.menu.removeFoe"
                            } else {
                                "chat.menu.addFoe"
                            },
                            id.is_some(),
                            move |this, _, cx| this.relate(id, Relation::Foe, !foe, cx),
                        )
                    } else {
                        let this = self.clone();
                        PopupMenuItem::element(|_, _| {
                            div()
                                .id("player-menu-foe")
                                .role(Role::Label)
                                .aria_label(t("chat.menu.addFoe"))
                                .w_full()
                                .h(ENTRY_HEIGHT)
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .tooltip(|window, cx| {
                                    Tooltip::new(t("chat.menu.foeHint")).build(window, cx)
                                })
                                .child(t("chat.menu.addFoe"))
                        })
                        .on_click(move |_, _, cx| this.relate(id, Relation::Foe, true, cx))
                    });
            }
            if facts.muted {
                menu = menu.item(self.does("chat.menu.unmute", |this, _, cx| {
                    this.send(
                        SettingsCommand::SetListMember {
                            list: PreferenceList::MutedPlayers,
                            value: this.name.clone(),
                            member: false,
                        },
                        cx,
                    );
                }));
            }
            if let Some(player_id) = kick {
                let this = self.clone();
                menu = menu.item(danger("chat.menu.kickFromParty").on_click(move |_, _, cx| {
                    this.send(LobbyCommand::KickPartyMember { player_id }, cx);
                }));
            }
            if account {
                let this = self.clone();
                menu = menu
                    .separator()
                    .item(
                        danger("chat.menu.reportPlayer").on_click(move |_, window, cx| {
                            this.left(window, cx);
                            let login = this.name.clone();
                            match id {
                                Some(id) => crate::reporting::open_report(
                                    &this.core,
                                    id,
                                    login,
                                    this.game_id,
                                    cx,
                                ),
                                None => crate::reporting::open_report_by_login(
                                    &this.core,
                                    login,
                                    this.game_id,
                                    cx,
                                ),
                            }
                        }),
                    );
            }
        }

        // The moderator tools. The server finds the two it closes something
        // for among the players connected to it, so they need them online; a
        // message to everybody is about nobody in particular.
        let kickable = online.filter(|_| facts.may_kick && !is_self);
        if kickable.is_some() || facts.may_broadcast {
            menu = menu.separator();
        }
        if let Some(player_id) = kickable {
            for (key, kick) in [
                ("chat.menu.kickFromGame", Kick::Game),
                ("chat.menu.kickFromFaf", Kick::Lobby),
            ] {
                let this = self.clone();
                menu = menu.item(danger(key).on_click(move |_, window, cx| {
                    moderation::confirm_kick(&this.core, kick, player_id, &this.name, window, cx);
                }));
            }
        }
        if facts.may_broadcast {
            menu = menu.item(self.does("chat.menu.broadcast", |this, window, cx| {
                moderation::open_broadcast(&this.core, window, cx);
            }));
        }

        // Last, because it is a setting rather than an action.
        let swatch = facts.color.clone();
        let current = facts.color.clone();
        let this = self.clone();
        let cleared = Rc::new(Cell::new(facts.color.is_none()));
        let was_cleared = cleared.clone();
        let clear = {
            let (this, cleared) = (self.clone(), cleared.clone());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                cleared.set(true);
                this.send(
                    SettingsCommand::SetPlayerNameColor {
                        player: this.name.clone(),
                        color: None,
                    },
                    cx,
                );
                window.refresh();
            })
        };
        menu.separator().item(
            PopupMenuItem::element(move |_, cx| {
                let colors = tokens(cx);
                let color = swatch
                    .as_deref()
                    .filter(|_| !cleared.get())
                    .and_then(hex_color)
                    .or_else(|| hex_color(DEFAULT_COLOR))
                    .unwrap_or(colors.surface);
                // `.chat-user-menu-color`: the label, its swatch and the way
                // back in one row.
                div()
                    .flex()
                    .items_center()
                    .gap(colors.space(2))
                    .w_full()
                    .h(px(42.))
                    .text_size(px(12.))
                    .text_color(colors.muted)
                    .cursor_pointer()
                    .child(
                        div()
                            .flex_1()
                            .whitespace_nowrap()
                            .child(t("chat.menu.customColor")),
                    )
                    .child(
                        div()
                            .w(px(30.))
                            .h(px(26.))
                            .flex_none()
                            .p(px(2.))
                            .rounded(colors.radius("sm"))
                            .border_1()
                            .border_color(colors.border_strong)
                            .bg(colors.surface)
                            .child(div().size_full().rounded(px(4.)).bg(color)),
                    )
                    .child(clear_button(cleared.get(), clear.clone(), colors))
            })
            .on_click(move |_, window, cx| {
                let current = current.as_deref().filter(|_| !was_cleared.get());
                open_color_dialog(&this.core, &this.name, current, window, cx);
            }),
        )
    }

    fn send(&self, command: impl Into<faf_domain::AppCommand>, cx: &App) {
        self.core.read(cx).dispatch(command);
    }

    fn relate(&self, id: Option<i32>, relation: Relation, member: bool, cx: &App) {
        if let Some(player_id) = id {
            self.send(
                SocialCommand::SetRelation {
                    player_id,
                    login: self.name.clone(),
                    relation,
                    member,
                },
                cx,
            );
        }
    }

    fn left(&self, window: &mut Window, cx: &mut App) {
        if let Some(leave) = &self.leave {
            leave(window, cx);
        }
    }

    fn does(
        &self,
        key: &str,
        action: impl Fn(&Self, &mut Window, &mut App) + 'static,
    ) -> PopupMenuItem {
        self.does_when(key, true, action)
    }

    fn does_when(
        &self,
        key: &str,
        enabled: bool,
        action: impl Fn(&Self, &mut Window, &mut App) + 'static,
    ) -> PopupMenuItem {
        let this = self.clone();
        entry(t(key), None, enabled).on_click(move |_, window, cx| action(&this, window, cx))
    }

    /// An entry that opens another view.
    fn leaves(
        &self,
        key: &str,
        action: impl Fn(&Self, &mut Window, &mut App) + 'static,
    ) -> PopupMenuItem {
        self.does(key, move |this, window, cx| {
            this.left(window, cx);
            action(this, window, cx);
        })
    }
}

/// Takes the name's own colour away, inside the row that sets it. The press
/// stays here: the row around it would open the picker, and the menu stays
/// open as on the web.
fn clear_button(
    disabled: bool,
    clear: Rc<impl Fn(&mut Window, &mut App) + 'static>,
    colors: &Tokens,
) -> impl IntoElement {
    let label = t("chat.menu.clear");
    let (text, hover) = (colors.text, colors.surface_hover);
    let pressed = clear.clone();
    div()
        .id("player-menu-clear-color")
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .h(px(26.))
        .px(colors.space(2))
        .flex()
        .items_center()
        .rounded(colors.radius("sm"))
        .border_1()
        .border_color(colors.border)
        .child(label)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            if !disabled {
                pressed(window, cx);
            }
        })
        .map(|button| {
            if disabled {
                return button.opacity(0.4).cursor_default();
            }
            button
                .tab_index(0)
                .cursor_pointer()
                .hover(move |style| style.bg(hover).text_color(text))
                .focus_visible(move |style| style.border_color(text))
                .on_action(move |_: &Confirm, window, cx| clear(window, cx))
        })
}

/// `.chat-user-menu-item.is-danger`.
fn danger(key: &'static str) -> PopupMenuItem {
    entry(t(key), Some("error-text"), true)
}

/// One entry at the web's 32 px pitch: the kit's own are 26 px high with 2 px
/// between them.
fn entry(label: String, color: Option<&'static str>, enabled: bool) -> PopupMenuItem {
    PopupMenuItem::element(move |_, cx| {
        div()
            .id("player-menu-entry")
            .role(Role::Label)
            .aria_label(label.clone())
            .w_full()
            .h(ENTRY_HEIGHT)
            .flex()
            .items_center()
            .when(enabled, |row| row.cursor_pointer())
            .when_some(color, |entry, name| {
                entry.text_color(tokens(cx).color(name))
            })
            .child(label.clone())
    })
    .disabled(!enabled)
}

struct ColorDialog {
    name: String,
    picker: Entity<ColorPickerState>,
    _change: Subscription,
}

/// The name's colour, applied as it is picked.
fn open_color_dialog(
    core: &Entity<Core>,
    name: &str,
    current: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) {
    let initial = current
        .and_then(hex_color)
        .or_else(|| hex_color(DEFAULT_COLOR))
        .unwrap_or_default();
    let view = cx.new(|cx| {
        let picker = cx.new(|cx| ColorPickerState::new(window, cx).default_value(initial));
        let core = core.clone();
        let player = name.to_owned();
        let _change = cx.subscribe(&picker, move |_: &mut ColorDialog, _, event, cx| {
            if let ColorPickerEvent::Change(Some(color)) = event {
                core.read(cx).dispatch(SettingsCommand::SetPlayerNameColor {
                    player: player.clone(),
                    color: Some(super::settings::controls::hsla_to_hex(*color)),
                });
            }
        });
        ColorDialog {
            name: name.to_owned(),
            picker,
            _change,
        }
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        let colors = tokens(cx);
        dialog
            .centered()
            .width(px(360.))
            .p(colors.space(4))
            .bg(colors.surface)
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(view.clone())
    });
}

impl Render for ColorDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = t_args("chat.menu.chooseColor", &[("nickname", &self.name)]);
        let color = self.picker.read(cx).value();
        let colors = tokens(cx);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                div()
                    .pr(colors.space(6))
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(3))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when_some(color, |name, color| name.text_color(color))
                            .child(self.name.clone()),
                    )
                    .child(ColorPicker::new(&self.picker).accessibility_label(title)),
            )
    }
}
