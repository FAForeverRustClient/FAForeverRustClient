//! What the update notice, the gate and What's new show, from the state:
//! the rules of `UpdateNotice.tsx`, `useGatedUpdate.ts`,
//! `useUpdateGameplay.ts` and `WhatsNewDialog.tsx`, apart from any view.

use faf_domain::state::{
    AppState, AuthMode, AuthStatus, ClientRelease, ClientReleaseNotesStatus, ClientUpdateStatus,
    JoinState, LessonLaunch, MatchmakingState, ReplayStatus, TutorialLaunchStatus,
};

use super::whats_new::{sections, Section};

/// Everything the three need, copied from the state on every change to it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    pub signed_in: bool,
    pub status: ClientUpdateStatus,
    /// Install was asked for while the last game was still finishing.
    pub install_waiting: bool,
    pub current_version: String,
    pub overdue: bool,
    /// Settings, General, automatic updates.
    pub automatic: bool,
    /// The release the notice is about (`ClientUpdateState::banner_release`).
    pub banner: Option<ClientRelease>,
    /// The release that gates the client (`ClientUpdateState::required_release`),
    /// before the player's deferral and a running game are taken into account.
    pub required: Option<ClientRelease>,
    /// A game on its way or running, as far as updates go (`useUpdateGameplay`).
    pub playing: bool,
    /// Whether the client's own Changelog can show the notice's release: its
    /// notes are in, and the session can open the tab (`canOpenClientRelease`).
    pub notes_in_client: bool,
    pub whats_new: WhatsNew,
    /// A join, a matchmaker search or a replay, which hold What's new back
    /// (`gameActive` in `WhatsNewDialog.tsx`).
    pub game_for_whats_new: bool,
}

/// The What's new popup's part of the state.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum WhatsNew {
    /// Nothing waits to be seen, or its notes are not in yet.
    #[default]
    Nothing,
    /// The notes are in and list no changes: dismissed without a popup.
    Empty(String),
    /// The running build's changes, by section; at least one.
    Show {
        version: String,
        sections: Vec<Section>,
    },
}

impl Model {
    pub fn from_state(state: &AppState) -> Self {
        let update = &state.client_update;
        let banner = update.banner_release().cloned();
        let notes_in_client = banner.as_ref().is_some_and(|release| {
            state.auth.mode != AuthMode::Offline
                && update
                    .notes
                    .iter()
                    .any(|note| note.version == release.version)
        });
        let whats_new = match (&update.whats_new, &update.notes_status) {
            (Some(version), ClientReleaseNotesStatus::Ready) => {
                let listed = update
                    .notes
                    .iter()
                    .find(|note| &note.version == version)
                    .map(|note| sections(&note.blocks))
                    .unwrap_or_default();
                if listed.is_empty() {
                    // No changes listed, or no notes for this build at all:
                    // nothing to show, so it is dismissed, as the web client does.
                    WhatsNew::Empty(version.clone())
                } else {
                    WhatsNew::Show {
                        version: version.clone(),
                        sections: listed,
                    }
                }
            }
            _ => WhatsNew::Nothing,
        };
        let joining = !matches!(
            state.lobby.join,
            JoinState::Idle | JoinState::Failed { .. } | JoinState::LaunchFailed { .. }
        );
        let searching = !matches!(
            state.lobby.matchmaking,
            MatchmakingState::Idle | MatchmakingState::Cancelled { .. }
        );
        let lesson = matches!(
            state.training.lesson_launch,
            LessonLaunch::Preparing { .. } | LessonLaunch::Playing { .. }
        );
        let tutorial = matches!(
            state.tutorials.launch,
            TutorialLaunchStatus::Preparing { .. }
        );
        let watching = matches!(
            state.replays.status,
            ReplayStatus::Connecting { .. } | ReplayStatus::Playing { .. }
        );
        Self {
            signed_in: state.auth.status == AuthStatus::LoggedIn,
            status: update.status.clone(),
            install_waiting: update.install_waiting,
            current_version: update.current_version.clone(),
            overdue: update.overdue,
            automatic: state.settings.updates.automatic,
            banner,
            required: update.required_release().cloned(),
            playing: joining || searching || lesson || tutorial,
            notes_in_client,
            whats_new,
            game_for_whats_new: joining || searching || watching,
        }
    }

    /// The release the gate stands for, if it stands: not during a game, and
    /// not for the release the player chose to go on without this session.
    pub fn gated(&self, deferred: Option<&str>) -> Option<&ClientRelease> {
        if !self.signed_in || self.playing {
            return None;
        }
        self.required
            .as_ref()
            .filter(|release| Some(release.version.as_str()) != deferred)
    }

    /// Whether the notice shows: a release to show, no game, no gate, and
    /// automatic updates on unless the release is overdue.
    pub fn notice_visible(&self, deferred: Option<&str>) -> bool {
        self.signed_in
            && self.banner.is_some()
            && !self.playing
            && self.gated(deferred).is_none()
            && (self.automatic || self.overdue)
    }

    /// The What's new popup, when it is due: never over a required update,
    /// whether or not its gate is up, and never during a game.
    pub fn whats_new_due(&self) -> Option<(&str, &[Section])> {
        if !self.signed_in || self.required.is_some() || self.game_for_whats_new {
            return None;
        }
        match &self.whats_new {
            WhatsNew::Show { version, sections } => Some((version.as_str(), sections.as_slice())),
            _ => None,
        }
    }

    /// The install is held until the last game has finished saving.
    pub fn waiting(&self) -> bool {
        matches!(self.status, ClientUpdateStatus::Ready { .. }) && self.install_waiting
    }
}

/// Whether the installer closes and reopens the client (`installerCopy.ts`).
pub fn installer_restarts_client(release: &ClientRelease) -> bool {
    let name = release.asset_name.to_ascii_lowercase();
    name.ends_with(".exe") || name.ends_with(".msi")
}

/// The notice's label for a status (`stateLabel` in `UpdateNotice.tsx`).
pub fn notice_label_key(status: &ClientUpdateStatus, restarts: bool) -> &'static str {
    match status {
        ClientUpdateStatus::Ready { .. } if restarts => "updates.updateAndReopen",
        ClientUpdateStatus::Ready { .. } => "updates.notice.install",
        ClientUpdateStatus::Installing if restarts => "updates.updating",
        ClientUpdateStatus::Installing => "updates.notice.closeToFinish",
        ClientUpdateStatus::Failed { .. } => "updates.notice.failed",
        ClientUpdateStatus::Downloading { .. } => "updates.notice.downloadingUnknown",
        _ => "updates.notice.available",
    }
}

/// The gate's status line for a status, without its arguments (`describe` in
/// `UpdateGate.tsx`); `None` where the installer's size goes instead. A
/// failure shows its reason.
pub fn gate_status_key(status: &ClientUpdateStatus, restarts: bool) -> Option<&'static str> {
    match status {
        ClientUpdateStatus::Downloading { .. } if status.percent().is_some() => {
            Some("updates.progress.percent")
        }
        ClientUpdateStatus::Downloading { .. } => Some("updates.progress.indeterminate"),
        ClientUpdateStatus::Ready { .. } if restarts => Some("updates.readyToReopen"),
        ClientUpdateStatus::Ready { .. } => Some("updates.ready"),
        ClientUpdateStatus::Installing if restarts => Some("updates.updating"),
        ClientUpdateStatus::Installing => Some("updates.required.closeToFinish"),
        _ => None,
    }
}

/// Installer bytes, in the vault's units (`installerSize.ts`); empty when
/// unknown.
pub fn format_size(bytes: u32) -> String {
    if bytes == 0 {
        return String::new();
    }
    let megabytes = f64::from(bytes) / (1024.0 * 1024.0);
    if megabytes >= 1.0 {
        format!("{megabytes:.1} MB")
    } else {
        format!("{} KB", (f64::from(bytes) / 1024.0).round().max(1.0))
    }
}

/// A release page the browser may open: HTTPS only (`optionalHttpsUrl`).
pub fn https_url(url: &str) -> Option<String> {
    let url = url.trim();
    url.strip_prefix("https://")
        .filter(|rest| !rest.is_empty())
        .map(|_| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use faf_domain::protocol::changelog::{ChangelogBlock, ChangelogListItem, ChangelogSpan};
    use faf_domain::state::ClientReleaseNotes;

    fn release(version: &str, asset: &str) -> ClientRelease {
        ClientRelease {
            version: version.into(),
            notes_url: format!("https://example.com/releases/{version}"),
            download_url: format!("https://example.com/{asset}"),
            asset_name: asset.into(),
            size_bytes: 40 * 1024 * 1024,
            pre_release: false,
            published_at: String::new(),
        }
    }

    fn signed_in_with(release: ClientRelease) -> AppState {
        let mut state = AppState::default();
        state.auth.status = AuthStatus::LoggedIn;
        state.settings.updates.automatic = true;
        state.client_update.release = Some(release);
        state.client_update.status = ClientUpdateStatus::Available;
        state
    }

    fn note(version: &str, blocks: Vec<ChangelogBlock>) -> ClientReleaseNotes {
        ClientReleaseNotes {
            version: version.into(),
            published_at: None,
            pre_release: false,
            notes_url: String::new(),
            blocks,
            required: false,
        }
    }

    fn list(text: &str) -> ChangelogBlock {
        ChangelogBlock::List {
            items: vec![ChangelogListItem {
                ordinal: None,
                spans: vec![ChangelogSpan::Text(text.into())],
                change: None,
                children: Vec::new(),
            }],
        }
    }

    #[test]
    fn the_notice_shows_an_available_release_and_hides_during_a_game() {
        let mut state = signed_in_with(release("1.2.0", "setup.msi"));
        assert!(Model::from_state(&state).notice_visible(None));

        state.lobby.matchmaking = MatchmakingState::Searching {
            queue_names: vec!["ladder1v1".into()],
        };
        assert!(!Model::from_state(&state).notice_visible(None));
    }

    #[test]
    fn without_automatic_updates_only_an_overdue_release_shows() {
        let mut state = signed_in_with(release("1.2.0", "setup.msi"));
        state.settings.updates.automatic = false;
        assert!(!Model::from_state(&state).notice_visible(None));
        state.client_update.overdue = true;
        // Overdue and installable: the gate stands, not the notice.
        let model = Model::from_state(&state);
        assert!(model.gated(None).is_some());
        assert!(!model.notice_visible(None));
        // Gone on without it: the notice is what is left.
        assert!(model.notice_visible(Some("1.2.0")));
    }

    #[test]
    fn a_dismissed_release_has_no_notice() {
        let mut state = signed_in_with(release("1.2.0", "setup.msi"));
        state.client_update.dismissed_version = "1.2.0".into();
        assert!(!Model::from_state(&state).notice_visible(None));
    }

    #[test]
    fn the_gate_waits_for_the_game_and_ignores_another_version_deferred() {
        let mut state = signed_in_with(release("1.2.0", "setup.msi"));
        state.client_update.overdue = true;
        let model = Model::from_state(&state);
        assert!(model.gated(Some("1.1.0")).is_some());

        state.lobby.join = JoinState::InGame;
        assert!(Model::from_state(&state).gated(None).is_none());
    }

    #[test]
    fn a_release_without_an_installer_never_gates() {
        let mut lone = release("1.2.0", "notes.txt");
        lone.download_url = String::new();
        let mut state = signed_in_with(lone);
        state.client_update.overdue = true;
        assert!(Model::from_state(&state).gated(None).is_none());
    }

    #[test]
    fn whats_new_shows_listed_changes_and_dismisses_empty_notes() {
        let mut state = AppState::default();
        state.auth.status = AuthStatus::LoggedIn;
        state.client_update.whats_new = Some("1.2.0".into());
        state.client_update.notes = vec![note("1.2.0", vec![list("Faster start")])];
        // Not read yet: nothing to decide.
        assert_eq!(Model::from_state(&state).whats_new, WhatsNew::Nothing);

        state.client_update.notes_status = ClientReleaseNotesStatus::Ready;
        let model = Model::from_state(&state);
        let (version, sections) = model.whats_new_due().expect("due");
        assert_eq!(version, "1.2.0");
        assert_eq!(sections.len(), 1);

        state.replays.status = ReplayStatus::Playing { uid: None };
        assert!(Model::from_state(&state).whats_new_due().is_none());

        state.client_update.notes = vec![note("1.2.0", Vec::new())];
        assert_eq!(
            Model::from_state(&state).whats_new,
            WhatsNew::Empty("1.2.0".into())
        );
    }

    #[test]
    fn whats_new_waits_behind_a_required_update() {
        let mut state = signed_in_with(release("1.3.0", "setup.msi"));
        state.client_update.overdue = true;
        state.client_update.whats_new = Some("1.2.0".into());
        state.client_update.notes_status = ClientReleaseNotesStatus::Ready;
        state.client_update.notes = vec![note("1.2.0", vec![list("Faster start")])];
        assert!(Model::from_state(&state).whats_new_due().is_none());
    }

    #[test]
    fn labels_follow_the_status_and_the_installer() {
        let ready = ClientUpdateStatus::Ready {
            path: String::new(),
        };
        assert_eq!(notice_label_key(&ready, true), "updates.updateAndReopen");
        assert_eq!(notice_label_key(&ready, false), "updates.notice.install");
        assert_eq!(
            notice_label_key(&ClientUpdateStatus::Available, true),
            "updates.notice.available"
        );
        let unknown = ClientUpdateStatus::Downloading {
            received_bytes: 10,
            total_bytes: 0,
        };
        assert_eq!(
            gate_status_key(&unknown, true),
            Some("updates.progress.indeterminate")
        );
        assert_eq!(gate_status_key(&ClientUpdateStatus::Available, true), None);
        assert!(installer_restarts_client(&release("1.0.0", "Setup.EXE")));
        assert!(!installer_restarts_client(&release(
            "1.0.0",
            "client.AppImage"
        )));
    }

    #[test]
    fn sizes_and_links_read_as_the_web_client_has_them() {
        assert_eq!(format_size(0), "");
        assert_eq!(format_size(300), "1 KB");
        assert_eq!(format_size(40 * 1024 * 1024), "40.0 MB");
        assert_eq!(
            https_url(" https://example.com/r "),
            Some("https://example.com/r".into())
        );
        assert_eq!(https_url("http://example.com"), None);
        assert_eq!(https_url("https://"), None);
    }
}
