use super::{El, Page, ScrollSpec, Startup, TextEdit, Tx, col, control, text, theme};
use crate::store::CompanySettings;
use rune::{Color, row};

#[derive(Clone, Copy)]
enum Section {
    Shop,
    Contact,
    Bank,
    Reorder,
}

use Section::*;

impl Section {
    fn title(self) -> &'static str {
        match self {
            Shop => "Shop details",
            Contact => "Contact and address",
            Bank => "Banking",
            Reorder => "Reorder defaults",
        }
    }

    fn fields(self, shop: &CompanySettings) -> Vec<(&'static str, TextEdit)> {
        let edit = |value: &str| TextEdit::new(value);
        match self {
            Shop => vec![
                ("Store name", edit(&shop.name)), ("GSTIN", edit(&shop.gstin)),
                ("State or GST code", edit(&shop.state)), ("Invoice prefix", edit(&shop.prefix)),
            ],
            Contact => vec![
                ("Phone", edit(&shop.phone)), ("Email", edit(&shop.email)),
                ("Address", edit(&shop.address)), ("Address line 2", edit(&shop.address_line2)),
                ("City", edit(&shop.city)), ("Pincode", edit(&shop.pincode)),
            ],
            Bank => vec![
                ("Account holder", edit(&shop.holder)), ("Bank name", edit(&shop.bank)),
                ("Account number", edit(&shop.account)), ("Branch and IFSC", edit(&shop.branch_ifsc)),
            ],
            Reorder => vec![
                ("Reorder point", edit(&shop.point.to_string())),
                ("Order quantity", edit(&shop.quantity.to_string())),
                ("Lead time (days)", edit(&shop.days.to_string())),
                ("Safety multiplier", edit(&shop.safety.to_string())),
            ],
        }
    }
}

#[derive(Default)]
pub(super) struct Editor {
    custom_key: Option<String>,
    custom_offset: usize,
    library: Option<(&'static str, usize)>,
    section: Option<Section>,
    fields: Vec<(&'static str, TextEdit)>,
}

impl Editor {
    fn apply(&self, section: Section, shop: &mut CompanySettings)
        -> Result<(), (&'static str, &'static str)>
    {
        let value = |i: usize| self.fields[i].1.text.trim();
        match section {
            Shop => {
                shop.name = value(0).into();
                shop.gstin = value(1).into();
                shop.state = value(2).into();
                shop.prefix = value(3).into();
            }
            Contact => {
                shop.phone = value(0).into();
                shop.email = value(1).into();
                shop.address = value(2).into();
                shop.address_line2 = value(3).into();
                shop.city = value(4).into();
                shop.pincode = value(5).into();
            }
            Bank => {
                shop.holder = value(0).into();
                shop.bank = value(1).into();
                shop.account = value(2).into();
                shop.branch_ifsc = value(3).into();
            }
            Reorder => {
                let count = |i| value(i).parse::<u32>()
                    .map_err(|_| (self.fields[i].0, "Enter a whole number of zero or more."));
                shop.point = count(0)?;
                shop.quantity = count(1)?;
                shop.days = count(2)?;
                shop.safety = value(3).parse()
                    .map_err(|_| ("Safety multiplier", "Enter a number of at least 1."))?;
            }
        }
        shop.validate()
    }
}

impl Startup {
    fn edit_settings(&mut self, section: Section, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else { return };
        let Ok(shop) = session.settings(self.companies[*i].id) else {
            self.notice = "Unable to read company settings.";
            return;
        };
        self.editor = Editor { section: Some(section), fields: section.fields(&shop), ..Editor::default() };
        self.notice = "";
        tx.focus_when_shown("setting-0", true);
    }

    fn edit_custom(&mut self, key: Option<&str>, offset: usize, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else { return };
        let values = match key {
            None => Default::default(),
            Some(key) => match session.custom_definition(self.companies[*i].id, key) {
                Ok(values) => values,
                Err(_) => { self.notice = "Unable to load preset."; return; }
            },
        };
        let fields = ["Preset name", "Aliases", "Required fields", "Optional fields"]
            .into_iter().zip(values).map(|(name, value)| (name, TextEdit::new(&value))).collect();
        self.editor = Editor { fields, custom_key: key.map(str::to_owned), custom_offset: offset,
            ..Editor::default() };
        self.notice = "";
        tx.focus_when_shown("setting-0", true);
    }

    fn library(&mut self, kind: &'static str, offset: usize, tx: &mut Tx) {
        self.editor = Editor { library: Some((kind, offset)), ..Editor::default() };
        self.notice = "";
        tx.focus_when_shown(if kind == "Custom presets" { "new-custom" } else { "choice-0" }, true);
    }

    fn close_editor(&mut self, tx: &mut Tx) {
        if self.editor.section.is_none() && !self.editor.fields.is_empty() {
            self.library("Custom presets", self.editor.custom_offset, tx);
            return;
        }
        if self.editor.library.is_some() {
            tx.focus_when_shown("classifications", true);
        }
        if let Some(section) = self.editor.section {
            tx.focus_when_shown(section.title(), true);
        }
        self.editor = Editor::default();
        self.notice = "";
    }

    fn save_settings(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else { return };
        let company = self.companies[*i].id;
        let Some(section) = self.editor.section else {
            let [name, aliases, required, optional] = self.editor.fields.as_slice() else { return };
            if session.save_custom(company, self.editor.custom_key.as_deref(), &name.1.text,
                &aliases.1.text, &required.1.text, &optional.1.text).is_err() {
                self.notice = "Unable to save. Check the name, aliases and fields for blanks or duplicates.";
                tx.focus("setting-0", true);
                return;
            }
            self.close_editor(tx);
            self.notice = "Custom preset saved";
            return;
        };
        let Ok(mut shop) = session.settings(company) else {
            self.notice = "Unable to read company settings.";
            return;
        };
        if let Err((field, message)) = self.editor.apply(section, &mut shop) {
            if let Some(i) = self.editor.fields.iter().position(|(label, _)| *label == field) {
                self.notice = message;
                tx.focus(format!("setting-{i}"), true);
            } else {
                self.notice = "Complete Shop details first.";
            }
            return;
        }
        if session.save_settings(company, &shop).is_err() {
            self.notice = "Unable to save. Check local storage and try again.";
            return;
        }
        self.close_editor(tx);
        self.notice = match section {
            Shop => "Shop details saved",
            Contact => "Contact and address saved",
            Bank => "Banking saved",
            Reorder => "Reorder defaults saved",
        };
    }
}

pub(super) fn view(body: El, s: &Startup, p: &theme::Palette, w: f32, company: &super::Company, current: u64) -> El {
    let width = (w - 32.).clamp(1., 600.);
    let pad = if width < 480. { 14. } else { 22. };
    let label = |value: &str| text(value.to_owned()).font(theme::BODY.lh(20.)).wrap();
    let mut card = col().w(width).gap(10.).padding(pad).fill(p.card).border(1., p.border)
        .radius(theme::RADIUS).shadow(3., 12., Color::default().alpha(0.07));
    let fallback = if s.editor.fields.is_empty() { "Settings" } else { "Custom preset" };
    let title = s.editor.library.map_or_else(|| s.editor.section.map_or(fallback, Section::title),
        |(kind, _)| kind);
    card = card.child(text(title).font(theme::TITLE))
        .child(label(&format!("Local books · {}", company.label)).color(p.muted_foreground));
    if !s.notice.is_empty() {
        let color = if s.editor.section.is_some() { p.destructive } else { p.foreground };
        card = card.child(label(s.notice).label(s.notice).color(color));
    }
    if let Some((kind, offset)) = s.editor.library {
        use super::onboarding::button;
        let Page::Open(session, ..) = &s.page else { return body };
        let id = company.id;
        let prefix = match kind {
            "Custom presets" => "custom:",
            "Categories" => "category:",
            "System presets" => "preset:",
            _ => "group:",
        };
        if let Ok(rows) = session.classifications(id) {
            let choices: Vec<_> = rows.into_iter().filter(|r| r.0.starts_with(prefix)).collect();
            const PAGE: usize = 7;
            if kind == "Custom presets" {
                card = card.child(label("Disabling a preset keeps saved item values.").color(p.muted_foreground))
                    .child(button(p, "new-custom", "Create custom preset", move |s, tx| s.edit_custom(None, offset, tx)));
            } else {
                card = card.child(label("Changes save immediately. Enabling presets also enables their categories. Existing items keep their classifications.").color(p.muted_foreground));
            }
            for (index, (target, name, enabled)) in choices.iter().skip(offset).take(PAGE).enumerate() {
                if kind == "Custom presets" {
                    let key = target.clone();
                    card = card.child(button(p, &format!("edit-{index}"), &format!("Edit {name}"),
                        move |s, tx| s.edit_custom(Some(&key), offset, tx)));
                }
                let next = !enabled;
                let action = if next { "Enable" } else { "Disable" };
                let target = target.clone();
                card = card.child(button(p, &format!("choice-{index}"), &format!("{action} {name}"),
                    move |s, tx| {
                        let Page::Open(session, ..) = &s.page else { return };
                        s.notice = if session.set_classification(id, &target, next).is_ok() {
                            "Changes saved"
                        } else {
                            "Unable to save classification."
                        };
                        tx.focus(format!("choice-{index}"), true);
                    }));
            }
            if offset > 0 {
                card = card.child(button(p, "previous", "Previous page",
                    move |s, tx| s.library(kind, offset - PAGE, tx)));
            }
            if offset + PAGE < choices.len() {
                card = card.child(button(p, "next", "Next page",
                    move |s, tx| s.library(kind, offset + PAGE, tx)));
            }
        } else {
            card = card.child(label("Unable to load classifications."));
        }
        for (key, title) in [("groups", "Preset groups"), ("categories", "Categories"), ("presets", "System presets"), ("custom", "Custom presets")] {
            if title != kind {
                card = card.child(button(p, key, title, move |s, tx| s.library(title, 0, tx)));
            }
        }
        card = card.child(button(p, "close-library", "Back to Settings", Startup::close_editor));
    } else if !s.editor.fields.is_empty() {
        let note = match s.editor.section {
            Some(Shop) => "Store name is required. A blank prefix uses INV.",
            Some(Contact | Bank) => "All fields are optional.",
            Some(Reorder) => "Point and quantity can be zero. Lead time and multiplier start at 1.",
            None => "Enter a unique name. Separate aliases and field names with commas. Use up to 60 characters per entry.",
        };
        card = card.child(label(note).color(p.muted_foreground));
        for (i, (name, edit)) in s.editor.fields.iter().enumerate() {
            card = card.child(col().gap(4.).w_full().child(label(name))
                .child(super::super::field(p, edit, (*name).into()).w_full()
                    .key(format!("setting-{i}"))
                    .on_edit(move |s: &mut Startup| &mut s.editor.fields[i].1)
                    .on_input_change(|s: &mut Startup, _| s.notice = "")));
        }
        card = card.child(super::onboarding::button(p, "save", "Save changes", Startup::save_settings))
            .child(super::onboarding::button(p, "cancel", "Cancel", Startup::close_editor));
    } else {
        let duration = |m| if m == 0 { "Never".to_owned() } else { format!("{m} minutes") };
        card = card.child(label("Lock after inactivity"))
            .child(label(&format!("Current: {}", duration(current))).color(p.muted_foreground));
        let mut choices = row().gap(6.);
        let id = company.id;
        for minutes in [5, 15, 30, 60, 0] {
            let selected = minutes == current;
            let short = if minutes == 0 { "Never".into() } else { format!("{minutes}m") };
            choices = choices.child(control(p, &format!("idle-{minutes}"), &duration(minutes), move |s, tx| {
                let Page::Open(session, ..) = &mut s.page else { return };
                s.notice = if session.set_timeout(id, minutes).is_ok() {
                    "Saved"
                } else {
                    "Unable to save the inactivity timeout."
                };
                s.check_idle(true, tx);
            }).w((width - 2. * pad - 26.) / 5.).h(38.).center().radius(8.)
                .border(1., p.border).fill(if selected { p.primary } else { p.card })
                .child(label(&short).color(if selected { p.primary_foreground } else { p.foreground })));
        }
        card = card.child(choices).child(col().w_full().h(1.).fill(p.border));
        for section in [Shop, Contact, Bank, Reorder] {
            card = card.child(super::onboarding::button(p, section.title(), section.title(),
                move |s, tx| s.edit_settings(section, tx)));
        }
        card = card.child(super::onboarding::button(p, "clear-cache", "Clear cache", move |s, _| {
            let Page::Open(session, ..) = &s.page else { return };
            s.notice = if session.clear_cache(id).is_ok() {
                s.shell.discard_summary();
                "Local cache cleared."
            } else {
                "Unable to clear local cache."
            };
        }));
        card = card.child(super::onboarding::button(p, "classifications", "Categories and presets",
            |s, tx| s.library("Preset groups", 0, tx)));
        card = card.child(super::onboarding::button(p, "books", "Back to books", |s, tx| {
            s.settings = false;
            s.notice = "";
            tx.focus_when_shown("settings", true);
        }));
    }
    body.radial_gradient([0.1, 0.], w.max(400.) * 0.7, [(0., p.primary.alpha(0.12)), (1., p.background)])
        .scroll(ScrollSpec::default()).py(24.)
        .child(row().child(col().w(((w - width) / 2.).max(0.))).child(card))
}
