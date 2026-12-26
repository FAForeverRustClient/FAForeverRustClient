//! Back and forward through the places the client has shown (issue 840), as
//! `navHistory.ts` and `useNavigationInput.ts`: the mouse's side buttons, a
//! right-button drag, Alt+Left/Right, a back key, and Ctrl+Tab through the
//! tabs. Each but Alt+Left/Right can be switched off in Settings > General.

use std::time::{Duration, Instant};

use faf_domain::state::settings::NavigationBackKey;
use faf_domain::state::{
    MapsSection, ModsSection, NavCommand, NavState, ReplaysSection, SettingsSection, Tab,
};
use gpui_kit::{Keystroke, Pixels, Point};

/// A tab, and for the tabs that have sections, the section: going from the
/// map vault to the generator is a step like going from Replays to Chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Tab(Tab),
    Maps(MapsSection),
    Mods(ModsSection),
    Replays(ReplaysSection),
    Settings(SettingsSection),
}

impl Place {
    pub fn of(nav: &NavState) -> Self {
        match nav.active_tab {
            Tab::Maps => Self::Maps(nav.maps_section),
            Tab::Mods => Self::Mods(nav.mods_section),
            Tab::Replays => Self::Replays(nav.replays_section),
            Tab::Settings => Self::Settings(nav.settings_section),
            tab => Self::Tab(tab),
        }
    }

    /// What takes the client there: the tab, then its section.
    pub fn commands(self) -> impl Iterator<Item = NavCommand> {
        let (tab, section) = match self {
            Self::Tab(tab) => (tab, None),
            Self::Maps(section) => (Tab::Maps, Some(NavCommand::SelectMapsSection { section })),
            Self::Mods(section) => (Tab::Mods, Some(NavCommand::SelectModsSection { section })),
            Self::Replays(section) => (
                Tab::Replays,
                Some(NavCommand::SelectReplaysSection { section }),
            ),
            Self::Settings(section) => (
                Tab::Settings,
                Some(NavCommand::SelectSettingsSection { section }),
            ),
        };
        std::iter::once(NavCommand::Select { tab }).chain(section)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Back,
    Forward,
}

/// How far back the history reaches; older places drop off its start.
const LIMIT: usize = 50;

/// How long a step of our own may take to arrive before it is given up on.
const PENDING: Duration = Duration::from_secs(1);

pub struct NavHistory {
    past: Vec<Place>,
    ahead: Vec<Place>,
    current: Place,
    /// A step taken here, on its way through the core: the places it passes
    /// through (the tab first, then its section) are not visits.
    pending: Option<(Place, Instant)>,
}

impl NavHistory {
    pub fn new(start: Place) -> Self {
        Self {
            past: Vec::new(),
            ahead: Vec::new(),
            current: start,
            pending: None,
        }
    }

    /// The client shows `place`. A new place is a step, which ends any way
    /// forward.
    pub fn visit(&mut self, place: Place) {
        if let Some((target, at)) = self.pending {
            if at.elapsed() < PENDING {
                if target == place {
                    self.pending = None;
                }
                return;
            }
            self.pending = None;
        }
        if self.current == place {
            return;
        }
        self.past.push(self.current);
        if self.past.len() > LIMIT {
            self.past.remove(0);
        }
        self.ahead.clear();
        self.current = place;
    }

    /// One step back or forward, or `None` at the end. The current place
    /// moves along.
    pub fn step(&mut self, step: Step) -> Option<Place> {
        let (from, to) = match step {
            Step::Back => (&mut self.past, &mut self.ahead),
            Step::Forward => (&mut self.ahead, &mut self.past),
        };
        let next = from.pop()?;
        to.push(self.current);
        self.current = next;
        self.pending = Some((next, Instant::now()));
        Some(next)
    }
}

/// The tab one place along `order` from `from`, wrapping at both ends.
pub fn cycle_tab(order: &[Tab], from: Tab, step: Step) -> Option<Tab> {
    let count = order.len();
    let Some(index) = order.iter().position(|tab| *tab == from) else {
        return order.first().copied();
    };
    let next = match step {
        Step::Back => (index + count - 1) % count,
        Step::Forward => (index + 1) % count,
    };
    order.get(next).copied()
}

/// Horizontal travel that makes a right-button drag a gesture.
const GESTURE_MIN: f32 = 80.;

/// Which way a right-button drag points, if it is a gesture at all: mostly
/// sideways, and far enough that a click with a shaky hand is not one.
pub fn gesture(from: Point<Pixels>, to: Point<Pixels>) -> Option<Step> {
    let (dx, dy) = (f32::from(to.x - from.x), f32::from(to.y - from.y));
    if dx.abs() < GESTURE_MIN || dy.abs() > dx.abs() / 2. {
        return None;
    }
    Some(if dx < 0. { Step::Back } else { Step::Forward })
}

/// Alt+Left and Alt+Right.
pub fn arrow_step(key: &Keystroke) -> Option<Step> {
    let modifiers = key.modifiers;
    if !modifiers.alt || modifiers.control || modifiers.platform {
        return None;
    }
    match key.key.as_str() {
        "left" => Some(Step::Back),
        "right" => Some(Step::Forward),
        _ => None,
    }
}

/// Ctrl+Tab and Ctrl+Shift+Tab.
pub fn tab_step(key: &Keystroke) -> Option<Step> {
    let modifiers = key.modifiers;
    if key.key != "tab" || !modifiers.control || modifiers.alt || modifiers.platform {
        return None;
    }
    Some(if modifiers.shift {
        Step::Back
    } else {
        Step::Forward
    })
}

/// Whether `key` is the chosen back key, pressed on its own.
pub fn is_back_key(key: &Keystroke, chosen: NavigationBackKey) -> bool {
    let name = match chosen {
        NavigationBackKey::Escape => "escape",
        NavigationBackKey::Backspace => "backspace",
        NavigationBackKey::None => return false,
    };
    key.key == name && !key.modifiers.modified()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{point, px};
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    const NEWS: Place = Place::Tab(Tab::News);
    const CHAT: Place = Place::Tab(Tab::Chat);
    const VAULT: Place = Place::Maps(MapsSection::Vault);
    const INSTALLED: Place = Place::Maps(MapsSection::Installed);

    /// A step whose arrival has been seen.
    fn step(history: &mut NavHistory, step: Step) -> Option<Place> {
        let place = history.step(step)?;
        history.visit(place);
        Some(place)
    }

    #[test]
    fn steps_back_through_the_places_visited_and_forward_again() {
        let mut history = NavHistory::new(NEWS);
        for place in [CHAT, VAULT, INSTALLED] {
            history.visit(place);
        }
        assert_eq!(step(&mut history, Step::Back), Some(VAULT));
        assert_eq!(step(&mut history, Step::Back), Some(CHAT));
        assert_eq!(step(&mut history, Step::Forward), Some(VAULT));
        assert_eq!(step(&mut history, Step::Forward), Some(INSTALLED));
        assert_eq!(step(&mut history, Step::Forward), None);
    }

    #[test]
    fn forgets_the_way_forward_once_somewhere_new_is_visited() {
        let mut history = NavHistory::new(NEWS);
        history.visit(CHAT);
        step(&mut history, Step::Back);
        history.visit(VAULT);
        assert_eq!(step(&mut history, Step::Forward), None);
        assert_eq!(step(&mut history, Step::Back), Some(NEWS));
        assert_eq!(step(&mut history, Step::Back), None);
    }

    #[test]
    fn places_passed_through_on_a_step_are_not_visits() {
        let mut history = NavHistory::new(VAULT);
        history.visit(CHAT);
        assert_eq!(history.step(Step::Back), Some(VAULT));
        // The tab arrives with the section it last had, then the section.
        history.visit(INSTALLED);
        history.visit(VAULT);
        assert_eq!(step(&mut history, Step::Forward), Some(CHAT));
    }

    #[test]
    fn staying_in_place_is_no_step() {
        let mut history = NavHistory::new(NEWS);
        history.visit(NEWS);
        assert_eq!(history.step(Step::Back), None);
    }

    #[test]
    fn ctrl_tab_wraps_around_both_ends() {
        let order = [Tab::News, Tab::Chat, Tab::Play];
        assert_eq!(cycle_tab(&order, Tab::Play, Step::Forward), Some(Tab::News));
        assert_eq!(cycle_tab(&order, Tab::News, Step::Back), Some(Tab::Play));
        assert_eq!(
            cycle_tab(&order, Tab::Replays, Step::Forward),
            Some(Tab::News)
        );
    }

    #[test]
    fn a_drag_is_a_gesture_only_when_long_and_mostly_sideways() {
        let drag =
            |x: f32, y: f32| gesture(point(px(200.), px(200.)), point(px(200. + x), px(200. + y)));
        assert_eq!(drag(-120., 10.), Some(Step::Back));
        assert_eq!(drag(150., -20.), Some(Step::Forward));
        assert_eq!(drag(40., 0.), None);
        assert_eq!(drag(-120., 90.), None);
    }
}
