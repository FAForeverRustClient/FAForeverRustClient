//! The client's checkbox, drawn as the web client draws its own
//! (`input[type="checkbox"]` in `ui/src/styles.css`): a 16 px box with the
//! surface behind it, a 1.5 px strong border that takes the muted colour under
//! the pointer, and a 10 px tick in the accent's contrast colour.
//!
//! The kit's checkbox takes the text fields' faint border and a thin tick, and
//! has no way to change either, so the control here stands on the unstyled
//! `base::Checkbox` instead. That one brings the keyboard, the focus order
//! and what a screen reader hears.
//!
//! The web client's checkbox labels (`.toolbar-check`, `.option-check`,
//! `.check-field`, `.chat-toggle`) are 12 px in the muted colour; the search
//! panels' (`.search-panel-check`) are 12 px in the text colour.
//!
//! The label sits in a line box of 1.35. Where Inter is not installed the
//! client draws in the system font (Segoe UI on Windows), whose letters reach
//! about 1.33 times the size; a lower box cut the bottoms off g, p and y.

use std::rc::Rc;

use gpui_kit::base;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Disableable;
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::{tick, tokens};

/// The web client's checkbox label size.
const LABEL_SIZE: f32 = 12.;
/// The box, and the tick inside it.
const BOX: f32 = 16.;
const TICK: f32 = 10.;
/// The box's native margins, which the web client keeps: its labels were
/// spaced around them.
const MARGIN_LEFT: f32 = 4.;
const MARGIN_RIGHT: f32 = 3.;

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    style: StyleRefinement,
    children: Vec<AnyElement>,
    name: Option<SharedString>,
    tooltip: Option<SharedString>,
    checked: bool,
    disabled: bool,
    on_click: Option<ChangeHandler>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            style: StyleRefinement::default(),
            children: Vec::new(),
            name: None,
            tooltip: None,
            checked: false,
            disabled: false,
            on_click: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// What a screen reader announces. Needed wherever the box is drawn
    /// without `text_label` or `search_panel_label`, which set it.
    pub fn accessibility_label(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Called with the value asked for; the owner stores it and redraws.
    pub fn on_click(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// The visible label, which is also what a screen reader announces: 12 px,
    /// muted.
    pub fn text_label(self, cx: &App, label: impl Into<SharedString>) -> Self {
        let color = tokens(cx).muted;
        self.gap(px(MARGIN_RIGHT + 7.))
            .pl(px(MARGIN_LEFT))
            .labelled(label.into(), color)
    }

    /// A label in a vault or replay search panel: 12 px, text colour.
    pub fn search_panel_label(self, cx: &App, label: impl Into<SharedString>) -> Self {
        let colors = tokens(cx);
        self.px(colors.space(1))
            .min_h(px(34.))
            .labelled(label.into(), colors.text)
    }

    fn labelled(self, label: SharedString, color: Hsla) -> Self {
        self.accessibility_label(label.clone()).child(
            div()
                .text_size(px(LABEL_SIZE))
                .line_height(relative(1.35))
                .text_color(color)
                .child(label),
        )
    }
}

impl Styled for Checkbox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Checkbox {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Disableable for Checkbox {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let (checked, disabled) = (self.checked, self.disabled);
        let focus = window
            .use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let group = SharedString::from(format!("checkbox-{}", self.id));

        let mark = div()
            .id("mark")
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(px(BOX))
            .rounded(px(4.))
            .border(px(1.5))
            .map(|mark| {
                if checked {
                    mark.bg(colors.accent).border_color(colors.accent)
                } else {
                    mark.bg(colors.surface)
                        .border_color(colors.border_strong)
                        .when(!disabled, |mark| {
                            mark.group_hover(group.clone(), |mark| mark.border_color(colors.muted))
                        })
                }
            })
            // The web's 2 px outline, 2 px off the box.
            .when(focused, |mark| {
                mark.shadow(vec![ring(colors.bg, 2.), ring(colors.accent, 4.)])
            })
            .when(checked, |mark| {
                mark.child(tick().size(px(TICK)).text_color(colors.accent_contrast))
            });

        let mut row = base::Checkbox::new(self.id)
            .checked(checked)
            .disabled(disabled)
            .track_focus(&focus)
            .group(group)
            .flex()
            .items_center()
            .gap(px(8.));
        *row.style() = {
            let mut style = row.style().clone();
            style.refine(&self.style);
            style
        };
        row.when_some(self.name, |row, name| row.accessibility_label(name))
            .when_some(self.on_click, |row, on_click| {
                row.on_change(move |next, _, window, cx| {
                    window.prevent_default();
                    on_click(&(next == base::CheckboxState::Checked), window, cx);
                })
            })
            .when_some(self.tooltip, |row, text| {
                row.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
            })
            .when(!disabled, |row| row.cursor_pointer())
            .child(mark.when(disabled, |mark| mark.opacity(0.5)))
            .children(self.children)
            // A press does not move the focus, as with the kit's own controls.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
    }
}

/// A solid ring of `width` px round a box.
fn ring(color: Hsla, width: f32) -> BoxShadow {
    BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(width),
        inset: false,
    }
}
