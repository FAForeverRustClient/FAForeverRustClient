use faf_domain::state::replays::{LiveReplayTarget, LocalReplayPlayer, ReplayPlayer};
use faf_domain::state::settings::{PreferenceList, PLAYER_NOTE_CHARACTER_LIMIT};
use gpui_kit::base::actions::Confirm;
use gpui_kit::base::Popover;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};

use crate::theme::{hex_color, Tokens};
use crate::views::leaderboard::player_card;

use super::{rows::ReplayItem, *};

#[derive(Default)]
pub(super) struct Member {
    name: String,
    alias: Option<String>,
    faction: Option<i32>,
    country: Option<String>,
    avatar_url: Option<String>,
    avatar_tooltip: Option<String>,
    /// Whether the row keeps an avatar slot, set per side when it renders.
    avatar_slot: bool,
    /// Resolved nickname colour matching `PlayerName` (`nameColors.tsx`).
    name_color: Option<Hsla>,
    rating: Option<i32>,
    rating_change: Option<i32>,
    outcome: String,
    start_spot: Option<i32>,
    ai: bool,
}

pub(super) struct Team {
    id: i32,
    members: Vec<Member>,
}

impl From<&ReplayPlayer> for Member {
    fn from(player: &ReplayPlayer) -> Self {
        Self {
            name: player.name.clone(),
            faction: player.faction,
            rating: player.rating,
            rating_change: player.rating_change,
            country: player.country.clone(),
            avatar_url: player.avatar_url.clone(),
            avatar_tooltip: player.avatar_tooltip.clone(),
            outcome: player.outcome.clone(),
            start_spot: player.start_spot,
            ..Self::default()
        }
    }
}

impl From<&LocalReplayPlayer> for Member {
    fn from(player: &LocalReplayPlayer) -> Self {
        Self {
            name: player.name.clone(),
            faction: player.faction,
            rating: player.rating,
            start_spot: player.start_spot,
            ai: player.ai,
            country: player.country.clone(),
            ..Self::default()
        }
    }
}

fn number(team: &str) -> i32 {
    team.parse()
        .unwrap_or(if live::observer(team) { -1 } else { 0 })
}

fn vault_lineup(replay: &VaultReplay) -> Vec<Team> {
    replay
        .teams
        .iter()
        .map(|team| Team {
            id: team.team,
            members: team.players.iter().map(Member::from).collect(),
        })
        .collect()
}

pub(super) fn lineup(
    item: &ReplayItem,
    online: Option<&VaultReplay>,
    local: Option<&LocalReplay>,
) -> Vec<Team> {
    let mut teams = match item {
        ReplayItem::Online(replay) => {
            let mut teams = vault_lineup(replay);
            merge_local(&mut teams, local);
            teams
        }
        ReplayItem::Local(replay) => {
            let mut teams = online.map(vault_lineup).unwrap_or_default();
            merge_local(&mut teams, Some(replay));
            teams
        }
        ReplayItem::Live(game) => {
            let mut teams = online.map(vault_lineup).unwrap_or_default();
            let mut known: HashSet<_> = teams
                .iter()
                .flat_map(|team| &team.members)
                .map(|member| member.name.to_lowercase())
                .collect();
            for (id, names) in &game.teams {
                let id = number(id);
                let members = names
                    .iter()
                    .filter(|name| known.insert(name.to_lowercase()))
                    .map(|name| Member {
                        name: name.clone(),
                        ..Member::default()
                    })
                    .collect::<Vec<_>>();
                if let Some(team) = teams.iter_mut().find(|team| team.id == id) {
                    team.members.extend(members);
                } else {
                    teams.push(Team { id, members });
                }
            }
            teams
        }
    };
    teams.retain(|team| !team.members.is_empty());
    teams.sort_by_key(|team| (team.id < 0, team.id));
    teams
}

fn merge_local(teams: &mut Vec<Team>, local: Option<&LocalReplay>) {
    let Some(local) = local else {
        return;
    };
    if teams.is_empty() {
        teams.extend(local.teams.iter().map(|team| Team {
            id: number(&team.team),
            members: team.players.iter().map(Member::from).collect(),
        }));
        return;
    }

    let same_name = |left: &str, right: &str| left.to_lowercase() == right.to_lowercase();
    let mut assigned = HashSet::new();
    for (index, local_team) in local.teams.iter().enumerate() {
        let team_id = number(&local_team.team);
        let target = teams
            .iter()
            .enumerate()
            .filter(|(index, _)| !assigned.contains(index))
            .filter(|(_, team)| (team.id < 0) == (team_id < 0))
            .map(|(index, team)| {
                let overlap = team
                    .members
                    .iter()
                    .filter(|member| {
                        local_team
                            .players
                            .iter()
                            .any(|player| !player.ai && same_name(&member.name, &player.name))
                    })
                    .count();
                (index, overlap)
            })
            .filter(|(_, overlap)| *overlap > 0)
            .max_by_key(|(_, overlap)| *overlap)
            .map(|(index, _)| index)
            .or_else(|| {
                teams
                    .iter()
                    .enumerate()
                    .position(|(index, team)| team.id == team_id && !assigned.contains(&index))
            })
            .or_else(|| {
                (teams.len() == local.teams.len()
                    && !assigned.contains(&index)
                    && (teams[index].id < 0) == (team_id < 0))
                    .then_some(index)
            });
        let Some(target) = target else {
            let members = local_team
                .players
                .iter()
                .filter(|player| player.ai)
                .map(Member::from)
                .collect();
            teams.push(Team {
                id: team_id,
                members,
            });
            assigned.insert(teams.len() - 1);
            continue;
        };
        assigned.insert(target);
        let team = &mut teams[target];
        let mut matched = vec![None; team.members.len()];
        let mut used = HashSet::new();
        for strategy in 0..4 {
            for (member, matched) in team.members.iter().zip(&mut matched) {
                if matched.is_some() {
                    continue;
                }
                *matched = local_team
                    .players
                    .iter()
                    .enumerate()
                    .find_map(|(index, player)| {
                        (!player.ai
                            && !used.contains(&index)
                            && match strategy {
                                0 => same_name(&member.name, &player.name),
                                1 => {
                                    member.start_spot.is_some()
                                        && member.start_spot == player.start_spot
                                }
                                2 => member.rating.is_some() && member.rating == player.rating,
                                _ => true,
                            })
                        .then_some(index)
                    });
                used.extend(*matched);
            }
        }
        for (member, found) in team.members.iter_mut().zip(matched) {
            if let Some(player) = found.map(|index| &local_team.players[index]) {
                if !same_name(&member.name, &player.name) {
                    member.alias = Some(player.name.clone());
                }
                member.rating = member.rating.or(player.rating);
                member.faction = member.faction.or(player.faction);
                if let Some(country) = player
                    .country
                    .as_ref()
                    .filter(|country| !country.is_empty())
                {
                    member.country = Some(country.clone());
                }
                member.start_spot = member.start_spot.or(player.start_spot);
            }
        }
        team.members.extend(
            local_team
                .players
                .iter()
                .filter(|player| player.ai)
                .map(Member::from),
        );
    }
}

/// How one side's game ended, as `ui/src/shared/gameOutcome.ts` reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Victory,
    Defeat,
    Draw,
    Unknown,
}

fn parse_outcome(outcome: &str) -> Outcome {
    match outcome.to_ascii_uppercase().as_str() {
        "WIN" | "VICTORY" => Outcome::Victory,
        "LOSS" | "DEFEAT" => Outcome::Defeat,
        "DRAW" | "MUTUAL_DRAW" => Outcome::Draw,
        _ => Outcome::Unknown,
    }
}

/// One team's result: a victory anywhere in the team wins, then a draw, then
/// a defeat (`teamOutcome`). The server stores an outcome per army, so a
/// team-mate who died in a won game is still recorded as a defeat.
fn team_outcome(members: &[Member]) -> Outcome {
    let kinds: Vec<Outcome> = members
        .iter()
        .map(|member| parse_outcome(&member.outcome))
        .collect();
    [Outcome::Victory, Outcome::Draw, Outcome::Defeat]
        .into_iter()
        .find(|kind| kinds.contains(kind))
        .unwrap_or(Outcome::Unknown)
}

/// Every team's result in order, observers unknown (`gameTeamOutcomes`).
/// When every seated player of two or more teams is recorded as defeated the
/// game was a draw: that is how the server stores one.
pub(super) fn team_outcomes(teams: &[Team]) -> Vec<Outcome> {
    let seated: Vec<&Team> = teams.iter().filter(|team| team.id >= 0).collect();
    let all_defeated = seated.len() >= 2
        && seated.iter().all(|team| {
            !team.members.is_empty()
                && team
                    .members
                    .iter()
                    .all(|member| parse_outcome(&member.outcome) == Outcome::Defeat)
        });
    teams
        .iter()
        .map(|team| match team.id {
            id if id < 0 => Outcome::Unknown,
            _ if all_defeated => Outcome::Draw,
            _ => team_outcome(&team.members),
        })
        .collect()
}

/// A side's name in a roster: observers, the players of a game with one
/// side, or the team by its number.
fn team_label(id: i32, playing: usize) -> String {
    if id < 0 {
        t("replays.roster.observers")
    } else if playing == 1 {
        t(if id == 1 {
            "replays.roster.freeForAll"
        } else {
            "replays.roster.players"
        })
    } else if id > 1 {
        t_args("replays.live.team", &[("team", &(id - 1).to_string())])
    } else {
        t("replays.roster.unassigned")
    }
}

/// The winner for a list row with results shown (`replayWinner`): the
/// winning players of a game with one side, else the winning teams, else
/// "Draw".
pub(super) fn winner_summary(replay: &VaultReplay) -> Option<String> {
    winner_of(vault_lineup(replay))
}

fn winner_of(teams: Vec<Team>) -> Option<String> {
    let teams: Vec<Team> = teams.into_iter().filter(|team| team.id >= 0).collect();
    let winner = |names: Vec<String>| {
        (!names.is_empty())
            .then(|| t_args("replays.vault.winner", &[("winner", &names.join(", "))]))
    };
    if let [team] = teams.as_slice() {
        let names = team
            .members
            .iter()
            .filter(|member| parse_outcome(&member.outcome) == Outcome::Victory)
            .map(|member| member.name.clone())
            .collect();
        if let Some(line) = winner(names) {
            return Some(line);
        }
    }
    let outcomes = team_outcomes(&teams);
    if teams.len() > 1 {
        let names = teams
            .iter()
            .zip(&outcomes)
            .filter(|(_, outcome)| **outcome == Outcome::Victory)
            .map(|(team, _)| team_label(team.id, teams.len()))
            .collect();
        if let Some(line) = winner(names) {
            return Some(line);
        }
    }
    outcomes
        .contains(&Outcome::Draw)
        .then(|| t("replays.roster.draw"))
}

/// A short muted value with its meaning on hover.
fn labelled(id: SharedString, value: String, label: String, colors: &Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .text_color(colors.muted)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
        })
        .child(value)
}

pub(super) fn counts(teams: &[Team]) -> (usize, usize) {
    teams
        .iter()
        .filter(|team| team.id >= 0)
        .fold((0, 0), |(groups, players), team| {
            (groups + 1, players + team.members.len())
        })
}

/// Exactly two competing teams and no observers: laid out as a symmetric
/// matchup (`ReplayDetailRoster`'s `data-layout="versus"`).
pub(super) fn is_versus(teams: &[Team]) -> bool {
    teams.len() == 2 && teams.iter().all(|team| team.id >= 0)
}

/// Exactly one competing team (with or without observers):
/// `ReplayDetailRoster`'s `data-sole-team="true"`.
pub(super) fn is_sole_team(teams: &[Team]) -> bool {
    teams.iter().filter(|team| team.id >= 0).count() == 1
}

/// Resolve a player's nickname colour matching `usePlayerStyle` in
/// `ui/src/shared/components/nameColors.tsx`.
pub(in crate::views) fn player_name_color(state: &AppState, name: &str, colors: &Tokens) -> Hsla {
    if name.is_empty() {
        return colors.text;
    }
    let chat = &state.settings.chat;
    if let Some(color) = chat
        .name_colors
        .players
        .iter()
        .find(|(login, _)| login.eq_ignore_ascii_case(name))
        .and_then(|(_, value)| hex_color(value))
    {
        return color;
    }
    if let Some(self_name) = state.auth.player.as_ref().map(|p| p.name.as_str()) {
        if name.eq_ignore_ascii_case(self_name) {
            if let Some(color) = hex_color(&chat.name_colors.self_color) {
                return color;
            }
        }
    }
    if state.social.is_friend(name) {
        return hex_color(&chat.name_colors.friends).unwrap_or_else(|| colors.color("friend"));
    }
    if state.social.is_foe(name) {
        return hex_color(&chat.name_colors.foes).unwrap_or_else(|| colors.color("foe"));
    }
    if chat.colored_names {
        return colors.nick_color(name);
    }
    colors.text
}

#[derive(Clone)]
pub(super) struct PlayerActions {
    pub core: Entity<Core>,
    pub replay_id: Option<i32>,
    pub close_replay: bool,
}

#[derive(Clone)]
struct PlayerTarget {
    name: String,
    actions: PlayerActions,
}

impl PlayerTarget {
    fn is_lookup_pending(&self, cx: &App) -> bool {
        self.actions.core.read(cx).read(|state| {
            let online = state.social.player(&self.name).is_some();
            if online {
                return false;
            }
            let in_contacts = state.social.contacts.entries.iter().any(|entry| {
                entry
                    .login
                    .as_deref()
                    .is_some_and(|login| login.eq_ignore_ascii_case(&self.name))
            });
            if in_contacts {
                return false;
            }
            !state
                .social
                .login_lookups
                .iter()
                .any(|item| item.login.eq_ignore_ascii_case(&self.name))
        })
    }

    /// Build the full shared player context menu (`UserMenu.tsx` / `usePlayerMenu.tsx`).
    fn build_menu(&self, mut menu: PopupMenu, cx: &App) -> PopupMenu {
        let core = &self.actions.core;
        let name = self.name.as_str();
        let close_replay = self.actions.close_replay;
        let replay_id = self.actions.replay_id;

        let (
            id,
            online_id,
            lookup_needed,
            lookup_not_found,
            is_self,
            chat_connected,
            friend,
            foe,
            muted,
            in_party,
            may_invite,
            owns_party,
            game,
        ) = core.read(cx).read(|state| {
            let self_name = if state.chat.username.is_empty() {
                state
                    .auth
                    .player
                    .as_ref()
                    .map_or("", |player| player.name.as_str())
            } else {
                &state.chat.username
            };
            let online_id = state.social.player(name).map(|player| player.id);
            let lookup = state
                .social
                .login_lookups
                .iter()
                .rev()
                .find(|item| item.login.eq_ignore_ascii_case(name));
            let contact_id = state
                .social
                .contacts
                .entries
                .iter()
                .find(|entry| {
                    entry
                        .login
                        .as_deref()
                        .is_some_and(|login| login.eq_ignore_ascii_case(name))
                })
                .map(|entry| entry.player_id);
            let id = online_id
                .or(contact_id)
                .or_else(|| lookup.and_then(|item| item.id));
            let lookup_not_found = id.is_none() && lookup.is_some_and(|item| item.id.is_none());
            let owner = state.lobby.party.owner_id;
            let own_id = state.auth.player.as_ref().map(|player| player.id);
            let game =
                crate::directory::game_for(&state.lobby.games, &state.lobby.live_games, name)
                    .map(|(game, live)| (game.clone(), live));
            (
                id,
                online_id,
                id.is_none() && lookup.is_none(),
                lookup_not_found,
                !self_name.is_empty() && name.eq_ignore_ascii_case(self_name),
                state.chat.status == ChatStatus::Connected,
                state.social.is_friend(name),
                state.social.is_foe(name),
                state
                    .settings
                    .chat
                    .muted_players
                    .iter()
                    .any(|login| login.eq_ignore_ascii_case(name)),
                online_id.is_some_and(|pid| {
                    state
                        .lobby
                        .party
                        .members
                        .iter()
                        .any(|member| member.player_id == pid)
                }),
                owner.is_none() || owner == own_id,
                own_id.is_some() && owner == own_id,
                game,
            )
        });

        if lookup_needed {
            core.read(cx).dispatch(SocialCommand::LookUpLogin {
                login: name.to_owned(),
            });
        }

        // View profile
        {
            let core = core.clone();
            let login = name.to_owned();
            menu = menu.item(PopupMenuItem::new(t("chat.menu.viewProfile")).on_click(
                move |_, window, cx| {
                    if close_replay {
                        window.close_dialog(cx);
                    }
                    player_card::open(&core, id, login.clone(), None, window, cx);
                },
            ));
        }

        // Private message
        if !is_self {
            let core = core.clone();
            let login = name.to_owned();
            menu = menu.item(
                PopupMenuItem::new(t("chat.menu.privateMessage"))
                    .disabled(!chat_connected)
                    .on_click(move |_, window, cx| {
                        if close_replay {
                            window.close_dialog(cx);
                        }
                        let core = core.read(cx);
                        core.dispatch(ChatCommand::JoinChannel {
                            channel: login.clone(),
                        });
                        core.dispatch(ChatCommand::SelectChannel {
                            channel: login.clone(),
                        });
                        core.dispatch(NavCommand::Select { tab: Tab::Chat });
                    }),
            );
        }

        // Copy username
        {
            let login = name.to_owned();
            menu = menu.item(PopupMenuItem::new(t("chat.menu.copyUsername")).on_click(
                move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(login.clone()));
                },
            ));
        }

        // Activity & account utilities: Join/Watch, View replays, Edit note
        let has_account = !lookup_not_found;
        let has_middle = (online_id.is_some() && game.is_some()) || has_account;
        if has_middle {
            menu = menu.separator();
        }
        if online_id.is_some() {
            if let Some((game, live)) = game {
                let core = core.clone();
                let key = if live {
                    "chat.menu.watchLive"
                } else {
                    "chat.menu.joinGame"
                };
                menu = menu.item(PopupMenuItem::new(t(key)).on_click(move |_, window, cx| {
                    if close_replay {
                        window.close_dialog(cx);
                    }
                    if live {
                        core.read(cx)
                            .dispatch(ReplayCommand::WatchLive(LiveReplayTarget {
                                uid: game.id,
                                mod_name: game.mod_name.clone(),
                                map: game.map.clone(),
                            }));
                    } else {
                        crate::views::play::join_progress::remember_join_request(game.id);
                        core.read(cx).dispatch(LobbyCommand::Join {
                            id: game.id,
                            password: None,
                            replace_mods: false,
                        });
                    }
                }));
            }
        }
        if has_account {
            let replays_core = core.clone();
            let login = name.to_owned();
            menu = menu.item(PopupMenuItem::new(t("chat.menu.viewReplays")).on_click(
                move |_, window, cx| {
                    if close_replay {
                        window.close_dialog(cx);
                    }
                    let core = replays_core.read(cx);
                    core.dispatch(NavCommand::SelectReplaysSection {
                        section: ReplaysSection::Online,
                    });
                    core.dispatch(NavCommand::Select { tab: Tab::Replays });
                    core.dispatch(ReplayCommand::SearchVault {
                        query: Box::new(ReplayQuery {
                            player: login.clone(),
                            exact_player: true,
                            ..ReplayQuery::default()
                        }),
                    });
                },
            ));
            let note_core = core.clone();
            let note_login = name.to_owned();
            menu = menu.item(
                PopupMenuItem::new(t("chat.menu.editNote"))
                    .disabled(id.is_none())
                    .on_click(move |_, window, cx| {
                        if let Some(pid) = id {
                            open_player_note_dialog(
                                &note_core,
                                pid,
                                note_login.clone(),
                                window,
                                cx,
                            );
                        }
                    }),
            );
        }

        // Social & party actions
        if !is_self {
            let can_invite = online_id.is_some() && !in_party && may_invite;
            let can_kick = online_id.is_some() && in_party && owns_party;
            if can_invite || can_kick || has_account || muted {
                menu = menu.separator();
            }
            if let Some(pid) = online_id.filter(|_| can_invite) {
                let core = core.clone();
                menu = menu.item(PopupMenuItem::new(t("chat.menu.inviteToParty")).on_click(
                    move |_, _, cx| {
                        core.read(cx)
                            .dispatch(LobbyCommand::InviteToParty { player_id: pid });
                    },
                ));
            }
            if has_account {
                for (relation, current, add, remove) in [
                    (
                        Relation::Friend,
                        friend,
                        "chat.menu.addFriend",
                        "chat.menu.removeFriend",
                    ),
                    (
                        Relation::Foe,
                        foe,
                        "chat.menu.addFoe",
                        "chat.menu.removeFoe",
                    ),
                ] {
                    let core = core.clone();
                    let login = name.to_owned();
                    menu = menu.item(
                        PopupMenuItem::new(t(if current { remove } else { add }))
                            .disabled(id.is_none())
                            .on_click(move |_, _, cx| {
                                if let Some(pid) = id {
                                    core.read(cx).dispatch(SocialCommand::SetRelation {
                                        player_id: pid,
                                        login: login.clone(),
                                        relation,
                                        member: !current,
                                    });
                                }
                            }),
                    );
                }
            }
            if muted {
                let core = core.clone();
                let login = name.to_owned();
                menu = menu.item(PopupMenuItem::new(t("chat.menu.unmute")).on_click(
                    move |_, _, cx| {
                        core.read(cx).dispatch(SettingsCommand::SetListMember {
                            list: PreferenceList::MutedPlayers,
                            value: login.clone(),
                            member: false,
                        });
                    },
                ));
            }
            if let Some(pid) = online_id.filter(|_| can_kick) {
                let core = core.clone();
                menu = menu.item(PopupMenuItem::new(t("chat.menu.kickFromParty")).on_click(
                    move |_, _, cx| {
                        core.read(cx)
                            .dispatch(LobbyCommand::KickPartyMember { player_id: pid });
                    },
                ));
            }
            if has_account {
                menu = menu.separator();
                let core = core.clone();
                let login = name.to_owned();
                menu = menu.item(PopupMenuItem::new(t("chat.menu.reportPlayer")).on_click(
                    move |_, window, cx| {
                        if close_replay {
                            window.close_dialog(cx);
                        }
                        if let Some(pid) = id {
                            crate::reporting::open_report(&core, pid, login.clone(), replay_id, cx);
                        } else {
                            crate::reporting::open_report_by_login(
                                &core,
                                login.clone(),
                                replay_id,
                                cx,
                            );
                        }
                    },
                ));
            }
        }

        menu
    }
}

struct PlayerMenuState {
    trigger: FocusHandle,
    menu: Option<Entity<PopupMenu>>,
    _dismiss: Option<Subscription>,
    _social: Option<Subscription>,
}

impl PlayerMenuState {
    fn show(&mut self, target: &PlayerTarget, window: &mut Window, cx: &mut Context<Self>) {
        let trigger = self.trigger.clone();
        let pending_before = target.is_lookup_pending(cx);
        let menu = PopupMenu::build(window, cx, |menu, _, cx| {
            target.build_menu(menu.action_context(trigger), cx)
        });
        menu.focus_handle(cx).focus(window, cx);
        self._dismiss =
            Some(
                cx.subscribe_in(&menu, window, |state, _, _: &DismissEvent, _, cx| {
                    state.close();
                    cx.notify();
                }),
            );
        self._social = pending_before.then(|| {
            let sub_core = target.actions.core.clone();
            let target = target.clone();
            cx.subscribe_in(
                &sub_core,
                window,
                move |state, _, event: &StateChanged, window, cx| {
                    if event.touches(Slice::Social) && state.menu.is_some() {
                        state.show(&target, window, cx);
                    }
                },
            )
        });
        self.menu = Some(menu);
        cx.notify();
    }

    fn toggle(&mut self, target: &PlayerTarget, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            self.close();
            cx.notify();
        } else {
            self.show(target, window, cx);
        }
    }

    fn close(&mut self) {
        self.menu = None;
        self._dismiss = None;
        self._social = None;
    }
}

/// Interactive player trigger that opens the full shared player menu on left-click,
/// right-click, keyboard activation, or screen-reader invoke without button chrome
/// or a dropdown caret. Matches `.replay-player-identity.replay-player-link`.
#[derive(IntoElement)]
struct PlayerMenuTrigger {
    id: SharedString,
    target: PlayerTarget,
    tooltip: String,
    aria_label: String,
    detail: bool,
    /// Leading elements before the name (avatar, faction/observer marker, flag).
    leading: Vec<AnyElement>,
    /// Player login text and its resolved nickname colour.
    name: String,
    name_color: Hsla,
    /// Optional inline suffix inside `.replay-player-name-group` (alias, rating).
    trailing: Vec<AnyElement>,
}

impl RenderOnce for PlayerMenuTrigger {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| PlayerMenuState {
            trigger: cx.focus_handle(),
            menu: None,
            _dismiss: None,
            _social: None,
        });
        let menu = state.read(cx).menu.clone();
        let trigger = state.read(cx).trigger.clone();
        let colors = tokens(cx);
        let ring = colors.accent;
        let radius = colors.radius("sm");
        let hover_bg = colors.surface_hover;
        let group_name = SharedString::from(format!("{}-group", self.id));
        let trigger_id = SharedString::from(format!("{}-btn", self.id));

        let open_target = self.target.clone();
        let click_state = state.clone();
        let click_target = self.target.clone();
        let confirm_state = state.clone();
        let confirm_target = self.target.clone();
        let key_state = state.clone();
        let key_target = self.target.clone();
        let a11y_state = state.clone();
        let a11y_target = self.target.clone();
        let tooltip = self.tooltip;
        let aria_label = self.aria_label;
        let detail = self.detail;
        let leading = self.leading;
        let name = self.name;
        let name_color = self.name_color;
        let trailing = self.trailing;

        let popup = Popover::new(self.id)
            .anchor(Anchor::BottomLeft)
            .mouse_button(MouseButton::Right)
            .open(menu.is_some())
            .min_w_0()
            .when(detail, |popover| popover.flex_1())
            .on_open_change(move |open, window, cx| {
                state.update(cx, |state, cx| {
                    if *open {
                        state.show(&open_target, window, cx);
                    } else {
                        state.close();
                        cx.notify();
                    }
                });
            })
            .trigger_with(move |menu_open, _, _| {
                let mut name_el = div()
                    .min_w_0()
                    .truncate()
                    .text_color(name_color)
                    .group_hover(group_name.clone(), |style| style.underline())
                    .when(menu_open, |style| style.underline())
                    .child(name);
                if !detail {
                    name_el = name_el.text_size(px(12.));
                }
                let name_group = if detail {
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_baseline()
                        .gap(px(6.))
                        .overflow_hidden()
                        .child(name_el)
                        .children(trailing)
                } else {
                    div().flex().min_w_0().overflow_hidden().child(name_el)
                };
                let tip = tooltip.clone();
                div()
                    .id(trigger_id)
                    .group(group_name)
                    .role(Role::Button)
                    .aria_label(aria_label)
                    .track_focus(&trigger)
                    .tab_index(0)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .when(detail, |el| el.w_full().h(px(24.)).gap(px(8.)))
                    .when(!detail, |el| el.max_w_full().h(px(20.)))
                    .rounded(radius)
                    .when(menu_open && !detail, |el| el.bg(hover_bg))
                    .focus_visible(move |style| style.border_1().border_color(ring))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .on_click(move |_, window, cx| {
                        click_state.update(cx, |state, cx| state.toggle(&click_target, window, cx));
                        cx.stop_propagation();
                    })
                    .on_action(move |_: &Confirm, window, cx| {
                        confirm_state
                            .update(cx, |state, cx| state.show(&confirm_target, window, cx));
                        cx.stop_propagation();
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = &event.keystroke;
                        if (!key.modifiers.modified()
                            && matches!(
                                key.key.as_str(),
                                "enter" | "space" | "context-menu" | "menu"
                            ))
                            || (key.key == "f10" && key.modifiers.shift)
                        {
                            key_state.update(cx, |state, cx| state.show(&key_target, window, cx));
                            cx.stop_propagation();
                        }
                    })
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
                        a11y_state.update(cx, |state, cx| state.show(&a11y_target, window, cx));
                    })
                    .children(leading)
                    .child(name_group)
                    .into_any_element()
            });
        if let Some(menu) = menu {
            popup
                .track_focus(&menu.focus_handle(cx))
                .content(move |_, _, _| menu)
        } else {
            popup
        }
    }
}

/// Modal dialog for editing a player's private note from the player menu
/// (`PlayerNoteModal` in `ui/src/shared/components/PlayerNoteEditor.tsx`).
struct PlayerNoteDialog {
    core: Entity<Core>,
    player_id: i32,
    login: String,
    input: Entity<TextareaState>,
    _subscription: Subscription,
}

fn open_player_note_dialog(
    core: &Entity<Core>,
    player_id: i32,
    login: String,
    window: &mut Window,
    cx: &mut App,
) {
    let initial = core.read(cx).read(|state| {
        state
            .settings
            .social
            .note_for(player_id)
            .map(|entry| entry.note.clone())
            .unwrap_or_default()
    });
    let view = cx.new(|cx| {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(4)
                .placeholder(t("playerCard.note.placeholder"))
                .default_value(initial)
        });
        let subscription = cx.subscribe_in(&input, window, |_, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        PlayerNoteDialog {
            core: core.clone(),
            player_id,
            login,
            input,
            _subscription: subscription,
        }
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        let colors = tokens(cx);
        dialog
            .centered()
            .width(px(440.))
            .p(colors.space(4))
            .bg(colors.surface)
            .border_color(colors.border)
            .rounded(colors.radius("lg"))
            .child(view.clone())
    });
}

impl Render for PlayerNoteDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let value = self.input.read(cx).value().to_string();
        let length = value.trim().chars().count();
        let over = length > PLAYER_NOTE_CHARACTER_LIMIT;
        let title = t_args("playerCard.note.label", &[("login", &self.login)]);
        let save_label = t(if value.trim().is_empty() {
            "playerCard.note.remove"
        } else {
            "playerCard.note.save"
        });
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(title.clone()),
            )
            .child(Textarea::new(&self.input).bg(colors.bg).aria_label(title))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(colors.space(2))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(if over {
                                colors.color("error-text")
                            } else {
                                colors.muted
                            })
                            .child(format!("{length} / {PLAYER_NOTE_CHARACTER_LIMIT}")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(colors.space(2))
                            .child(
                                crate::controls::button("player-note-clear")
                                    .small()
                                    .ghost()
                                    .disabled(value.is_empty())
                                    .label(crate::i18n::label("playerCard.note.clear"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.input.update(cx, |state, cx| {
                                            state.set_value("", window, cx);
                                        });
                                        cx.notify();
                                    })),
                            )
                            .child(
                                crate::controls::button("player-note-cancel")
                                    .small()
                                    .label(crate::i18n::label("playerCard.note.cancel"))
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                crate::controls::button("player-note-save")
                                    .small()
                                    .primary()
                                    .disabled(over)
                                    .label(save_label)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let note = this.input.read(cx).value().to_string();
                                        if note.trim().chars().count()
                                            <= PLAYER_NOTE_CHARACTER_LIMIT
                                        {
                                            this.core.read(cx).dispatch(
                                                SettingsCommand::SetPlayerNote {
                                                    player_id: this.player_id,
                                                    login: this.login.clone(),
                                                    note,
                                                },
                                            );
                                            window.close_dialog(cx);
                                        }
                                    })),
                            ),
                    ),
            )
    }
}

fn player_action_title(name: &str, alias: Option<&str>) -> String {
    let base = t_args("replays.roster.playerActions", &[("name", name)]);
    if let Some(alias) = alias.filter(|alias| !alias.eq_ignore_ascii_case(name)) {
        format!(
            "{base} ({})",
            t_args("replays.roster.playedAs", &[("name", alias)])
        )
    } else {
        base
    }
}

fn format_signed(value: i32) -> String {
    if value > 0 {
        format!("+{value}")
    } else if value < 0 {
        value.to_string()
    } else {
        "0".into()
    }
}

pub(super) fn render(
    mut teams: Vec<Team>,
    detail: bool,
    results: bool,
    actions: Option<PlayerActions>,
    core: &Core,
    cx: &App,
) -> Div {
    let colors = tokens(cx).clone();
    core.read(|state| {
        let show_flags = state.settings.appearance.replay_flags;
        for player in teams.iter_mut().flat_map(|team| &mut team.members) {
            if !show_flags {
                player.country = None;
            }
            if player.ai {
                player.name_color = Some(colors.muted);
                continue;
            }
            player.name_color = Some(player_name_color(state, &player.name, &colors));
            if !show_flags && !detail {
                continue;
            }
            let needs_country = show_flags && player.country.as_deref().is_none_or(str::is_empty);
            let needs_avatar = detail && player.avatar_tooltip.as_deref().is_none_or(str::is_empty);
            if !(needs_country || needs_avatar) {
                continue;
            }
            if let Some(profile) = state.social.player(&player.name) {
                if needs_country && !profile.country.is_empty() {
                    player.country = Some(profile.country.clone());
                }
                if needs_avatar && !profile.avatar_url.is_empty() {
                    if player.avatar_url.as_deref().is_none_or(str::is_empty) {
                        player.avatar_url = Some(profile.avatar_url.clone());
                        player.avatar_tooltip = Some(profile.avatar_tooltip.clone());
                    } else if player.avatar_url.as_deref() == Some(profile.avatar_url.as_str()) {
                        player.avatar_tooltip = Some(profile.avatar_tooltip.clone());
                    }
                }
            }
        }
    });
    if detail {
        render_detail(teams, results, actions, &colors, cx)
    } else {
        render_card(teams, results, actions, &colors, cx)
    }
}

/// Detail modal lineup: `ReplayDetailRoster` with `titlesAbove` (`online-replays.css`).
fn render_detail(
    teams: Vec<Team>,
    results: bool,
    actions: Option<PlayerActions>,
    colors: &Tokens,
    cx: &App,
) -> Div {
    let playing = teams.iter().filter(|team| team.id >= 0).count();
    let sole = playing == 1;
    let is_single_team = teams.len() == 1;
    let versus = is_versus(&teams);
    let outcomes = if results {
        team_outcomes(&teams)
    } else {
        vec![Outcome::Unknown; teams.len()]
    };
    let shows_avatar = |member: &Member| {
        member
            .avatar_url
            .as_deref()
            .is_some_and(|url| !url.is_empty())
    };
    let any_versus_avatar = versus && teams.iter().flat_map(|t| &t.members).any(shows_avatar);

    let columns: Vec<Div> = teams
        .into_iter()
        .zip(outcomes)
        .enumerate()
        .map(|(ix, (team, outcome))| {
            let observer = team.id < 0;
            let ffa = sole && team.id == 1;
            let label = team_label(team.id, playing);
            let avatar_slot = if versus {
                any_versus_avatar
            } else {
                team.members.iter().any(shows_avatar)
            };
            let combined = (!observer && !is_single_team)
                .then(|| {
                    team.members
                        .iter()
                        .filter_map(|member| member.rating)
                        .reduce(i32::saturating_add)
                })
                .flatten()
                .map(|rating| {
                    t_args(
                        "lobby.browser.teamRating",
                        &[("rating", &rating.to_string())],
                    )
                });
            let team_id = team.id;

            // `.replay-team-outcome`: team-level badge beside the heading.
            let outcome_badge = (results && !observer && !ffa).then(|| {
                let (key, fg, bg, border) = match outcome {
                    Outcome::Victory => (
                        "replays.roster.victory",
                        colors.color("ok-text"),
                        colors.ok.opacity(0.12),
                        colors.ok.opacity(0.25),
                    ),
                    Outcome::Defeat => (
                        "replays.roster.defeat",
                        colors.color("error-text"),
                        colors.error.opacity(0.12),
                        colors.error.opacity(0.25),
                    ),
                    Outcome::Draw => (
                        "replays.roster.draw",
                        colors.muted,
                        colors.surface,
                        colors.border,
                    ),
                    Outcome::Unknown => (
                        "replays.roster.unknownResult",
                        colors.muted,
                        colors.surface,
                        colors.border,
                    ),
                };
                div()
                    .flex_none()
                    .h(px(22.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .rounded(colors.radius("sm"))
                    .border_1()
                    .border_color(border)
                    .bg(bg)
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(fg)
                    .child(t(key).to_uppercase())
            });

            let right_aligned = versus && ix == 0;
            // `.replay-detail-team-heading`: sits above the team card. In a
            // two-team matchup the first team's heading aligns to its right
            // edge so both team names meet at the centre divider, with any
            // outcome badge on the outer side.
            let heading_text = div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .min_w_0()
                .when(right_aligned, |col| col.items_end())
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight(650.))
                        .line_height(relative(1.2))
                        .text_color(colors.text)
                        .child(label),
                )
                .children(combined.map(|rating| {
                    labelled(
                        SharedString::from(format!("team-rating-{team_id}")),
                        rating,
                        t("replays.roster.combinedRating"),
                        colors,
                    )
                    .text_size(px(12.))
                }));
            let heading = {
                let row = div()
                    .flex()
                    .items_center()
                    .gap(colors.space(3))
                    .min_h(px(38.))
                    .px(px(2.));
                if right_aligned {
                    row.justify_end()
                        .children(outcome_badge)
                        .child(heading_text)
                } else {
                    row.justify_start()
                        .child(heading_text)
                        .children(outcome_badge)
                }
            };

            let tint = (results && !observer && !ffa)
                .then_some(outcome)
                .and_then(|outcome| match outcome {
                    Outcome::Victory => Some(colors.ok),
                    Outcome::Defeat => Some(colors.error),
                    _ => None,
                });
            let per_player = results && !observer && ffa;
            let is_split = (is_single_team || sole) && team.members.len() > 4;
            let rows: Vec<Stateful<Div>> = team
                .members
                .into_iter()
                .enumerate()
                .map(|(player_ix, mut member)| {
                    let key = format!("{team_id}-{player_ix}");
                    let won = per_player && parse_outcome(&member.outcome) == Outcome::Victory;
                    member.avatar_slot = avatar_slot;
                    render_detail_member(
                        member,
                        &key,
                        observer,
                        results,
                        won,
                        actions.as_ref(),
                        colors,
                        cx,
                    )
                })
                .collect();

            let roster = if is_split {
                let half = rows.len().div_ceil(2);
                let mut iter = rows.into_iter();
                let left: Vec<_> = iter.by_ref().take(half).collect();
                let right: Vec<_> = iter.collect();
                div()
                    .flex()
                    .items_start()
                    .gap(colors.space(3))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .max_w(px(420.))
                            .flex()
                            .flex_col()
                            .children(left),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .max_w(px(420.))
                            .flex()
                            .flex_col()
                            .children(right),
                    )
            } else {
                div()
                    .flex()
                    .flex_col()
                    // As wide as one half of a split list, so a lone lineup's
                    // slots stay beside the names.
                    .when(sole, |list| list.max_w(px(420.)))
                    .children(rows)
            };

            let card = div()
                .min_w_0()
                .p(colors.space(3))
                .rounded(colors.radius("md"))
                .border_1()
                .border_color(colors.border)
                .bg(colors.surface_raised)
                .when_some(tint, |panel, tint| {
                    panel
                        .border_color(tint.opacity(0.4))
                        .bg(colors.surface_raised.blend(tint.opacity(0.04)))
                })
                .child(roster);

            div()
                .flex_1()
                .min_w(px(if sole { 0. } else { 230. }))
                .flex()
                .flex_col()
                .gap(colors.space(3))
                .child(heading)
                .child(card)
        })
        .collect();

    if versus {
        let mut iter = columns.into_iter();
        let left = iter.next();
        let right = iter.next();
        // `.replay-detail-teams[data-titles-above="true"][data-layout="versus"]`:
        // a 30 px gap carrying a thin vertical rule from headings to cards.
        let divider = div()
            .flex_none()
            .w(px(30.))
            .self_stretch()
            .flex()
            .justify_center()
            .child(div().w(px(1.)).h_full().bg(colors.border));
        div()
            .flex()
            .items_stretch()
            .children(left)
            .child(divider)
            .children(right)
    } else if sole {
        div()
            .flex()
            .flex_col()
            .gap(colors.space(4))
            .children(columns)
    } else {
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap_x(colors.space(3))
            .gap_y(colors.space(4))
            .children(columns)
    }
}

/// One row inside `.replay-detail-team`: `.replay-detail-player`.
#[allow(clippy::too_many_arguments)]
fn render_detail_member(
    member: Member,
    key: &str,
    observer: bool,
    results: bool,
    won: bool,
    actions: Option<&PlayerActions>,
    colors: &Tokens,
    cx: &App,
) -> Stateful<Div> {
    let name_color = member.name_color.unwrap_or(colors.text);
    let mut leading: Vec<AnyElement> = Vec::new();
    if member.avatar_slot {
        let url = member.avatar_url.filter(|url| !url.is_empty());
        let tooltip = member.avatar_tooltip.filter(|tooltip| !tooltip.is_empty());
        leading.push(
            div()
                .id(SharedString::from(format!("replay-avatar-{key}")))
                .flex_none()
                .w(px(36.))
                .h(px(18.))
                .rounded(colors.radius("sm"))
                .overflow_hidden()
                .when_some(url.as_ref().and(tooltip), |slot, tooltip| {
                    slot.tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tooltip.clone())
                            .build(window, cx)
                    })
                })
                .children(url.map(|url| crate::avatar::avatar(url, 36., 18.)))
                .into_any_element(),
        );
    }
    if observer {
        let label = t("replays.roster.observer");
        leading.push(
            div()
                .id(SharedString::from(format!("player-observer-{key}")))
                .role(Role::Image)
                .aria_label(label.clone())
                .flex_none()
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(colors.muted)
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                })
                .child(crate::theme::icon("eye").size(px(18.)))
                .into_any_element(),
        );
    } else if let Some(icon) = member
        .faction
        .and_then(|id| super::analysis::icons::faction_icon(id, px(18.), cx))
    {
        leading.push(div().flex_none().child(icon).into_any_element());
    } else {
        // `.replay-player-faction-empty`: keeps names aligned when faction is missing.
        leading.push(div().size(px(18.)).flex_none().into_any_element());
    }
    if let Some(country) = member.country {
        if let Some(flag) = crate::flags::flag(&country) {
            let label = crate::countries::country_label(&country);
            leading.push(
                div()
                    .id(SharedString::from(format!("replay-country-{key}")))
                    .role(Role::Image)
                    .aria_label(label.clone())
                    .flex_none()
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                    })
                    .child(img(flag).size(px(16.)).object_fit(ObjectFit::Contain))
                    .into_any_element(),
            );
        }
    }

    let alias = member
        .alias
        .as_deref()
        .filter(|alias| !alias.eq_ignore_ascii_case(&member.name));
    let mut trailing: Vec<AnyElement> = Vec::new();
    if let Some(alias) = alias {
        let hint = t_args("replays.roster.playedAs", &[("name", alias)]);
        trailing.push(
            div()
                .id(SharedString::from(format!("player-alias-{key}")))
                .max_w(px(120.))
                .truncate()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.muted)
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
                })
                .child(format!("({alias})"))
                .into_any_element(),
        );
    }
    if let Some(rating) = member.rating {
        trailing.push(
            labelled(
                SharedString::from(format!("player-rating-{key}")),
                format!("({rating})"),
                t("replays.roster.rating"),
                colors,
            )
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .into_any_element(),
        );
    }

    let identity: AnyElement =
        if let Some(actions) = actions.filter(|_| !member.ai && !member.name.trim().is_empty()) {
            let tip = player_action_title(&member.name, alias);
            PlayerMenuTrigger {
                id: SharedString::from(format!("replay-player-actions-{key}")),
                target: PlayerTarget {
                    name: member.name.clone(),
                    actions: actions.clone(),
                },
                tooltip: tip.clone(),
                aria_label: tip,
                detail: true,
                leading,
                name: member.name,
                name_color,
                trailing,
            }
            .into_any_element()
        } else {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h(px(24.))
                .items_center()
                .gap(px(8.))
                .children(leading)
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_baseline()
                        .gap(px(6.))
                        .overflow_hidden()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(name_color)
                                .child(member.name),
                        )
                        .children(trailing),
                )
                .into_any_element()
        };

    // `.replay-player-stats`: lobby slot badge and (when results are shown) rating change.
    let mut stats: Vec<AnyElement> = Vec::new();
    if !observer {
        if let Some(slot) = member.start_spot.filter(|slot| *slot > 0) {
            let label = t_args("replays.roster.slot", &[("slot", &slot.to_string())]);
            let hint = t("replays.roster.slotHint");
            stats.push(
                div()
                    .id(SharedString::from(format!("player-slot-{key}")))
                    .flex_none()
                    .px(px(5.))
                    .py(px(2.))
                    .rounded(colors.radius("sm"))
                    .border_1()
                    .border_color(colors.border)
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.muted)
                    .whitespace_nowrap()
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(window, cx)
                    })
                    .child(label)
                    .into_any_element(),
            );
        }
        if results {
            if let Some(change) = member.rating_change {
                let tone = match change.signum() {
                    1 => colors.color("ok-text"),
                    -1 => colors.color("error-text"),
                    _ => colors.muted,
                };
                stats.push(
                    labelled(
                        SharedString::from(format!("player-change-{key}")),
                        format_signed(change),
                        t("replays.roster.ratingChange"),
                        colors,
                    )
                    .min_w(px(28.))
                    .flex()
                    .justify_end()
                    .text_size(px(12.))
                    .font_weight(FontWeight(650.))
                    .text_color(tone)
                    .into_any_element(),
                );
            }
        }
    }

    let hover_bg = colors.surface_hover;
    div()
        .id(SharedString::from(format!("replay-detail-player-{key}")))
        .flex()
        .min_w_0()
        .h(px(30.))
        .px(px(6.))
        .items_center()
        .justify_between()
        .gap(colors.space(3))
        .rounded(colors.radius("sm"))
        .text_size(px(13.))
        .when(won, |row| row.bg(colors.ok.opacity(0.12)))
        .hover(move |row| row.bg(hover_bg))
        .child(identity)
        .when(!stats.is_empty(), |row| {
            row.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap(px(10.))
                    .min_w(px(44.))
                    .h(px(24.))
                    .children(stats),
            )
        })
}

/// Compact roster inside a replay card (`ReplayCardRoster`).
fn render_card(
    teams: Vec<Team>,
    results: bool,
    actions: Option<PlayerActions>,
    colors: &Tokens,
    cx: &App,
) -> Div {
    let playing = teams.iter().filter(|team| team.id >= 0).count();
    let outcomes = if results {
        team_outcomes(&teams)
    } else {
        vec![Outcome::Unknown; teams.len()]
    };
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(colors.space(2))
        .children(teams.into_iter().zip(outcomes).map(|(team, outcome)| {
            let observer = team.id < 0;
            let label = team_label(team.id, playing);
            let sole = playing == 1;
            let tint = (results && !observer && !sole)
                .then_some(outcome)
                .and_then(|outcome| match outcome {
                    Outcome::Victory => Some(colors.ok),
                    Outcome::Defeat => Some(colors.error),
                    _ => None,
                });
            let per_player = results && !observer && sole;
            let count = (playing > 1).then(|| {
                crate::i18n::t_count(
                    if observer {
                        "replays.roster.observerCount"
                    } else {
                        "replays.detail.playerCount"
                    },
                    team.members.len() as i64,
                )
            });
            let team_id = team.id;
            div()
                .flex_1()
                .min_w(px(130.))
                .flex()
                .flex_col()
                .gap(colors.space(1))
                .rounded(colors.radius("sm"))
                .when(results && !observer, |panel| {
                    panel
                        .px(colors.space(2))
                        .py(colors.space(1))
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.surface_raised)
                })
                .when_some(tint, |panel, tint| {
                    panel
                        .border_color(tint.opacity(0.4))
                        .bg(colors.surface_raised.blend(tint.opacity(0.04)))
                })
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(colors.space(2))
                        .pb(px(4.))
                        .mb(px(2.))
                        .border_b_1()
                        .border_color(colors.border)
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(colors.space(1))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(colors.muted)
                                        .child(label.to_uppercase()),
                                )
                                .children(count.map(|count| {
                                    div()
                                        .text_size(px(11.))
                                        .text_color(colors.muted)
                                        .child(count)
                                })),
                        ),
                )
                .children(team.members.into_iter().enumerate().map(|(ix, member)| {
                    let key = format!("card-{team_id}-{ix}");
                    let won = per_player && parse_outcome(&member.outcome) == Outcome::Victory;
                    render_card_member(
                        member,
                        &key,
                        observer,
                        results,
                        actions.as_ref(),
                        colors,
                        cx,
                    )
                    .when(won, |row| {
                        row.mx(px(-4.))
                            .px(px(4.))
                            .rounded(colors.radius("sm"))
                            .bg(colors.ok.opacity(0.12))
                    })
                }))
        }))
}

fn render_card_member(
    member: Member,
    key: &str,
    observer: bool,
    results: bool,
    actions: Option<&PlayerActions>,
    colors: &Tokens,
    cx: &App,
) -> Div {
    let name_color = member.name_color.unwrap_or(colors.text);
    let faction = member
        .faction
        .filter(|_| !observer)
        .and_then(|id| super::analysis::icons::faction_icon(id, px(16.), cx));
    let mut stats: Vec<Stateful<Div>> = Vec::new();
    if let Some(rating) = member.rating {
        stats.push(labelled(
            SharedString::from(format!("player-rating-{key}")),
            rating.to_string(),
            t("replays.roster.rating"),
            colors,
        ));
    }
    if results && !observer {
        if let Some(change) = member.rating_change {
            let tone = match change.signum() {
                1 => colors.color("ok-text"),
                -1 => colors.color("error-text"),
                _ => colors.muted,
            };
            stats.push(
                labelled(
                    SharedString::from(format!("player-change-{key}")),
                    format_signed(change),
                    t("replays.roster.ratingChange"),
                    colors,
                )
                .text_color(tone)
                .font_weight(FontWeight::SEMIBOLD),
            );
        }
    }
    let alias = member
        .alias
        .as_deref()
        .filter(|alias| !alias.eq_ignore_ascii_case(&member.name));
    div()
        .flex()
        .min_w_0()
        .min_h(px(22.))
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .when(observer, |row| {
            let label = t("replays.roster.observer");
            row.child(
                div()
                    .id(SharedString::from(format!("player-observer-{key}")))
                    .role(Role::Image)
                    .aria_label(label.clone())
                    .flex_none()
                    .text_color(colors.muted)
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                    })
                    .child(crate::theme::icon("eye").size(px(13.))),
            )
        })
        .children(faction.map(|icon| div().flex_none().child(icon)))
        .children(member.country.and_then(|country| {
            let flag = crate::flags::flag(&country)?;
            let label = crate::countries::country_label(&country);
            Some(
                div()
                    .id(SharedString::from(format!("replay-country-{key}")))
                    .role(Role::Image)
                    .aria_label(label.clone())
                    .flex_none()
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                    })
                    .child(img(flag).size(px(16.)).object_fit(ObjectFit::Contain)),
            )
        }))
        .child(div().min_w_0().flex_1().flex().gap(colors.space(1)).child(
            if let Some(actions) = actions.filter(|_| !member.ai && !member.name.trim().is_empty())
            {
                let tip = player_action_title(&member.name, alias);
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .child(PlayerMenuTrigger {
                        id: SharedString::from(format!("replay-player-actions-{key}")),
                        target: PlayerTarget {
                            name: member.name.clone(),
                            actions: actions.clone(),
                        },
                        tooltip: tip.clone(),
                        aria_label: tip,
                        detail: false,
                        leading: Vec::new(),
                        name: member.name,
                        name_color,
                        trailing: Vec::new(),
                    })
                    .into_any_element()
            } else {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(name_color)
                    .child(member.name)
                    .into_any_element()
            },
        ))
        .children(stats)
}

#[cfg(test)]
mod tests {
    use faf_domain::state::replays::LocalReplayTeam;

    use super::{merge_local, team_outcomes, winner_of, Member, Outcome, Team};
    use crate::i18n::{t, t_args};

    fn side(id: i32, players: &[(&str, &str)]) -> Team {
        Team {
            id,
            members: players
                .iter()
                .map(|(name, outcome)| Member {
                    name: (*name).into(),
                    outcome: (*outcome).into(),
                    ..Member::default()
                })
                .collect(),
        }
    }

    #[test]
    fn a_team_wins_when_any_member_won_and_observers_have_no_result() {
        let teams = vec![
            side(2, &[("A", "VICTORY"), ("B", "DEFEAT")]),
            side(3, &[("C", "DEFEAT"), ("D", "DEFEAT")]),
            side(-1, &[("Watcher", "")]),
        ];
        assert_eq!(
            team_outcomes(&teams),
            [Outcome::Victory, Outcome::Defeat, Outcome::Unknown]
        );
        let team = t_args("replays.live.team", &[("team", "1")]);
        assert_eq!(
            winner_of(teams),
            Some(t_args("replays.vault.winner", &[("winner", &team)]))
        );
    }

    #[test]
    fn everyone_defeated_on_two_sides_is_a_draw_but_an_unknown_result_is_not() {
        let drawn = vec![side(2, &[("A", "DEFEAT")]), side(3, &[("B", "DEFEAT")])];
        assert_eq!(team_outcomes(&drawn), [Outcome::Draw, Outcome::Draw]);
        assert_eq!(winner_of(drawn), Some(t("replays.roster.draw")));
        let unrated = vec![side(2, &[("A", "DEFEAT")]), side(3, &[("B", "")])];
        assert_eq!(team_outcomes(&unrated), [Outcome::Defeat, Outcome::Unknown]);
        assert_eq!(winner_of(unrated), None);
    }

    #[test]
    fn a_free_for_all_names_its_winning_players() {
        let teams = vec![side(
            1,
            &[("A", "DEFEAT"), ("B", "VICTORY"), ("C", "DEFEAT")],
        )];
        assert_eq!(
            winner_of(teams),
            Some(t_args("replays.vault.winner", &[("winner", "B")]))
        );
    }
    use faf_domain::state::replays::{LocalReplay, LocalReplayPlayer, LocalReplayStatus};

    #[test]
    fn replay_roster_enriches_renamed_players_and_keeps_local_ai() {
        let local = LocalReplay {
            path: "test.fafreplay".into(),
            file_name: "test.fafreplay".into(),
            uid: Some(42),
            map: String::new(),
            mod_name: "faf".into(),
            title: String::new(),
            recorder: String::new(),
            start_time: None,
            duration_seconds: None,
            modified_time: 1,
            file_size_bytes: 100,
            num_players: 2,
            average_rating: None,
            sim_mods: Vec::new(),
            status: LocalReplayStatus::Complete,
            watchable: true,
            game_version: None,
            teams: vec![LocalReplayTeam {
                team: "3".into(),
                players: vec![
                    LocalReplayPlayer {
                        name: "OldName".into(),
                        faction: Some(3),
                        rating: Some(1500),
                        ai: false,
                        country: Some("de".into()),
                        start_spot: Some(5),
                    },
                    LocalReplayPlayer {
                        name: "AI".into(),
                        faction: Some(1),
                        rating: None,
                        ai: true,
                        country: None,
                        start_spot: Some(6),
                    },
                ],
            }],
        };
        let mut teams = vec![Team {
            id: 2,
            members: vec![Member {
                name: "NewName".into(),
                rating: Some(1500),
                ..Member::default()
            }],
        }];
        merge_local(&mut teams, Some(&local));
        assert_eq!(teams[0].members.len(), 2);
        let human = &teams[0].members[0];
        assert_eq!(human.name, "NewName");
        assert_eq!(human.alias.as_deref(), Some("OldName"));
        assert_eq!(human.faction, Some(3));
        assert_eq!(human.start_spot, Some(5));
        assert_eq!(human.country.as_deref(), Some("de"));
        assert!(teams[0].members[1].ai);
    }
}
