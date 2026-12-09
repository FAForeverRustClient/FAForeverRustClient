//! Which start position each lobby slot is on the two maps where the question
//! comes up most, for the slot filter of the replay searches: a port of
//! `ui/src/features/replays/slotPositions.ts` and `SlotPositionsInfo.tsx`.
//!
//! Every position is held by one slot per side, so each row is a position
//! with its two slots, the odd one first. The map names stay as the vault
//! spells them; only positions and sides are translated.

use super::*;

/// One map's positions: its name, the headings over the two slots of a row,
/// and the rows.
struct MapPositions {
    name: &'static str,
    sides: [&'static str; 2],
    rows: &'static [(&'static str, [u8; 2])],
}

const SLOT_POSITION_MAPS: [MapPositions; 2] = [
    MapPositions {
        name: "Seton's Clutch",
        sides: ["replays.slotPositions.north", "replays.slotPositions.south"],
        rows: &[
            ("replays.slotPositions.mid", [1, 2]),
            ("replays.slotPositions.rock", [3, 4]),
            ("replays.slotPositions.beach", [5, 6]),
            ("replays.slotPositions.air", [7, 8]),
        ],
    },
    MapPositions {
        // Odd slots on the left, even on the right, as its `_save.lua` places
        // the spawn markers.
        name: "Dual Gap Adaptive v14",
        sides: ["replays.slotPositions.left", "replays.slotPositions.right"],
        rows: &[
            ("replays.slotPositions.topAir", [1, 2]),
            ("replays.slotPositions.front", [3, 4]),
            ("replays.slotPositions.secondFront", [9, 10]),
            ("replays.slotPositions.navy", [5, 6]),
            ("replays.slotPositions.eco", [11, 12]),
            ("replays.slotPositions.bottomAir", [7, 8]),
        ],
    },
];

/// The panel shown over the page when the info icon is hovered.
struct SlotPositions;

impl Render for SlotPositions {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let cell = |text: String, width: f32, strong: bool| {
            div()
                .w(px(width))
                .flex_none()
                .text_size(px(12.))
                .when(strong, |cell| cell.font_weight(FontWeight::SEMIBOLD))
                .child(text)
        };
        let slot = |number: u8| {
            div().w(px(56.)).flex_none().flex().justify_center().child(
                div()
                    .min_w(px(22.))
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(colors.radius("sm"))
                    .bg(colors.surface_raised)
                    .border_1()
                    .border_color(colors.border)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex()
                    .justify_center()
                    .child(number.to_string()),
            )
        };
        div()
            .w(px(480.))
            .max_w_full()
            .p(colors.space(3))
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .bg(colors.surface)
            .border_1()
            .border_color(colors.border_strong)
            .rounded(colors.radius("md"))
            .shadow(colors.popover_shadow())
            .text_color(colors.text)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("replays.slotPositions.heading")),
            )
            .child(div().flex().flex_wrap().gap(colors.space(4)).children(
                SLOT_POSITION_MAPS.iter().map(|map| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(colors.muted)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(map.name),
                        )
                        .child(
                            div()
                                .flex()
                                .text_color(colors.muted)
                                .child(cell(String::new(), 96., false))
                                .child(cell(t(map.sides[0]), 56., false).flex().justify_center())
                                .child(cell(t(map.sides[1]), 56., false).flex().justify_center()),
                        )
                        .children(map.rows.iter().map(|(position, slots)| {
                            div()
                                .flex()
                                .items_center()
                                .child(cell(t(position), 96., true))
                                .child(slot(slots[0]))
                                .child(slot(slots[1]))
                        }))
                }),
            ))
    }
}

/// The slot field of both replay searches: its label with an info icon that
/// shows the positions, and the input with its tooltip.
pub(super) fn field(control: impl IntoElement, cx: &App) -> Div {
    let colors = tokens(cx);
    let heading = t("replays.slotPositions.heading");
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(colors.space(1))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_color(colors.muted)
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(t("replays.search.slot"))
                .child(
                    div()
                        .id("slot-positions-info")
                        .role(Role::Image)
                        .aria_label(heading)
                        .child(crate::theme::icon("info").size(px(13.)))
                        .tooltip(|_, cx| cx.new(|_| SlotPositions).into()),
                ),
        )
        .child(
            div()
                .id("slot-field-control")
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(t("replays.search.slotTooltip"))
                        .build(window, cx)
                })
                .child(control),
        )
}
