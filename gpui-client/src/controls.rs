//! The client's button, drawn as the web client draws its own.
//!
//! GPUI Kit's button brings the behaviour (focus, keyboard, menus, tooltips,
//! what a screen reader hears) but fixes its own look inside: icons at 16 px
//! whatever size they were given, text at 14 px whatever size the button has,
//! an 8 px gap, a faint grey block for a disabled primary button and a caret
//! smaller than the web's. [`Button`] wraps it and draws the content itself, to
//! the numbers of `.btn-primary`, `.btn-ghost` and `.btn-danger` in
//! `ui/src/styles.css`: weight 500, 12 px sides, a 7 px gap, icons at the size
//! the caller gives, and a disabled button that is the same button faded.
//!
//! Every button in the client starts at [`button`], so these are set once. A
//! button that the web draws at the body weight (a select, a list row) sets
//! `FontWeight::NORMAL` after this.

use gpui_kit::component::button::{self as kit, ButtonVariant, ButtonVariants};
use gpui_kit::component::menu::DropdownMenu;
use gpui_kit::component::{Disableable, Icon, Selectable, Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::theme::{chevron, tokens};

/// A button with the web client's label weight.
pub fn button(id: impl Into<ElementId>) -> Button {
    Button::new(id).font_weight(FontWeight::MEDIUM)
}

/// `.btn-*` sides and gap.
const SIDES: f32 = 12.;
const GAP: f32 = 7.;
/// `.btn-primary:disabled`, `.btn-danger:disabled`.
const DISABLED_FILLED: f32 = 0.6;
/// `.btn-ghost:disabled`.
const DISABLED_GHOST: f32 = 0.55;

/// See the module documentation. The methods are the kit button's own.
#[derive(IntoElement)]
pub struct Button {
    inner: kit::Button,
    style: StyleRefinement,
    icon: Option<Icon>,
    label: Option<SharedString>,
    widest: Vec<SharedString>,
    name: Option<SharedString>,
    children: Vec<AnyElement>,
    variant: ButtonVariant,
    size: Size,
    disabled: bool,
    selected: bool,
    loading: bool,
    caret: bool,
    arrow: bool,
    field: bool,
    raised: bool,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            inner: kit::Button::new(id),
            style: StyleRefinement::default(),
            icon: None,
            label: None,
            widest: Vec::new(),
            name: None,
            children: Vec::new(),
            variant: ButtonVariant::default(),
            size: Size::default(),
            disabled: false,
            selected: false,
            loading: false,
            caret: false,
            arrow: false,
            field: false,
            raised: false,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// As wide as the widest of these, whichever is chosen: a web `select`
    /// takes its width from its options, not from its value.
    pub fn widest(mut self, options: impl IntoIterator<Item = String>) -> Self {
        self.widest = options.into_iter().map(Into::into).collect();
        self
    }

    /// Drawn at the size it was given, before the label.
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// What a screen reader announces, where the label is not enough.
    pub fn accessibility_label(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.inner = self.inner.tooltip(tooltip);
        self
    }

    pub fn role(mut self, role: Role) -> Self {
        self.inner = self.inner.role(role);
        self
    }

    pub fn compact(mut self) -> Self {
        self.inner = self.inner.compact();
        self
    }

    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self.inner = self.inner.loading(loading);
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.inner = self.inner.track_focus(focus);
        self
    }

    pub fn toggled(mut self, toggled: bool) -> Self {
        self.inner = self.inner.toggled(toggled);
        self
    }

    pub fn aria_expanded(mut self, expanded: bool) -> Self {
        self.inner = self.inner.aria_expanded(expanded);
        self
    }

    /// The web select's chevron at the trailing edge.
    pub fn dropdown_caret(mut self, caret: bool) -> Self {
        self.caret = caret;
        self
    }

    /// The smaller, muted arrow of the web's own `Select`
    /// (`.select-trigger`), where [`Self::dropdown_caret`] is the one an
    /// `html select` has.
    pub fn select_arrow(mut self) -> Self {
        self.arrow = true;
        self
    }

    /// Drawn as a field of the settings page (`.settings-select`): raised off
    /// its card, with a stronger hairline and a tighter corner than a button.
    pub fn field(mut self) -> Self {
        self.field = true;
        self
    }

    /// Lifted off the page with a stronger hairline, as the web draws a plain
    /// button beside a primary one (`.modal-actions .btn-ghost`).
    pub fn raised(mut self) -> Self {
        self.raised = true;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.inner = self.inner.on_click(handler);
        self
    }

    fn unpadded(&self) -> bool {
        matches!(self.variant, ButtonVariant::Link | ButtonVariant::Text)
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl StatefulInteractiveElement for Button {}

impl Disableable for Button {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.inner = self.inner.disabled(disabled);
        self
    }
}

impl Selectable for Button {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self.inner = self.inner.selected(selected);
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }

    fn open(mut self, open: bool) -> Self {
        self.inner = self.inner.open(open);
        self
    }

    fn is_open(&self) -> bool {
        self.inner.is_open()
    }
}

impl Sizable for Button {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = size.into();
        self.inner = self.inner.with_size(self.size);
        self
    }
}

impl ButtonVariants for Button {
    fn with_variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self.inner = self.inner.with_variant(variant);
        self
    }
}

impl DropdownMenu for Button {}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let unpadded = self.unpadded();
        let icon_only = self.label.is_none() && self.children.is_empty() && !self.caret;
        let text_size = self.style.text.font_size;

        // The look before the caller's own styles, which are laid over it.
        let mut style = StyleRefinement::default();
        if !unpadded {
            if icon_only {
                let side = px(match self.size {
                    Size::XSmall => 20.,
                    Size::Small => 24.,
                    _ => 32.,
                });
                style = style.size(side).p(px(0.));
            } else if matches!(self.size, Size::Medium | Size::Large) {
                style = style.px(px(SIDES));
            }
        }
        if self.raised {
            style = style
                .bg(colors.surface_raised)
                .border_color(colors.border_strong);
        }
        if self.field {
            style = style
                .px(px(10.))
                .bg(colors.surface_raised)
                .border_color(colors.border_strong)
                .rounded(colors.radius("sm"));
        }
        if self.disabled && self.field {
            style = style.opacity(DISABLED_GHOST);
        } else if self.disabled {
            style = match self.variant {
                ButtonVariant::Primary => style
                    .bg(colors.accent)
                    .border_color(colors.accent)
                    .text_color(colors.accent_contrast)
                    .opacity(DISABLED_FILLED),
                ButtonVariant::Danger => style
                    .bg(colors.error.opacity(0.14))
                    .text_color(colors.color("error-text"))
                    .opacity(DISABLED_FILLED),
                ButtonVariant::Default => style
                    .bg(gpui_kit::transparent_black())
                    .border_color(colors.border)
                    .text_color(colors.muted)
                    .opacity(DISABLED_GHOST),
                _ => style.text_color(colors.muted).opacity(DISABLED_GHOST),
            };
        }
        if !self.disabled && !self.loading {
            style = style.cursor_pointer();
        }
        style.refine(&self.style);

        let glyph = self.icon.filter(|_| !self.loading).map(|mut icon| {
            let sized = Styled::style(&mut icon).size.width.is_some();
            if sized {
                icon
            } else {
                icon.size(px(match self.size {
                    Size::XSmall => 12.,
                    Size::Small => 14.,
                    _ => 16.,
                }))
            }
        });
        let name = self.name.or_else(|| self.label.clone());
        let content = div()
            .flex()
            .size_full()
            .min_w_0()
            .items_center()
            .justify_center()
            .gap(px(GAP))
            .map(|row| match text_size {
                Some(size) => row.text_size(size),
                None if matches!(self.size, Size::Medium | Size::Large) => {
                    row.text_size(crate::text_scale::body())
                }
                None => row,
            })
            .children(glyph)
            .children(self.label.map(|label| {
                div()
                    .min_w_0()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(label)
                    // No height and not painted, but wide.
                    .children(
                        self.widest
                            .into_iter()
                            .map(|option| div().h_0().overflow_hidden().invisible().child(option)),
                    )
            }))
            .children(self.children)
            .when(self.arrow, |row| {
                row.justify_between().child(
                    crate::theme::icon("chevronDown")
                        .size(px(13.))
                        .flex_none()
                        .text_color(colors.muted),
                )
            })
            .when(self.caret, |row| {
                row.justify_between().child(
                    chevron()
                        .flex_none()
                        // `html select`: the chevron ends 12.5 px off the edge.
                        .text_color(colors.text.opacity(0.65)),
                )
            });

        let mut inner = self.inner;
        *inner.style() = style;
        inner
            .when_some(name, |inner, name| inner.accessibility_label(name))
            .child(content)
    }
}

/// The web `.modal-panel` on the kit's dialog: the surface, the hairline,
/// the 16 px corners and 24 px of padding, in the middle of the window.
pub fn dialog_frame(
    dialog: gpui_kit::component::dialog::Dialog,
    cx: &App,
) -> gpui_kit::component::dialog::Dialog {
    let colors = tokens(cx);
    dialog
        .centered()
        .p(px(24.))
        .bg(colors.surface)
        .border_color(colors.border)
        .rounded(colors.radius("xl"))
}
