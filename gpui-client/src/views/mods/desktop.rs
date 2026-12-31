use faf_domain::state::{UploadKind, UploadRequest};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::Input;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable, Sizable, WindowExt};
use gpui_kit::prelude::*;

use crate::i18n::{t, t_args};
use crate::theme::tokens;

use super::*;

impl ModsView {
    pub(super) fn open_folder(&self, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        let path = cx
            .background_executor()
            .spawn(async move { faf_app::infra::installed_content_folder("mods", &folder) });
        cx.spawn_in(window, async move |view, cx| {
            let result = path.await;
            let _ = view.update_in(cx, |_, window, cx| match result {
                Ok(path) => cx.open_with_system(&path),
                Err(reason) => window.push_notification(Notification::error(reason), cx),
            });
        })
        .detach();
    }

    pub(super) fn rename_mod(
        &self,
        record: VaultMod,
        local: InstalledMod,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = t_args("mods.rename.title", &[("name", &record.display_name)]);
        let core = self.core.clone();
        let view = cx.new(|cx| {
            let name = vault::input(
                window,
                cx,
                "mods.rename.newName",
                record.display_name.clone(),
            );
            let changes = cx.subscribe_in(
                &name,
                window,
                |view: &mut RenameMod, source, event, window, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. }
                        if source.update(cx, |input, cx| {
                            input.marked_text_range(window, cx).is_none()
                        }) =>
                    {
                        view.continue_to_publish(window, cx)
                    }
                    _ => {}
                },
            );
            RenameMod {
                core,
                record,
                local,
                name,
                _changes: changes,
            }
        });
        window.open_dialog(cx, move |dialog, window, _| {
            dialog
                .centered()
                .title(title.clone())
                .width(px(f32::from(window.viewport_size().width).min(480.) - 24.))
                .child(view.clone())
        });
    }
}

struct RenameMod {
    core: Entity<Core>,
    record: VaultMod,
    local: InstalledMod,
    name: Entity<InputState>,
    _changes: Subscription,
}

impl RenameMod {
    fn new_name(&self, cx: &App) -> Option<String> {
        let value = self.name.read(cx).value();
        let name = value.trim();
        (!name.is_empty() && name != self.record.display_name.trim()).then(|| name.to_owned())
    }

    fn continue_to_publish(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.new_name(cx) else {
            return;
        };
        let eligible = self.core.read(cx).read(|state| {
            state
                .auth
                .player
                .as_ref()
                .is_some_and(|player| Some(player.id) == self.record.uploader_id)
                && state.mods.installed.iter().any(|entry| {
                    entry.folder_name == self.local.folder_name && entry.uid == self.local.uid
                })
        });
        if !eligible {
            window.close_dialog(cx);
            return;
        }
        let request = UploadRequest {
            kind: UploadKind::Mod,
            folder_name: self.local.folder_name.clone(),
            display_name: name.clone(),
            ranked: false,
            source_path: None,
            rename_to: name,
        };
        window.close_dialog(cx);
        vault::uploads::open(&self.core, request, window, cx);
    }
}

impl Render for RenameMod {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let ready = self.new_name(cx).is_some();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(div().text_color(colors.muted).child(t("mods.rename.hint")))
            .child(vault::field(
                "mods.rename.newName",
                Input::new(&self.name)
                    .aria_label(t("mods.rename.newName"))
                    .small()
                    .min_h(px(34.))
                    .bg(colors.bg)
                    .text_size(crate::text_scale::body()),
                cx,
            ))
            .when(
                !ready && !self.name.read(cx).value().trim().is_empty(),
                |node| node.child(div().text_color(colors.muted).child(t("mods.rename.same"))),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(colors.space(2))
                    .child(
                        vault::button("cancel-mod-rename", "mods.vault.cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        vault::button("continue-mod-rename", "mods.rename.submit")
                            .primary()
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.continue_to_publish(window, cx)
                            })),
                    ),
            )
    }
}
