//! The pager under the rating table, a port of
//! `ui/src/design-system/Pagination.tsx`: a sliding run of consecutive pages
//! around the current one, first and last as their own buttons, and a field to
//! type a page into.

use super::*;

/// How many page buttons show at once; odd, so the current page is centred.
const MAX_PAGE_INDICATORS: i32 = 9;

/// The pages the pager shows: a window of `max_visible` consecutive pages
/// around `current`, pushed back inside the range rather than shrunk at its
/// ends. Empty for a single page.
pub fn page_items(current: i32, total: i32, max_visible: i32) -> Vec<i32> {
    if total <= 1 {
        return Vec::new();
    }
    if total <= max_visible {
        return (1..=total).collect();
    }
    let half = (max_visible - 1) / 2;
    let start = (current - half).max(1).min(total - max_visible + 1);
    (start..start + max_visible).collect()
}

/// The pager, or nothing when there is one page. `on_page` runs on the view
/// with the page chosen; `jump` is the view's input for typing a page, which
/// the view handles on Enter.
#[allow(clippy::too_many_arguments)]
pub fn pager<V: 'static>(
    id: &'static str,
    current: i32,
    total: i32,
    jump: &Entity<InputState>,
    aria_label: String,
    view: WeakEntity<V>,
    on_page: fn(&mut V, i32, &mut Context<V>),
    cx: &App,
) -> Option<AnyElement> {
    let colors = tokens(cx).clone();
    let items = page_items(current, total, MAX_PAGE_INDICATORS);
    if items.is_empty() {
        return None;
    }
    let show_ends = total > MAX_PAGE_INDICATORS;
    let go = move |page: i32| {
        let view = view.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = view.update(cx, |this, cx| on_page(this, page, cx));
        }
    };
    let last_label = t_args(
        "designSystem.pagination.lastPage",
        &[("page", &total.to_string())],
    );
    Some(
        div()
            .id(id)
            .role(Role::Navigation)
            .aria_label(aria_label)
            .flex()
            .items_center()
            .gap(colors.space(1))
            .when(show_ends, |this| {
                this.child(
                    crate::controls::button((id, 0usize))
                        .ghost()
                        .h(px(32.))
                        .label("«")
                        .accessibility_label(t("designSystem.pagination.firstPage"))
                        .tooltip(t("designSystem.pagination.firstPage"))
                        .disabled(current <= 1)
                        .on_click(go(1)),
                )
            })
            .children(items.into_iter().map(|page| {
                crate::controls::button((id, page as usize + 1))
                    .ghost()
                    .h(px(32.))
                    .min_w(px(36.))
                    .label(page.to_string())
                    .accessibility_label(t_args(
                        "designSystem.pagination.page",
                        &[("page", &page.to_string())],
                    ))
                    .selected(page == current)
                    .on_click(go(page))
            }))
            .when(show_ends, |this| {
                this.child(
                    crate::controls::button((id, usize::MAX))
                        .ghost()
                        .h(px(32.))
                        .label("»")
                        .accessibility_label(last_label.clone())
                        .tooltip(last_label.clone())
                        .disabled(current >= total)
                        .on_click(go(total)),
                )
            })
            .child(
                div().w(px(72.)).ml(colors.space(2)).child(
                    Input::new(jump)
                        .small()
                        .min_h(px(32.))
                        .bg(colors.surface)
                        .text_size(crate::text_scale::body())
                        .aria_label(t("designSystem.pagination.goTo")),
                ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's own `test` attribute; the standard one is meant.
    use std::prelude::rust_2021::test;

    #[test]
    fn keeps_a_constant_centred_window() {
        assert!(page_items(1, 1, 9).is_empty());
        assert_eq!(page_items(2, 4, 9), [1, 2, 3, 4]);
        assert_eq!(page_items(1, 20, 9), (1..=9).collect::<Vec<_>>());
        assert_eq!(page_items(10, 20, 9), (6..=14).collect::<Vec<_>>());
        assert_eq!(page_items(20, 20, 9), (12..=20).collect::<Vec<_>>());
    }
}
