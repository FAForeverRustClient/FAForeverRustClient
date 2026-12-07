//! The window's type scale, matched to the web client's.
//!
//! GPUI Component sizes its controls in rems and sets the window's rem to the
//! theme's font size. With the client's 14 px body that made every kit
//! control an eighth smaller than the web client's: button and menu text at
//! 12.25 px instead of 14, a medium button 28 px tall instead of 32. The web
//! client keeps the browser's 16 px rem and sets 14 px on the body.
//!
//! This plugin does the same. It runs after the kit's own root plugin, so its
//! rem wins: 16 px for the 14 px body, scaled with the compact density's 13 px.
//! The window's text is pinned to the body size, so text that sets no size of
//! its own stays at 14 px (13 compact) while the kit's `text_sm` (0.875 rem)
//! lands on the body size and its heights and paddings on the web's. The
//! line height is the web body's 1.45 too.

use gpui_kit::*;

use crate::theme::tokens;

/// The browser's rem over the web client's 14 px body.
const REM_PER_BODY: f32 = 16. / 14.;

/// The web body's `line-height`.
const LINE_HEIGHT: f32 = 1.45;

/// The rem for a body text size.
pub fn rem_for(body: Pixels) -> Pixels {
    body * REM_PER_BODY
}

/// The body text size as a rem length, for the few elements that used the
/// kit's `text_base` (one rem) to mean "body text" when the rem was the body.
pub fn body() -> Rems {
    rems(1. / REM_PER_BODY)
}

/// Registered once after `gpui_kit::init`, before any window opens.
pub fn install(cx: &mut App) {
    base::Root::register_plugin::<TextScale>(cx, |_, _| TextScale);
}

pub struct TextScale;

impl Render for TextScale {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

impl base::RootPlugin for TextScale {
    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.set_rem_size(rem_for(tokens(cx).font_size));
    }

    fn style(&self, surface: &mut Stateful<Div>, _window: &mut Window, cx: &mut App) {
        let body = tokens(cx).font_size;
        let text = &mut surface.style().text;
        text.font_size = Some(body.into());
        // The web body's line height; GPUI's default is the golden ratio,
        // which made every line box a tenth taller than the web client's.
        text.line_height = Some(relative(LINE_HEIGHT));
    }
}

#[cfg(test)]
mod tests {
    use super::{px, rem_for, REM_PER_BODY};

    #[test]
    fn the_kits_small_text_lands_on_the_body_size() {
        for body in [14., 13.] {
            let rem = rem_for(px(body));
            // `text_sm` is 0.875 rem.
            assert!((f32::from(rem) * 0.875 - body).abs() < 0.001);
            assert!((f32::from(rem) * body_ratio() - body).abs() < 0.001);
        }
        // A medium kit button (2 rem) is the web's 32 px.
        assert!((f32::from(rem_for(px(14.))) * 2. - 32.).abs() < 0.001);
    }

    fn body_ratio() -> f32 {
        1. / REM_PER_BODY
    }
}
