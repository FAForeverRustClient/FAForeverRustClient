//! The Units tab. The web client embeds the community unit database
//! (`ui/src/features/units/UnitsView.tsx`); the native client does not embed
//! web pages (see the News tab for why), so this tab says what the page is and
//! opens it in the system browser. Keep the constructor's signature:
//! `views::build` calls it.

use gpui_kit::*;

use crate::core::Core;
use crate::views::news::ExternalPage;

const UNIT_DATABASE_URL: &str = "https://unitdb.faforever.com/#/";

pub struct UnitsView {
    _core: Entity<Core>,
}

impl UnitsView {
    pub fn new(core: Entity<Core>, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self { _core: core }
    }
}

impl Render for UnitsView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        ExternalPage::new("units", "units.frameTitle", UNIT_DATABASE_URL)
    }
}
