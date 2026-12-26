use crate::menu::AccessibleMenu;
use std::collections::HashMap;
use std::rc::Rc;

use crate::checkbox::Checkbox;
use crate::controls::Button;
use faf_domain::state::tourney::{PendingImage, TourneyLoadStatus, TourneyWrite};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::{Disableable, IconName, Selectable, Sizable, WindowExt};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::core::{Core, Slice, StateChanged};
use crate::file_picker::{self, Pick};
use crate::i18n::t;
use crate::theme::tokens;

use super::{actions, button, muted, stack};

pub(super) type Choices = Vec<(String, String)>;
type Visible = Box<dyn Fn(&Values) -> bool>;
type Submit = Rc<dyn Fn(&Values) -> Option<TourneyWrite>>;
type Extra = Rc<dyn Fn(&Form, &mut Window, &mut Context<Form>) -> Div>;
type OnSaved = Rc<dyn Fn(&mut Window, &mut App)>;
type Confirm = Rc<dyn Fn(&Values) -> Option<String>>;
type LiveChoices = Box<dyn Fn(&Core) -> Choices>;
type ValueChoices = Box<dyn Fn(&Values) -> Choices>;
type ValueLabel = Box<dyn Fn(&Values) -> String>;

#[derive(Clone, Default)]
pub(super) struct Values {
    text: HashMap<String, String>,
    flags: HashMap<String, bool>,
    lists: HashMap<String, Vec<String>>,
}

impl Values {
    #[cfg(test)]
    pub(super) fn with_text(fields: &[(&str, &str)]) -> Self {
        Self {
            text: fields
                .iter()
                .map(|(id, value)| ((*id).into(), (*value).into()))
                .collect(),
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(super) fn with_list(mut self, id: &str, values: &[&str]) -> Self {
        self.lists.insert(
            id.into(),
            values.iter().map(|value| (*value).into()).collect(),
        );
        self
    }

    pub fn text(&self, id: &str) -> &str {
        self.text.get(id).map_or("", String::as_str)
    }
    pub fn flag(&self, id: &str) -> bool {
        self.flags.get(id).copied().unwrap_or(false)
    }
    pub fn list(&self, id: &str) -> &[String] {
        self.lists.get(id).map_or(&[], Vec::as_slice)
    }
    pub fn number(&self, id: &str) -> Option<i32> {
        self.text(id).trim().parse().ok()
    }
    pub fn optional_number(&self, id: &str) -> Option<Option<i32>> {
        optional(self.text(id), str::parse::<i32>)
    }
    pub fn date(&self, id: &str) -> Option<Option<u32>> {
        optional(self.text(id), |value| local_seconds(value).ok_or(()))
    }
    /// A day field (`Field::day`), typed in the regional order or picked
    /// from its calendar, as the start of that local day.
    pub fn day(&self, id: &str) -> Option<Option<u32>> {
        optional(self.text(id), |day| {
            let iso = crate::datetime::date_field_value(day);
            local_seconds(&format!("{iso} 00:00")).ok_or(())
        })
    }
}

fn optional<T, E>(value: &str, parse: impl FnOnce(&str) -> Result<T, E>) -> Option<Option<T>> {
    if value.trim().is_empty() {
        Some(None)
    } else {
        parse(value.trim()).ok().map(Some)
    }
}

pub(super) fn local_input(value: Option<u32>) -> String {
    value.map_or_else(String::new, |value| {
        let local = crate::datetime::local(i64::from(value));
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            local.year, local.month, local.day, local.hour, local.minute, local.second
        )
    })
}

pub(super) fn local_seconds(value: &str) -> Option<u32> {
    let value = value.trim();
    let time = value.get(11..)?;
    if !matches!(time.len(), 5 | 8)
        || time.as_bytes().get(2) != Some(&b':')
        || (time.len() == 8 && time.as_bytes().get(5) != Some(&b':'))
        || time
            .bytes()
            .any(|character| !(character.is_ascii_digit() || character == b':'))
    {
        return None;
    }
    let wall = crate::datetime::parse_instant(value)?;
    let date = crate::datetime::LocalTime::at(wall, 0);
    if value.get(..10)? != format!("{:04}-{:02}-{:02}", date.year, date.month, date.day) {
        return None;
    }
    let first = wall - crate::datetime::local_offset(wall);
    let instant = wall - crate::datetime::local_offset(first);
    (instant + crate::datetime::local_offset(instant) == wall)
        .then(|| u32::try_from(instant).ok())
        .flatten()
}

enum Control {
    Text(String, bool),
    Date(String, bool),
    Toggle(bool),
    Select(String, Choices),
    Multiple(Choices, Vec<String>, bool),
    Chips(Choices, Vec<String>),
    Order(Choices),
    Note,
    Heading,
    Days(Vec<String>),
    Image { map: bool, existing: bool },
    Steps(Choices, Vec<String>),
}

pub(super) struct Field {
    id: String,
    label: String,
    control: Control,
    visible: Option<Visible>,
    live_choices: Option<LiveChoices>,
    value_choices: Option<ValueChoices>,
    value_label: Option<ValueLabel>,
    selected_value: Option<ValueLabel>,
    placeholder: Option<String>,
    disabled: Option<Visible>,
}

impl Field {
    /// A control one line high, which shares a row with its neighbours.
    fn is_short(&self) -> bool {
        matches!(
            self.control,
            Control::Text(_, false) | Control::Date(_, _) | Control::Select(_, _)
        )
    }

    fn new(id: impl Into<String>, label: impl Into<String>, control: Control) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            control,
            visible: None,
            live_choices: None,
            value_choices: None,
            value_label: None,
            selected_value: None,
            placeholder: None,
            disabled: None,
        }
    }
    pub fn text(id: &str, key: &str, value: impl ToString) -> Self {
        Self::new(id, t(key), Control::Text(value.to_string(), false))
    }

    pub fn area(id: &str, key: &str, value: &str) -> Self {
        Self::new(id, t(key), Control::Text(value.into(), true))
    }
    pub fn date(id: &str, key: &str, value: Option<u32>) -> Self {
        Self::new(id, t(key), Control::Date(local_input(value), true))
    }

    pub fn day(id: &str, key: &str) -> Self {
        Self::new(id, t(key), Control::Date(String::new(), false))
    }
    pub fn number(id: &str, key: &str, value: Option<i32>) -> Self {
        Self::text(id, key, value.map_or_else(String::new, |n| n.to_string()))
    }
    pub fn check(id: &str, key: &str, value: bool) -> Self {
        Self::new(id, t(key), Control::Toggle(value))
    }
    pub fn select(id: &str, label: String, value: impl ToString, choices: Choices) -> Self {
        Self::new(id, label, Control::Select(value.to_string(), choices))
    }
    pub fn options(id: &str, key: &str, value: impl ToString, options: &[(&str, &str)]) -> Self {
        Self::select(
            id,
            t(key),
            value,
            options
                .iter()
                .map(|(value, key)| (value.to_string(), t(key)))
                .collect(),
        )
    }
    pub fn multi(id: &str, key: &str, choices: Choices, selected: Vec<String>) -> Self {
        Self::new(id, t(key), Control::Multiple(choices, selected, false))
    }

    pub fn chips(id: &str, key: &str, choices: Choices, selected: Vec<String>) -> Self {
        Self::new(id, t(key), Control::Chips(choices, selected))
    }
    pub fn ordered_multi(id: &str, key: &str, choices: Choices, selected: Vec<String>) -> Self {
        Self::new(id, t(key), Control::Multiple(choices, selected, true))
    }
    pub fn order(id: &str, key: &str, choices: Choices) -> Self {
        Self::new(id, t(key), Control::Order(choices))
    }
    pub fn note(label: String) -> Self {
        Self::new("", label, Control::Note)
    }
    pub fn heading(key: &str) -> Self {
        Self::new(key, t(key), Control::Heading)
    }
    pub fn days(days: Vec<String>) -> Self {
        Self::new("days", t("tournaments.form.eventDays"), Control::Days(days))
    }
    pub fn label_with(mut self, label: impl Fn(&Values) -> String + 'static) -> Self {
        self.value_label = Some(Box::new(label));
        self
    }
    pub fn selected_with(mut self, value: impl Fn(&Values) -> String + 'static) -> Self {
        self.selected_value = Some(Box::new(value));
        self
    }
    pub fn choices_with(mut self, choices: impl Fn(&Values) -> Choices + 'static) -> Self {
        self.value_choices = Some(Box::new(choices));
        self
    }
    pub fn is(&self, id: &str) -> bool {
        self.id == id
    }
    /// A placeholder that is an example in every language.
    pub fn sample(mut self, text: &str) -> Self {
        self.placeholder = Some(text.into());
        self
    }
    pub fn placeholder(mut self, key: &str) -> Self {
        self.placeholder = Some(t(key));
        self
    }
    pub fn disable_when(mut self, condition: impl Fn(&Values) -> bool + 'static) -> Self {
        self.disabled = Some(Box::new(condition));
        self
    }
    pub fn image(id: &str, key: &str) -> Self {
        Self::new(
            id,
            t(key),
            Control::Image {
                map: false,
                existing: false,
            },
        )
    }
    pub fn map_image(existing: bool) -> Self {
        Self::new(
            "image",
            t("tournaments.maps.image"),
            Control::Image {
                map: true,
                existing,
            },
        )
    }
    pub fn steps(choices: Choices, selected: Vec<String>) -> Self {
        Self::new(
            "steps",
            t("tournaments.pools.order"),
            Control::Steps(choices, selected),
        )
    }
    pub fn when(mut self, condition: impl Fn(&Values) -> bool + 'static) -> Self {
        self.visible = Some(Box::new(condition));
        self
    }

    pub fn live_choices(mut self, choices: impl Fn(&Core) -> Choices + 'static) -> Self {
        self.live_choices = Some(Box::new(choices));
        self
    }
}

pub(super) struct Dialog {
    core: Entity<Core>,
    title: String,
    save: String,
    saving_label: Option<String>,
    cancel: Option<String>,
    reset: Option<String>,
    clear_on_save: bool,
    fields: Vec<Field>,
    top: Option<Extra>,
    extra: Option<Extra>,
    /// The field the extra part sits under; after the last field when none.
    extra_below: Option<&'static str>,
    submit: Submit,
    rich_text: Option<RichText>,
    on_saved: Option<OnSaved>,
    confirm: Option<Confirm>,
    inline: bool,
}

#[derive(Clone)]
enum RichText {
    Create(Vec<PendingImage>),
    Edit(String),
}

impl Dialog {
    pub fn new(
        core: &Entity<Core>,
        title: &str,
        save: &str,
        fields: Vec<Field>,
        submit: impl Fn(&Values) -> Option<TourneyWrite> + 'static,
    ) -> Self {
        Self {
            core: core.clone(),
            title: t(title),
            save: if save.is_empty() {
                String::new()
            } else {
                t(save)
            },
            saving_label: None,
            cancel: None,
            reset: None,
            clear_on_save: false,
            fields,
            top: None,
            extra: None,
            extra_below: None,
            submit: Rc::new(submit),
            rich_text: None,
            on_saved: None,
            confirm: None,
            inline: false,
        }
    }

    pub fn saving_label(mut self, key: &str) -> Self {
        self.saving_label = Some(t(key));
        self
    }

    pub fn cancel_label(mut self, key: &str) -> Self {
        self.cancel = Some(t(key));
        self
    }

    pub fn reset_label(mut self, key: &str) -> Self {
        self.reset = Some(t(key));
        self
    }

    pub fn clear_on_save(mut self) -> Self {
        self.clear_on_save = true;
        self
    }

    pub fn top(
        mut self,
        top: impl Fn(&Form, &mut Window, &mut Context<Form>) -> Div + 'static,
    ) -> Self {
        self.top = Some(Rc::new(top));
        self
    }

    pub fn title(mut self, title: String) -> Self {
        self.title = title;
        self
    }

    pub fn extra(
        mut self,
        extra: impl Fn(&Form, &mut Window, &mut Context<Form>) -> Div + 'static,
    ) -> Self {
        self.extra = Some(Rc::new(extra));
        self
    }

    /// [`Self::extra`] right under the field `id`, as the web places an
    /// account search under the account it searches for rather than after
    /// the reason and the expiry.
    pub fn extra_below(
        mut self,
        id: &'static str,
        extra: impl Fn(&Form, &mut Window, &mut Context<Form>) -> Div + 'static,
    ) -> Self {
        self.extra_below = Some(id);
        self.extra(extra)
    }

    pub fn rich_text(mut self, event: Option<String>, images: Vec<PendingImage>) -> Self {
        self.rich_text = Some(event.map_or(RichText::Create(images), RichText::Edit));
        self
    }

    pub fn on_saved(mut self, after: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_saved = Some(Rc::new(after));
        self
    }

    pub fn confirm(mut self, question: impl Fn(&Values) -> Option<String> + 'static) -> Self {
        self.confirm = Some(Rc::new(question));
        self
    }

    fn is_grouped(&self) -> bool {
        self.fields
            .iter()
            .any(|field| matches!(field.control, Control::Heading))
    }

    pub fn open(self, window: &mut Window, cx: &mut App) {
        let title = self.title.clone();
        // The web's wide form is the one with grouped questions.
        let grouped = self.is_grouped();
        let form = cx.new(|cx| Form::new(self, window, cx));
        window.open_dialog(cx, move |dialog, window, cx| {
            let form_is_busy = {
                let form = form.read(cx);
                form.saving || !form.pastes.is_empty() || form.file_loading
            };
            crate::controls::dialog_frame(dialog, cx)
                .title(title.clone())
                .centered()
                .width(
                    px(if grouped { 900. } else { 560. })
                        .min(window.viewport_size().width - px(32.)),
                )
                .overlay_closable(false)
                .close_button(!form_is_busy)
                .keyboard(!form_is_busy)
                .child(form.clone())
        });
    }

    pub fn inline(mut self, window: &mut Window, cx: &mut App) -> Entity<Form> {
        self.inline = true;
        cx.new(|cx| Form::new(self, window, cx))
    }
}

pub(super) struct Form {
    pub core: Entity<Core>,
    dialog: Dialog,
    pub values: Values,
    initial_values: Option<Values>,
    inputs: HashMap<String, Entity<InputState>>,
    areas: HashMap<String, Entity<TextareaState>>,
    image_preview: Option<ImageSource>,
    file_loading: bool,
    saving: bool,
    error: Option<String>,
    pastes: super::images::PasteQueue,
    failed_pastes: i64,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl Form {
    fn new(dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let core = dialog.core.clone();
        let mut subscriptions = vec![cx.subscribe(&core, |_, _, event: &StateChanged, cx| {
            if event.touches(Slice::Tourney) || event.touches(Slice::Maps) {
                cx.notify();
            }
        })];
        let mut values = Values::default();
        let mut inputs = HashMap::new();
        let mut areas = HashMap::new();
        for field in &dialog.fields {
            match &field.control {
                Control::Text(value, true) => {
                    let input = cx.new(|cx| {
                        let state = TextareaState::new(window, cx)
                            .default_value(value.clone())
                            .rows(if dialog.inline && field.id == "description" {
                                7
                            } else if dialog.inline {
                                5
                            } else if field.id == "description" {
                                6
                            } else if field.id == "mods" {
                                2
                            } else if matches!(field.id.as_str(), "rewards" | "sponsors") {
                                3
                            } else {
                                4
                            });
                        if let Some(placeholder) = &field.placeholder {
                            state.placeholder(placeholder.clone())
                        } else {
                            state
                        }
                    });
                    let id = field.id.clone();
                    subscriptions.push(cx.subscribe(&input, move |this, input, event, cx| {
                        if matches!(event, InputEvent::Change) {
                            this.set(&id, input.read(cx).value().to_string(), cx);
                        }
                    }));
                    values.text.insert(field.id.clone(), value.clone());
                    areas.insert(field.id.clone(), input);
                }
                Control::Text(value, false) | Control::Date(value, _) => {
                    let with_time = matches!(field.control, Control::Date(_, true));
                    let value = if matches!(field.control, Control::Date(_, false)) {
                        crate::datetime::date_field_text(value)
                    } else {
                        value.clone()
                    };
                    let displayed = if with_time {
                        crate::views::date_input::date_time_text(&value)
                    } else {
                        value.clone()
                    };
                    let input = cx.new(|cx| {
                        let state = InputState::new(window, cx).default_value(displayed);
                        if let Some(placeholder) = &field.placeholder {
                            return state.placeholder(placeholder.clone());
                        }
                        match field.control {
                            Control::Date(_, true) => state.placeholder(format!(
                                "{} HH:mm",
                                crate::datetime::date_field_placeholder(),
                            )),
                            Control::Date(_, false) => {
                                state.placeholder(crate::datetime::date_field_placeholder())
                            }
                            _ => state,
                        }
                    });
                    let id = field.id.clone();
                    subscriptions.push(cx.subscribe(&input, move |this, input, event, cx| {
                        if matches!(event, InputEvent::Change) {
                            let typed = input.read(cx).value();
                            let value = if with_time {
                                crate::views::date_input::date_time_value(&typed)
                            } else {
                                typed.to_string()
                            };
                            if id == "event-date" && local_seconds(&value).is_some() {
                                let day = value.trim().get(..10);
                                if day != this.values.text("schedule-day").get(..10) {
                                    this.values.lists.remove("days");
                                    this.set("schedule-day", value.trim().to_owned(), cx);
                                }
                            }
                            this.set(&id, value, cx);
                        }
                    }));
                    values.text.insert(field.id.clone(), value.clone());
                    inputs.insert(field.id.clone(), input);
                    if field.id == "event-date" {
                        values.text.insert("schedule-day".into(), value.clone());
                    }
                }
                Control::Toggle(on) => {
                    values.flags.insert(field.id.clone(), *on);
                }
                Control::Select(value, _) => {
                    values.text.insert(field.id.clone(), value.clone());
                }
                Control::Multiple(_, selected, _) | Control::Chips(_, selected) => {
                    values.lists.insert(field.id.clone(), selected.clone());
                }
                Control::Order(choices) => {
                    values.lists.insert(
                        field.id.clone(),
                        choices.iter().map(|(id, _)| id.clone()).collect(),
                    );
                }
                Control::Days(days) | Control::Steps(_, days) => {
                    values.lists.insert(field.id.clone(), days.clone());
                }
                Control::Note | Control::Heading | Control::Image { .. } => {}
            }
        }
        let initial_values =
            (dialog.reset.is_some() || dialog.clear_on_save).then(|| values.clone());
        Self {
            core,
            dialog,
            initial_values,
            values,
            inputs,
            areas,
            image_preview: None,
            file_loading: false,
            saving: false,
            error: None,
            pastes: Default::default(),
            failed_pastes: 0,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
    }

    pub fn set(&mut self, id: &str, value: String, cx: &mut Context<Self>) {
        self.values.text.insert(id.into(), value);
        cx.notify();
    }

    pub fn set_selection(&mut self, id: &str, selected: Vec<String>, cx: &mut Context<Self>) {
        self.values.lists.insert(id.into(), selected);
        cx.notify();
    }

    pub fn clear_selection(&mut self, id: &str) {
        self.values.lists.remove(id);
    }

    pub fn select(&mut self, id: &str, value: &str, checked: bool, cx: &mut Context<Self>) {
        let selected = self.values.lists.entry(id.into()).or_default();
        if checked {
            if !selected.iter().any(|item| item == value) {
                selected.push(value.into());
            }
        } else {
            selected.retain(|item| item != value);
        }
        cx.notify();
    }

    pub fn busy(&self, cx: &App) -> bool {
        self.saving
            || self
                .core
                .read(cx)
                .read(|state| state.tourney.pending.is_some())
    }

    fn restore_initial(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(initial) = &self.initial_values {
            self.values = initial.clone();
            for field in &self.dialog.fields {
                if let Some(input) = self.inputs.get(&field.id) {
                    let value = self.values.text(&field.id);
                    let value = if matches!(field.control, Control::Date(_, true)) {
                        crate::views::date_input::date_time_text(value)
                    } else {
                        value.to_owned()
                    };
                    input.update(cx, |input, cx| input.set_value(value, window, cx));
                }
            }
            self.error = None;
            cx.notify();
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut command) = (self.dialog.submit)(&self.values) else {
            return;
        };
        if let TourneyWrite::Create { draft } = &mut command {
            draft.pending_images = self.pending_images();
        }
        if let Some(question) = self
            .dialog
            .confirm
            .as_ref()
            .and_then(|confirm| confirm(&self.values))
        {
            let form = cx.weak_entity();
            super::super::shared::ask_confirm(question, true, window, cx, move |window, cx| {
                let _ = form.update(cx, |this, cx| this.run(command.clone(), window, cx));
            });
        } else {
            self.run(command, window, cx);
        }
    }

    pub fn run(&mut self, command: TourneyWrite, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy(cx) || !self.pastes.is_empty() || self.file_loading {
            return;
        }
        self.saving = true;
        self.error = None;
        cx.notify();
        let core = self.core.clone();
        let settle = core.read(cx).dispatch_and_wait(command);
        cx.spawn_in(window, async move |view, cx| {
            let result = settle.await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.saving = false;
                view.error = result.err().or_else(|| {
                    core.read(cx).read(|state| {
                        state.tourney.action_error.as_ref().map(|error| {
                            super::super::chrome::failure_text(&error.reason, error.kind)
                        })
                    })
                });
                if view.error.is_none() {
                    if view.dialog.clear_on_save {
                        view.restore_initial(window, cx);
                    }
                    if !view.dialog.inline {
                        window.close_dialog(cx);
                    }
                    if let Some(saved) = &view.dialog.on_saved {
                        saved(window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pending_images(&self) -> Vec<PendingImage> {
        let Some(RichText::Create(images)) = &self.dialog.rich_text else {
            return Vec::new();
        };
        images
            .iter()
            .filter(|image| {
                self.areas
                    .keys()
                    .any(|id| self.values.text(id).contains(&image.token))
            })
            .cloned()
            .collect()
    }

    fn paste_image(
        &mut self,
        id: &str,
        image: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(image) = image else {
            self.failed_pastes += 1;
            cx.notify();
            return;
        };
        let Some(area) = self.areas.get(id).cloned() else {
            return;
        };
        // Remove create pictures whose markdown was erased before applying the count limit.
        let pending = self.pending_images();
        if matches!(self.dialog.rich_text, Some(RichText::Create(_)))
            && pending.len() >= super::images::MAX_IMAGES
        {
            self.failed_pastes += 1;
            cx.notify();
            return;
        }
        if self.saving {
            return;
        }
        let (request_id, token) = super::images::paste_token();
        let markdown = format!("\n![image]({token})\n");
        let updated = area.update(cx, |area, cx| {
            area.replace(markdown, window, cx);
            area.value().to_string()
        });
        self.set(id, updated, cx);
        match &mut self.dialog.rich_text {
            Some(RichText::Create(images)) => {
                *images = pending;
                images.push(PendingImage {
                    token,
                    data_url: image,
                });
            }
            Some(RichText::Edit(_)) => {
                self.pastes.push(super::images::Paste {
                    request_id,
                    field: id.to_owned(),
                    token,
                    data_url: image,
                });
                self.upload_next(window, cx);
            }
            None => {}
        }
    }

    fn upload_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(RichText::Edit(tournament_id)) = &self.dialog.rich_text else {
            return;
        };
        let Some(paste) = self.pastes.start() else {
            return;
        };
        let request_id = paste.request_id;
        let command = TourneyWrite::UploadDescImage {
            tournament_id: tournament_id.clone(),
            request_id,
            data_url: paste.data_url.clone(),
        };
        let core = self.core.clone();
        let settled = core.read(cx).dispatch_and_wait(command);
        cx.spawn_in(window, async move |this, cx| {
            let result = settled.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let url = result.ok().and_then(|()| {
                    core.read(cx).read(|state| {
                        state
                            .tourney
                            .desc_image
                            .as_ref()
                            .filter(|answer| answer.request_id == request_id)
                            .and_then(|answer| answer.url.clone())
                            .filter(|url| !url.is_empty())
                    })
                });
                let Some(paste) = this.pastes.finish(request_id) else {
                    return;
                };
                let area = this.areas[&paste.field].clone();
                let updated = area.update(cx, |area, cx| {
                    let text = area.value();
                    let (needle, replacement) = if let Some(url) = &url {
                        (paste.token.clone(), url.as_str())
                    } else {
                        (format!("\n![image]({})\n", paste.token), "")
                    };
                    if let Some(start) = text.find(&needle) {
                        let end = start + needle.len();
                        let prev = area.selected_range();
                        let shift = |position: usize| {
                            if position <= start {
                                position
                            } else if position >= end {
                                position - needle.len() + replacement.len()
                            } else {
                                start + replacement.len()
                            }
                        };
                        area.set_selected_range(start..end, cx);
                        area.replace(replacement, window, cx);
                        area.set_selected_range(shift(prev.start)..shift(prev.end), cx);
                    }
                    area.value().to_string()
                });
                this.set(&paste.field, updated, cx);
                if url.is_none() {
                    this.failed_pastes += 1;
                }
                this.upload_next(window, cx);
            });
        })
        .detach();
    }

    fn pick_image(&mut self, id: String, map: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.file_loading {
            return;
        }
        file_picker::pick(
            Pick::file(t("tournaments.images.title")).filter(
                t("tournaments.images.title"),
                &["png", "jpg", "jpeg", "webp", "gif", "bmp"],
            ),
            window,
            cx,
            move |this, path, window, cx| {
                this.file_loading = true;
                this.error = None;
                cx.notify();
                let loaded = cx.background_spawn(async move { super::images::load(&path) });
                cx.spawn_in(window, async move |view, cx| {
                    let data = loaded.await;
                    let _ = view.update_in(cx, |view, _, cx| {
                        view.file_loading = false;
                        match data {
                            Ok((data, image)) => {
                                view.image_preview = Some(ImageSource::from(image));
                                view.values.flags.insert("remove".into(), false);
                                view.set(&id, data, cx);
                            }
                            Err(key) => {
                                let key = if !map && key == "tournaments.maps.imageUnreadable" {
                                    "tournaments.images.wrongType"
                                } else {
                                    key
                                };
                                view.error = Some(t(key));
                                cx.notify();
                            }
                        }
                    });
                })
                .detach();
            },
        );
    }

    fn control(&self, index: usize, field: &Field, busy: bool, cx: &Context<Self>) -> Div {
        let colors = tokens(cx);
        let id = field.id.as_str();
        let label = field
            .value_label
            .as_ref()
            .map_or_else(|| field.label.clone(), |label| label(&self.values));
        let busy = busy
            || field
                .disabled
                .as_ref()
                .is_some_and(|test| test(&self.values));
        let control = match &field.control {
            Control::Note => {
                return div().child(
                    muted(label.clone(), colors)
                        .text_size(px(12.))
                        .id(("organiser-form-note", index))
                        .role(Role::Label)
                        .aria_value(label),
                );
            }
            Control::Heading => {
                return div().child(
                    div()
                        .id(SharedString::from(field.id.clone()))
                        .role(Role::Heading)
                        .font_weight(FontWeight::SEMIBOLD)
                        .map(|heading| {
                            if self.dialog.inline {
                                heading.child(label)
                            } else {
                                heading
                                    .text_size(px(11.))
                                    .text_color(colors.muted)
                                    .child(label.to_uppercase())
                            }
                        }),
                );
            }
            Control::Days(_) => return self.event_days(label, busy, cx),
            Control::Text(_, true) => {
                let area = Textarea::new(&self.areas[id])
                    .bg(colors.surface_raised)
                    .border_color(colors.border_strong)
                    .aria_label(label.clone())
                    .disabled(self.saving);
                if self.dialog.rich_text.is_some() {
                    let form = cx.weak_entity();
                    let id = id.to_string();
                    area.on_paste(move |clipboard, window, cx| {
                        let Some(image) =
                            clipboard.entries().iter().find_map(|entry| match entry {
                                ClipboardEntry::Image(image) => Some(image),
                                _ => None,
                            })
                        else {
                            return false;
                        };
                        let image = super::images::data_url(image.format, &image.bytes);
                        let id = id.clone();
                        let form = form.clone();
                        window.defer(cx, move |window, cx| {
                            let _ = form
                                .update(cx, |form, cx| form.paste_image(&id, image, window, cx));
                        });
                        true
                    })
                    .into_any_element()
                } else {
                    area.disabled(busy).into_any_element()
                }
            }
            Control::Text(_, false) | Control::Date(_, _) => {
                let input = Input::new(&self.inputs[id])
                    .small()
                    .min_h(px(38.))
                    .bg(colors.surface_raised)
                    .border_color(colors.border_strong)
                    .text_size(crate::text_scale::body())
                    .aria_label(label.clone())
                    .disabled(busy);
                match field.control {
                    Control::Date(_, false) => crate::views::date_input::date_input(
                        format!("organiser-{id}"),
                        &self.inputs[id],
                        input,
                        busy,
                        cx,
                    ),
                    Control::Date(_, true) => crate::views::date_input::date_time_input(
                        format!("organiser-{id}"),
                        &self.inputs[id],
                        input,
                        busy,
                        cx,
                    ),
                    _ => input,
                }
                .into_any_element()
            }
            Control::Toggle(_) => {
                let id = id.to_string();
                return div().child(
                    Checkbox::new(SharedString::from(id.clone()))
                        .text_label(cx, label)
                        .checked(self.values.flag(&id))
                        .disabled(busy)
                        .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                            this.values.flags.insert(id.clone(), *checked);
                            cx.notify();
                        })),
                );
            }
            Control::Select(_, choices) => {
                let current = field
                    .live_choices
                    .as_ref()
                    .map(|choices| choices(self.core.read(cx)));
                let value_choices = field
                    .value_choices
                    .as_ref()
                    .map(|choices| choices(&self.values));
                let choices = current
                    .as_ref()
                    .or(value_choices.as_ref())
                    .unwrap_or(choices);
                let selected = field.selected_value.as_ref().map_or_else(
                    || self.values.text(id).to_string(),
                    |value| value(&self.values),
                );
                let choice_label = choices
                    .iter()
                    .find(|(id, _)| id == &selected)
                    .map(|(_, label)| label.clone())
                    .unwrap_or_else(|| t("tournaments.select"));
                let choices = choices.clone();
                let owner = cx.weak_entity();
                let id = id.to_string();
                button(SharedString::from(id.clone()), choice_label.clone())
                    .h(px(38.))
                    .w_full()
                    .field()
                    .dropdown_caret(true)
                    .font_weight(FontWeight::NORMAL)
                    .accessibility_label(format!("{} ({})", label, choice_label))
                    .disabled(busy || choices.is_empty())
                    .accessible_menu(move |mut menu, _, _| {
                        for (value, label) in &choices {
                            let id = id.clone();
                            let value = value.clone();
                            let owner = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(label.clone())
                                    .checked(value == selected)
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |this, cx| {
                                            this.set(&id, value.clone(), cx)
                                        });
                                    }),
                            );
                        }
                        menu
                    })
                    .into_any_element()
            }
            Control::Chips(choices, _) => actions(colors)
                .children(choices.iter().map(|(value, caption)| {
                    let picked = self.values.list(id).contains(value);
                    let item = value.clone();
                    let id = id.to_owned();
                    button(SharedString::from(format!("{id}-{item}")), caption.clone())
                        .accessibility_label(format!("{label} {caption}"))
                        .toggled(picked)
                        .selected(picked)
                        .disabled(busy)
                        .on_click(
                            cx.listener(move |view, _, _, cx| view.select(&id, &item, !picked, cx)),
                        )
                }))
                .into_any_element(),
            Control::Multiple(choices, _, ordered) => {
                let list = self.values.list(id);
                let mut sorted: Vec<_> = choices.iter().collect();
                if *ordered {
                    sorted.sort_by_key(|(value, _)| {
                        list.iter()
                            .position(|item| item == value)
                            .unwrap_or(usize::MAX)
                    });
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(1))
                    .children(sorted.into_iter().map(|(value, name)| {
                        let position = list.iter().position(|item| item == value);
                        let id = id.to_string();
                        let value = value.clone();
                        let keys = (id.clone(), value.clone());
                        actions(colors)
                            .child(
                                div().flex_1().child(
                                    Checkbox::new(SharedString::from(format!("{id}-{value}")))
                                        .text_label(cx, name.clone())
                                        .checked(position.is_some())
                                        .disabled(busy)
                                        .on_click(cx.listener(
                                            move |this, checked: &bool, _, cx| {
                                                this.select(&id, &value, *checked, cx)
                                            },
                                        )),
                                ),
                            )
                            .when_some(position.filter(|_| *ordered), |row, index| {
                                row.children(Self::order_buttons(
                                    &keys.0,
                                    &keys.1,
                                    name,
                                    index,
                                    list.len(),
                                    busy,
                                    cx,
                                ))
                            })
                    }))
                    .into_any_element()
            }
            Control::Order(choices) => {
                let order = self.values.list(id);
                div()
                    .flex()
                    .flex_col()
                    .gap(colors.space(1))
                    .children(order.iter().enumerate().filter_map(|(index, item)| {
                        let label = &choices.iter().find(|(key, _)| key == item)?.1;
                        Some(
                            actions(colors)
                                .child(div().flex_1().child(label.clone()))
                                .children(Self::order_buttons(
                                    id,
                                    item,
                                    label,
                                    index,
                                    order.len(),
                                    busy,
                                    cx,
                                )),
                        )
                    }))
                    .into_any_element()
            }
            Control::Steps(choices, _) => return self.pool_steps(label, choices, busy, cx),
            Control::Image { map, existing } => {
                let (map, existing) = (*map, *existing);
                let id = id.to_string();
                let attached = !self.values.text(&id).is_empty();
                let loading = self.file_loading;
                actions(colors)
                    .children(
                        self.image_preview
                            .as_ref()
                            .filter(|_| attached)
                            .map(|preview| {
                                crate::http::pictures::img(preview.clone())
                                    .max_h(colors.space(4) * 8.)
                                    .object_fit(ObjectFit::Contain)
                            }),
                    )
                    .child(
                        button(
                            SharedString::from(id.clone()),
                            t(if !map {
                                "tournaments.images.add"
                            } else if attached || existing {
                                "tournaments.maps.replaceImage"
                            } else {
                                "tournaments.maps.chooseImage"
                            }),
                        )
                        .disabled(busy || loading)
                        .on_click(cx.listener({
                            let id = id.clone();
                            move |this, _, window, cx| this.pick_image(id.clone(), map, window, cx)
                        })),
                    )
                    .when(attached, |row| {
                        row.child(
                            button(
                                SharedString::from(format!("{id}-clear")),
                                t("tournaments.maps.discardImage"),
                            )
                            .disabled(busy || loading)
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.image_preview = None;
                                    this.set(&id, String::new(), cx);
                                },
                            )),
                        )
                    })
                    .into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(colors.space(1))
            .child(
                muted(label.to_uppercase(), colors)
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(control)
    }

    fn pool_steps(&self, label: String, choices: &Choices, busy: bool, cx: &Context<Self>) -> Div {
        let colors = tokens(cx);
        let steps = self.values.list("steps");
        let default = if steps.len().is_multiple_of(2) {
            "ban:A"
        } else {
            "ban:B"
        };
        div()
            .flex()
            .flex_col()
            .gap(colors.space(2))
            .child(label)
            .child(muted(t("tournaments.pools.orderHint"), colors))
            .children(steps.iter().enumerate().map(|(index, step)| {
                let value = step.clone();
                let options = choices.clone();
                let owner = cx.weak_entity();
                let label = options
                    .iter()
                    .find(|(key, _)| key == step)
                    .map_or_else(|| t("tournaments.select"), |(_, label)| label.clone());
                actions(colors)
                    .child(div().child((index + 1).to_string()))
                    .child(
                        button(("pool-step-choice", index), label.clone())
                            .dropdown_caret(true)
                            .font_weight(FontWeight::NORMAL)
                            .accessibility_label(format!(
                                "{} {} ({label})",
                                t("tournaments.pools.order"),
                                index + 1
                            ))
                            .disabled(busy)
                            .accessible_menu(move |mut menu, _, _| {
                                for (key, caption) in &options {
                                    let item = key.clone();
                                    let owner = owner.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(caption.clone())
                                            .checked(*key == value)
                                            .on_click(move |_, _, cx| {
                                                let _ = owner.update(cx, |form, cx| {
                                                    if let Some(step) = form
                                                        .values
                                                        .lists
                                                        .get_mut("steps")
                                                        .and_then(|steps| steps.get_mut(index))
                                                    {
                                                        *step = item.clone();
                                                        cx.notify();
                                                    }
                                                });
                                            }),
                                    );
                                }
                                menu
                            }),
                    )
                    .child(
                        button(
                            ("pool-step-remove", index),
                            t("tournaments.pools.removeStep"),
                        )
                        .disabled(busy)
                        .on_click(cx.listener(move |form, _, _, cx| {
                            if let Some(steps) = form
                                .values
                                .lists
                                .get_mut("steps")
                                .filter(|steps| index < steps.len())
                            {
                                steps.remove(index);
                                cx.notify();
                            }
                        })),
                    )
            }))
            .child(
                actions(colors).child(
                    button("pool-step-add", t("tournaments.pools.addStep"))
                        .disabled(busy)
                        .on_click(cx.listener(move |form, _, _, cx| {
                            form.values
                                .lists
                                .entry("steps".into())
                                .or_default()
                                .push(default.into());
                            cx.notify();
                        })),
                ),
            )
    }

    fn event_days(&self, label: String, busy: bool, cx: &Context<Self>) -> Div {
        let colors = tokens(cx).clone();
        let date = self.values.text("event-date");
        let mut days = self.values.list("days").to_vec();
        if days.is_empty() {
            days.extend(date.trim().get(..10).map(str::to_owned));
        }
        let removable = days.len() > 1;
        let candidate = self.values.text("add-day").trim().to_owned();
        let can_add = self.values.day("add-day").is_some_and(|day| day.is_some())
            && !days.contains(&candidate);
        let add_days = days.clone();
        div()
            .flex()
            .flex_col()
            .gap(colors.space(1))
            .child(label)
            .children(days.into_iter().map(|day| {
                let remaining = add_days
                    .iter()
                    .filter(|held| **held != day)
                    .cloned()
                    .collect::<Vec<_>>();
                let display = crate::datetime::parse_instant(&day)
                    .map(|seconds| {
                        crate::datetime::full_date(&crate::datetime::LocalTime::at(seconds, 0))
                    })
                    .unwrap_or_else(|| day.clone());
                actions(&colors).child(display).when(removable, |row| {
                    row.child(
                        button(
                            SharedString::from(format!("remove-day-{day}")),
                            t("tournaments.form.removeDay"),
                        )
                        .disabled(busy)
                        .on_click(cx.listener(
                            move |form, _, window, cx| {
                                form.set_schedule(remaining.clone(), window, cx);
                            },
                        )),
                    )
                })
            }))
            .child(
                actions(&colors)
                    .child(
                        Input::new(&self.inputs["add-day"])
                            .small()
                            .min_h(px(32.))
                            .bg(colors.bg)
                            .text_size(crate::text_scale::body())
                            .aria_label(t("tournaments.form.addDay"))
                            .disabled(busy),
                    )
                    .child(
                        button("add-event-day", t("tournaments.form.addDay"))
                            .disabled(busy || !can_add)
                            .on_click(cx.listener(move |form, _, window, cx| {
                                let mut days = add_days.clone();
                                days.push(candidate.clone());
                                days.sort();
                                form.set_schedule(days, window, cx);
                                form.inputs["add-day"].update(cx, |input, cx| {
                                    input.set_value("", window, cx);
                                });
                                form.set("add-day", String::new(), cx);
                            })),
                    ),
            )
            .child(muted(t("tournaments.form.eventDaysHint"), &colors))
    }

    fn set_schedule(&mut self, days: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(first) = days.first() {
            let time = self
                .values
                .text("event-date")
                .trim()
                .get(11..)
                .unwrap_or("00:00");
            let value = format!("{first} {time}");
            self.set("schedule-day", value.clone(), cx);
            self.inputs["event-date"].update(cx, |input, cx| {
                input.set_value(crate::views::date_input::date_time_text(&value), window, cx);
            });
            self.set("event-date", value, cx);
            self.values.lists.insert("days".into(), days);
        }
    }

    fn order_buttons(
        id: &str,
        item: &str,
        label: &str,
        index: usize,
        len: usize,
        busy: bool,
        cx: &Context<Self>,
    ) -> [Button; 2] {
        [
            (
                "tournaments.admin.seedUp",
                IconName::ChevronUp,
                index.checked_sub(1),
            ),
            (
                "tournaments.admin.seedDown",
                IconName::ChevronDown,
                (index + 1 < len).then_some(index + 1),
            ),
        ]
        .map(|(key, icon, adjacent)| {
            let list_id = id.to_string();
            button(SharedString::from(format!("{id}-{item}-{key}")), "")
                .icon(icon)
                .accessibility_label(format!("{} ({label})", t(key)))
                .tooltip(t(key))
                .disabled(busy || adjacent.is_none())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((list, adjacent)) =
                        this.values.lists.get_mut(&list_id).zip(adjacent)
                    {
                        if index < list.len() && adjacent < list.len() {
                            list.swap(index, adjacent);
                            cx.notify();
                        }
                    }
                }))
        })
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = tokens(cx).clone();
        let busy = self.busy(cx);
        let mut extra = self
            .dialog
            .extra
            .clone()
            .map(|extra| extra(self, window, cx));
        let extra_below = self.dialog.extra_below;
        let top = self.dialog.top.clone().map(|top| top(self, window, cx));
        let can_submit = !busy
            && self.pastes.is_empty()
            && !self.file_loading
            && (self.dialog.submit)(&self.values).is_some();
        let visible = self.dialog.fields.iter().enumerate().filter(|(_, field)| {
            field
                .visible
                .as_ref()
                .is_none_or(|visible| visible(&self.values))
        });
        let mut fields = div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .pb(colors.space(1))
            .children(top);
        if self.dialog.inline {
            let mut section = None;
            for (index, field) in visible {
                let control = self.control(index, field, busy, cx);
                if matches!(field.control, Control::Heading) {
                    fields = fields.children(section.take());
                    section = Some(
                        stack(&colors)
                            .p(colors.space(3))
                            .bg(colors.surface)
                            .border_1()
                            .border_color(colors.border)
                            .rounded(colors.radius("md"))
                            .child(control),
                    );
                } else if let Some(group) = section.take() {
                    section = Some(group.child(control));
                } else {
                    fields = fields.child(control);
                }
            }
            fields = fields.children(section);
        } else {
            // `fieldset.tournament-field`: a heading opens a bordered group, and
            // the short controls that follow each other in it share a row.
            fields = fields.gap(colors.space(4));
            let mut section: Option<Div> = None;
            let mut row: Option<Div> = None;
            for (index, field) in visible {
                let control = self.control(index, field, busy, cx);
                if matches!(field.control, Control::Heading) {
                    if let Some(group) = section.take() {
                        fields = fields.child(group.children(row.take()));
                    }
                    section = Some(
                        div()
                            .flex()
                            .flex_col()
                            .gap(colors.space(3))
                            .p(colors.space(3))
                            .border_1()
                            .border_color(colors.border)
                            .rounded(colors.radius("md"))
                            .child(control),
                    );
                } else if let Some(group) = section.take() {
                    if field.is_short() {
                        row = Some(
                            row.unwrap_or_else(|| {
                                div().flex().flex_wrap().items_start().gap(colors.space(3))
                            })
                            .child(
                                control
                                    .flex_grow(1.)
                                    .flex_shrink(1.)
                                    .flex_basis(px(140.))
                                    .min_w_0(),
                            ),
                        );
                        section = Some(group);
                    } else {
                        section = Some(group.children(row.take()).child(control));
                    }
                } else {
                    fields = fields.child(control);
                }
                if extra_below == Some(field.id.as_str()) {
                    if let Some(group) = section.take() {
                        section = Some(group.children(row.take()).children(extra.take()));
                    } else {
                        fields = fields.children(extra.take());
                    }
                }
            }
            if let Some(group) = section {
                fields = fields.child(group.children(row));
            }
        }
        let fields = fields.children(extra);
        div()
            .flex()
            .flex_col()
            .gap(colors.space(3))
            .child(crate::scrollbars::panel(
                div()
                    .id("organiser-dialog-fields")
                    .when(!self.dialog.inline, |fields| {
                        fields
                            .track_scroll(&self.scroll)
                            .max_h((window.viewport_size().height - px(195.)).max(px(110.)))
                            .overflow_y_scroll()
                            .pr(px(12.))
                    })
                    .child(fields),
                Some(&self.scroll),
            ))
            .children(self.error.as_ref().map(|error| {
                div()
                    .id("organiser-dialog-error")
                    .role(Role::Alert)
                    .text_color(colors.color("error-text"))
                    .child(error.clone())
            }))
            .when(!self.pastes.is_empty(), |view| {
                view.child(muted(
                    crate::i18n::t_count(
                        "tournaments.form.imagesUploading",
                        self.pastes.len() as i64,
                    ),
                    &colors,
                ))
            })
            .when(self.failed_pastes > 0, |view| {
                view.child(div().text_color(colors.color("error-text")).child(
                    crate::i18n::t_count("tournaments.form.imagesFailed", self.failed_pastes),
                ))
            })
            .child(
                actions(&colors)
                    .justify_end()
                    .when(!self.dialog.inline, |footer| {
                        footer.child(
                            button(
                                "organiser-cancel",
                                self.dialog.cancel.clone().unwrap_or_else(|| {
                                    t(if self.dialog.save.is_empty() {
                                        "common.close"
                                    } else {
                                        "common.cancel"
                                    })
                                }),
                            )
                            .raised()
                            .disabled(self.saving || !self.pastes.is_empty() || self.file_loading)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                    })
                    .children(self.dialog.reset.clone().map(|label| {
                        button("organiser-reset", label)
                            .disabled(busy)
                            .on_click(cx.listener(|form, _, window, cx| {
                                form.restore_initial(window, cx);
                            }))
                    }))
                    .when(!self.dialog.save.is_empty(), |footer| {
                        footer.child(
                            button(
                                "organiser-save",
                                self.dialog
                                    .saving_label
                                    .as_ref()
                                    .filter(|_| self.saving)
                                    .unwrap_or(&self.dialog.save)
                                    .clone(),
                            )
                            .primary()
                            .disabled(!can_submit)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                        )
                    }),
            )
    }
}

pub(super) fn load_status(
    status: &TourneyLoadStatus,
    colors: &crate::theme::Tokens,
) -> Option<Div> {
    match status {
        TourneyLoadStatus::Loading => Some(muted(t("tournaments.loading"), colors)),
        TourneyLoadStatus::Failed { reason, kind } => Some(
            div()
                .text_color(colors.color("error-text"))
                .child(super::super::chrome::failure_text(reason, *kind)),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{local_input, local_seconds};
    use crate::views::date_input::{date_time_text, date_time_value};

    #[test]
    fn manage_dates_round_trip_and_reject_invalid_days() {
        let timestamp = 1_795_800_123;
        assert_eq!(
            local_seconds(&local_input(Some(timestamp))),
            Some(timestamp)
        );
        let rendered = date_time_text(&local_input(Some(timestamp)));
        assert_eq!(local_seconds(&date_time_value(&rendered)), Some(timestamp));
        assert_eq!(date_time_value(""), "");
        assert_eq!(date_time_value("2026-11-27"), "2026-11-27");
        assert!(local_seconds("2026-02-30 10:30").is_none());
        assert!(local_seconds("2026-11-27 24:00").is_none());
    }
}
