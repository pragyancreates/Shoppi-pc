mod presets;
use super::{El, Page, ScrollSpec, Startup, TextEdit, Tx, col, control, text, theme};
use super::{
    caption,
    onboarding::button,
    shell::{glass, icons},
};
use crate::store::CompanySettings;
pub(super) use presets::dialog;
use rune::{Align, Color, TextStyle, icon, row};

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
                ("Store name", edit(&shop.name)),
                ("GSTIN", edit(&shop.gstin)),
                ("State or GST code", edit(&shop.state)),
                ("Invoice prefix", edit(&shop.prefix)),
            ],
            Contact => vec![
                ("Phone", edit(&shop.phone)),
                ("Email", edit(&shop.email)),
                ("Address", edit(&shop.address)),
                ("Address line 2", edit(&shop.address_line2)),
                ("City", edit(&shop.city)),
                ("Pincode", edit(&shop.pincode)),
            ],
            Bank => vec![
                ("Account holder", edit(&shop.holder)),
                ("Bank name", edit(&shop.bank)),
                ("Account number", edit(&shop.account)),
                ("Branch and IFSC", edit(&shop.branch_ifsc)),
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
    tab: usize,
    pub(super) speed_error: bool,
    presets: presets::State,
    states: bool,
    query: Option<TextEdit>,
    category: Option<(String, TextEdit, bool)>,
    confirm_cache: bool,
    custom_key: Option<String>,
    custom_offset: usize,
    library: Option<(&'static str, usize)>,
    section: Option<Section>,
    fields: Vec<(&'static str, TextEdit)>,
}

impl Editor {
    fn apply(
        &self,
        section: Section,
        shop: &mut CompanySettings,
    ) -> Result<(), (&'static str, &'static str)> {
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
                let count = |i| {
                    value(i)
                        .parse::<u32>()
                        .map_err(|_| (self.fields[i].0, "Enter a whole number of zero or more."))
                };
                shop.point = count(0)?;
                shop.quantity = count(1)?;
                shop.days = count(2)?;
                shop.safety = value(3)
                    .parse()
                    .map_err(|_| ("Safety multiplier", "Enter a number of at least 1."))?;
            }
        }
        shop.validate()
    }
}

impl Startup {
    fn edit_custom(&mut self, key: Option<&str>, offset: usize, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else {
            return;
        };
        if let Some(target) = key
            && let Ok(Some(t)) = session.template(self.companies[*i].id, target)
        {
            if let Ok([label, ..]) = session.custom_definition(self.companies[*i].id, target) {
                self.begin_template(target, &label, t, tx);
            }
            return;
        }
        let values = match key {
            None => Default::default(),
            Some(key) => match session.custom_definition(self.companies[*i].id, key) {
                Ok(values) => values,
                Err(_) => {
                    self.notice = "Unable to load preset.";
                    return;
                }
            },
        };
        let fields = [
            "Preset name",
            "Aliases",
            "Required fields",
            "Optional fields",
        ]
        .into_iter()
        .zip(values)
        .map(|(name, value)| (name, TextEdit::new(&value)))
        .collect();
        self.editor = Editor {
            tab: 6,
            fields,
            custom_key: key.map(str::to_owned),
            custom_offset: offset,
            ..Editor::default()
        };
        self.notice = "";
        tx.focus_when_shown("setting-0", true);
    }

    fn library(&mut self, kind: &'static str, offset: usize, tx: &mut Tx) {
        self.editor = Editor {
            tab: 6,
            library: Some((kind, offset)),
            ..Editor::default()
        };
        self.notice = "";
        tx.focus_when_shown(
            if kind == "Custom presets" {
                "new-custom"
            } else {
                "choice-0"
            },
            true,
        );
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
        self.editor = Editor {
            tab: 6,
            ..Default::default()
        };
        self.notice = "";
    }

    fn save_settings(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, _) = &self.page else {
            return;
        };
        let company = self.companies[*i].id;
        let Some(section) = self.editor.section else {
            let [name, aliases, required, optional] = self.editor.fields.as_slice() else {
                return;
            };
            if session
                .save_custom(
                    company,
                    self.editor.custom_key.as_deref(),
                    &name.1.text,
                    &aliases.1.text,
                    &required.1.text,
                    &optional.1.text,
                )
                .is_err()
            {
                self.notice =
                    "Unable to save. Check the name, aliases and fields for blanks or duplicates.";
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
            if let Some(i) = self
                .editor
                .fields
                .iter()
                .position(|(label, _)| *label == field)
            {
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

pub(super) fn view(
    body: El,
    s: &Startup,
    p: &theme::Palette,
    w: f32,
    company: &super::Company,
) -> El {
    let width = (w - 32.).clamp(1., 600.);
    let pad = if width < 480. { 14. } else { 22. };
    let label = |value: &str| text(value.to_owned()).font(theme::BODY.lh(20.)).wrap();
    let mut card = col()
        .w(width)
        .gap(10.)
        .padding(pad)
        .fill(p.card)
        .border(1., p.border)
        .radius(theme::RADIUS)
        .shadow(3., 12., Color::default().alpha(0.07));
    let fallback = if s.editor.fields.is_empty() {
        "Settings"
    } else {
        "Custom preset"
    };
    let title = s.editor.library.map_or_else(
        || s.editor.section.map_or(fallback, Section::title),
        |(kind, _)| kind,
    );
    card = card
        .child(text(title).font(theme::TITLE))
        .child(label(&format!("Local books · {}", company.label)).color(p.muted_foreground));
    if !s.notice.is_empty() {
        let color = if s.editor.section.is_some() {
            p.destructive
        } else {
            p.foreground
        };
        card = card.child(label(s.notice).label(s.notice).color(color));
    }
    if let Some((kind, offset)) = s.editor.library {
        use super::onboarding::button;
        let Page::Open(session, ..) = &s.page else {
            return body;
        };
        let id = company.id;
        let prefix = match kind {
            "Custom presets" => "custom:",
            "Categories" => "category:",
            "System presets" => "preset:",
            _ => "group:",
        };
        if let Ok(rows) = session.classifications(id) {
            let choices: Vec<_> = rows
                .into_iter()
                .filter(|r| r.0.starts_with(prefix))
                .collect();
            const PAGE: usize = 7;
            if kind == "Custom presets" {
                card = card
                    .child(
                        label("Disabling a preset keeps saved item values.")
                            .color(p.muted_foreground),
                    )
                    .child(button(
                        p,
                        "new-custom",
                        "Create custom preset",
                        move |s, tx| s.edit_custom(None, offset, tx),
                    ));
            } else {
                card = card.child(label("Changes save immediately. Enabling presets also enables their categories. Existing items keep their classifications.").color(p.muted_foreground));
            }
            for (index, (target, name, enabled)) in
                choices.iter().skip(offset).take(PAGE).enumerate()
            {
                if kind == "Custom presets" {
                    let key = target.clone();
                    card = card.child(button(
                        p,
                        &format!("edit-{index}"),
                        &format!("Edit {name}"),
                        move |s, tx| s.edit_custom(Some(&key), offset, tx),
                    ));
                }
                let next = !enabled;
                let action = if next { "Enable" } else { "Disable" };
                let target = target.clone();
                card = card.child(button(
                    p,
                    &format!("choice-{index}"),
                    &format!("{action} {name}"),
                    move |s, tx| {
                        let Page::Open(session, ..) = &s.page else {
                            return;
                        };
                        s.notice = if session.set_classification(id, &target, next).is_ok() {
                            "Changes saved"
                        } else {
                            "Unable to save classification."
                        };
                        tx.focus(format!("choice-{index}"), true);
                    },
                ));
            }
            if offset > 0 {
                card = card.child(button(p, "previous", "Previous page", move |s, tx| {
                    s.library(kind, offset - PAGE, tx)
                }));
            }
            if offset + PAGE < choices.len() {
                card = card.child(button(p, "next", "Next page", move |s, tx| {
                    s.library(kind, offset + PAGE, tx)
                }));
            }
        } else {
            card = card.child(label("Unable to load classifications."));
        }
        for (key, title) in [
            ("groups", "Preset groups"),
            ("categories", "Categories"),
            ("presets", "System presets"),
            ("custom", "Custom presets"),
        ] {
            if title != kind {
                card = card.child(button(p, key, title, move |s, tx| s.library(title, 0, tx)));
            }
        }
        card = card.child(button(
            p,
            "close-library",
            "Back to Settings",
            Startup::close_editor,
        ));
    } else if !s.editor.fields.is_empty() {
        let note = match s.editor.section {
            Some(Shop) => "Store name is required. A blank prefix uses INV.",
            Some(Contact | Bank) => "All fields are optional.",
            Some(Reorder) => "Point and quantity can be zero. Lead time and multiplier start at 1.",
            None => {
                "Enter a unique name. Separate aliases and field names with commas. Use up to 60 characters per entry."
            }
        };
        card = card.child(label(note).color(p.muted_foreground));
        for (i, (name, edit)) in s.editor.fields.iter().enumerate() {
            card = card.child(
                col().gap(4.).w_full().child(label(name)).child(
                    super::super::field(p, edit, (*name).into())
                        .w_full()
                        .key(format!("setting-{i}"))
                        .on_edit(move |s: &mut Startup| &mut s.editor.fields[i].1)
                        .on_input_change(|s: &mut Startup, _| s.notice = ""),
                ),
            );
        }
        card = card
            .child(super::onboarding::button(
                p,
                "save",
                "Save changes",
                Startup::save_settings,
            ))
            .child(super::onboarding::button(
                p,
                "cancel",
                "Cancel",
                Startup::close_editor,
            ));
    }
    body.radial_gradient(
        [0.1, 0.],
        w.max(400.) * 0.7,
        [(0., p.primary.alpha(0.12)), (1., p.background)],
    )
    .scroll(ScrollSpec::default())
    .py(24.)
    .child(row().child(col().w(((w - width) / 2.).max(0.))).child(card))
}

const TABS: [&str; 7] = [
    "Shop Owner Info",
    "Categories",
    "Reorder Defaults",
    "Users",
    "WhatsApp Business",
    "System",
    "Presets",
];

impl Startup {
    pub(super) fn open_settings_tab(&mut self, tab: usize, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        self.speed.discard();
        self.notice = "";
        self.editor = Editor {
            tab,
            query: Some(TextEdit::new("")),
            ..Default::default()
        };
        let Ok(shop) = session.settings(id) else {
            self.notice = "Unable to read company settings.";
            return;
        };
        if tab == 0 {
            self.editor.fields = [Shop, Contact, Bank]
                .into_iter()
                .flat_map(|section| section.fields(&shop))
                .collect();
            self.editor.section = Some(Shop);
        } else if tab == 2 {
            self.editor.fields = Reorder.fields(&shop);
            self.editor.section = Some(Reorder);
        }
        tx.scroll_to("workspace", 0., 0.);
        tx.focus_when_shown(format!("settings-tab-{tab}"), false);
    }

    pub(super) fn settings_key(&mut self, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
        use rune::Key;
        if event.key == Key::Escape {
            if self.editor.states {
                self.editor.states = false;
                tx.focus("setting-2", true);
                return true;
            }
            if self.editor.category.take().is_some() {
                tx.focus("add-category", true);
                return true;
            }
            if self.editor.confirm_cache {
                self.editor.confirm_cache = false;
                tx.focus("clear-cache", true);
                return true;
            }
            if self.editor.library.is_some() {
                self.open_settings_tab(6, tx);
                return true;
            }
        }
        if tx
            .focused()
            .is_some_and(|key| key.starts_with("settings-tab-"))
            && matches!(event.key, Key::Left | Key::Right)
        {
            let next = (self.editor.tab + if event.key == Key::Left { 6 } else { 1 }) % 7;
            self.open_settings_tab(next, tx);
            return true;
        }
        false
    }

    fn save_shop_profile(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let Ok(mut shop) = session.settings(id) else {
            self.notice = "Unable to read company settings.";
            return;
        };
        let tab = self.editor.tab;
        let result = if tab == 2 {
            self.editor.apply(Reorder, &mut shop)
        } else {
            let values = |i: usize| self.editor.fields[i].1.text.trim().to_owned();
            [
                shop.name,
                shop.gstin,
                shop.state,
                shop.prefix,
                shop.phone,
                shop.email,
                shop.address,
                shop.address_line2,
                shop.city,
                shop.pincode,
                shop.holder,
                shop.bank,
                shop.account,
                shop.branch_ifsc,
            ] = std::array::from_fn(values);
            shop.validate()
        };
        if let Err((name, message)) = result {
            self.notice = message;
            if let Some(index) = self
                .editor
                .fields
                .iter()
                .position(|(label, _)| *label == name)
            {
                let key = format!("setting-{index}");
                tx.focus(key.clone(), true);
                tx.scroll_center(&key);
            }
            return;
        }
        if session.save_settings(id, &shop).is_err() {
            self.notice = "Unable to save company settings.";
            return;
        }
        self.open_settings_tab(tab, tx);
        self.notice = if tab == 2 {
            "Reorder defaults saved"
        } else {
            "Shop details saved"
        };
    }
}

fn muted(p: &theme::Palette, value: impl Into<String>) -> El {
    caption(value.into())
        .font(theme::BODY.lh(20.))
        .color(p.muted_foreground)
        .wrap()
}
fn hint(p: &theme::Palette, value: impl Into<String>) -> El {
    muted(p, value).font(TextStyle::new(12., 400.).lh(16.))
}
fn title(value: impl Into<String>) -> El {
    caption(value.into())
        .font(TextStyle::new(18., 700.).lh(28.))
        .wrap()
}
fn panel(p: &theme::Palette, w: f32) -> El {
    glass::card(col().w(w).padding(24.).gap(24.), p).radius(16.)
}
fn action(
    p: &theme::Palette,
    key: &str,
    name: &str,
    handler: impl Fn(&mut Startup, &mut Tx) + Clone + 'static,
) -> El {
    let glyph = match key {
        "clear-cache" => Some(&icons::TRASH),
        "refresh-books" => Some(&icons::REFRESH),
        "add-category" => Some(&icons::PLUS),
        _ => None,
    };
    let mut content = row().center_y().gap(8.);
    if let Some(icon_path) = glyph {
        content = content.child(icon(icon_path, 16.));
    }
    control(p, key, name, handler)
        .min_h(32.)
        .px(12.)
        .center()
        .radius(12.)
        .fill(p.card)
        .border(1., p.border)
        .hover(p.muted)
        .shadow(1., 3., Color::default().alpha(0.1))
        .child(content.child(caption(name.to_owned()).font(TextStyle::new(12., 500.))))
}

fn profile(s: &Startup, p: &theme::Palette, width: f32) -> El {
    let e = &s.editor;
    let reorder = e.tab == 2;
    if e.fields.len() != if reorder { 4 } else { 14 } {
        return caption("Unable to load settings.");
    }
    let w = width - 50.;
    let two = w >= 540.;
    let half = if two { (w - 16.) / 2. } else { w };
    let pair = |a: El, b: El| (if two { row() } else { col() }).gap(16.).child(a).child(b);
    let field = |i: usize, label: &str, placeholder: &str, width: f32| {
        let (name, edit) = &e.fields[i];
        let mono = reorder || matches!(i, 1 | 3 | 4 | 9 | 12 | 13);
        let font = TextStyle::new(14., 400.).lh(20.);
        let input = crate::desktop::field(p, edit, (*name).to_owned())
            .key(format!("setting-{i}"))
            .w(width)
            .h(36.)
            .px(12.)
            .py(6.)
            .radius(10.)
            .border(1., p.border)
            .fill(p.background)
            .font(if mono { font.mono() } else { font })
            .placeholder(placeholder.to_owned(), p.muted_foreground)
            .shadow(1., 2., Color::default().alpha(0.09))
            .on_edit(move |s: &mut Startup| &mut s.editor.fields[i].1);
        col()
            .w(width)
            .gap(4.)
            .child(
                caption(label.to_owned())
                    .font(TextStyle::new(14., 500.).lh(20.))
                    .wrap(),
            )
            .child(input)
    };
    let save = |name: &str| {
        glass::primary(
            control(p, "save-profile", name, Startup::save_shop_profile),
            p,
        )
        .radius(12.)
        .h(36.)
        .px(16.)
        .center()
        .child(
            row()
                .center_y()
                .gap(8.)
                .child(if reorder {
                    col()
                } else {
                    icon(&icons::SAVE, 16.).color(p.primary_foreground)
                })
                .child(
                    caption(name.to_owned())
                        .font(TextStyle::new(14., 600.))
                        .color(p.primary_foreground),
                ),
        )
    };
    if reorder {
        return panel(p, width)
            .child(
                col()
                    .gap(4.)
                    .child(caption("Reorder Defaults").font(TextStyle::new(16., 600.).lh(20.)))
                    .child(muted(
                        p,
                        "Global defaults applied to new items unless overridden.",
                    )),
            )
            .child(
                col()
                    .gap(16.)
                    .child(pair(
                        field(0, "Default Reorder Point", "", half),
                        field(2, "Default Lead Time (days)", "", half),
                    ))
                    .child(pair(
                        field(3, "Safety Stock Multiplier", "", half),
                        field(1, "Default Order Quantity", "", half),
                    )),
            )
            .child(
                row().gap(12.).child(save("Save")).child(
                    control(p, "reset-defaults", "Reset to Defaults", |s, tx| {
                        for (field, value) in
                            s.editor.fields.iter_mut().zip(["10", "25", "7", "1.5"])
                        {
                            field.1 = TextEdit::new(value);
                        }
                        s.save_shop_profile(tx);
                    })
                    .center()
                    .h(36.)
                    .px(12.)
                    .child(caption("Reset to Defaults")),
                ),
            );
    }
    let value = |i: usize| e.fields[i].1.text.trim();
    let state = value(2)
        .parse::<usize>()
        .ok()
        .and_then(|n| CompanySettings::states().get(n))
        .copied()
        .unwrap_or(value(2));
    let mut choose = col()
        .gap(4.)
        .w(half)
        .child(caption("State").font(theme::BODY.lh(20.)))
        .child(
            control(p, "setting-2", "State or GST code", |s, _| {
                s.editor.states ^= true
            })
            .min_h(36.)
            .w(half)
            .center()
            .radius(10.)
            .border(1., p.border)
            .fill(p.card)
            .child(
                row()
                    .center_y()
                    .child(caption(state.to_owned()).w(half - 42.).wrap())
                    .child(icon(&icons::DOWN, 16.)),
            ),
        );
    if e.states {
        let mut menu = col()
            .key("states")
            .h(200.)
            .scroll(ScrollSpec::default())
            .fill(p.card);
        for (n, &name) in CompanySettings::states().iter().enumerate() {
            if name.is_empty() && n != 0 {
                continue;
            }
            let label = if n == 0 { "Select state" } else { name };
            menu = menu.child(
                control(p, &format!("state-{n}"), label, move |s, tx| {
                    let code = if n == 0 {
                        String::new()
                    } else {
                        format!("{n:02}")
                    };
                    s.editor.fields[2].1 = TextEdit::new(&code);
                    s.editor.states = false;
                    tx.focus("setting-2", true);
                })
                .min_h(32.)
                .w(half)
                .hover(p.muted)
                .child(caption(label).wrap()),
            );
        }
        choose = choose.child(menu);
    }
    let code = col()
        .w(half)
        .gap(4.)
        .child(caption("State code").font(theme::BODY.lh(20.)))
        .child(
            caption(value(2).to_owned())
                .font(theme::FIGURE)
                .w(half)
                .h(36.)
                .px(12.)
                .py(8.)
                .fill(p.muted)
                .radius(10.),
        )
        .child(hint(p, "Filled from State.").py(6.));
    let fields = col()
        .gap(16.)
        .child(field(0, "Store Name *", "Store name", w))
        .child(pair(
            field(1, "GSTIN / UIN (optional)", "", half).child(
                hint(
                    p,
                    "Leave blank if you are not registered. Blank prints no GSTIN line.",
                )
                .py(6.),
            ),
            field(4, "Phone", "", half),
        ))
        .child(field(6, "Address line 1", "", w))
        .child(field(7, "Address line 2", "Shop / building", w))
        .child(pair(
            field(8, "City / District", "", half),
            field(9, "Pincode", "", half),
        ))
        .child(pair(choose, code))
        .child(pair(
            field(5, "E-mail", "", half),
            field(3, "Invoice prefix", "INV", half).child(
                hint(
                    p,
                    "1–6 letters/digits. Numbers print as PREFIX/YYYYMMDD/NNN.",
                )
                .py(4.),
            ),
        ));
    let mut preview = col()
        .w(w)
        .padding(16.)
        .gap(4.)
        .border(1., p.border)
        .radius(12.)
        .fill(p.muted.alpha(0.3))
        .child(hint(p, "LIVE INVOICE HEADER PREVIEW"))
        .child(
            caption(value(0).to_owned())
                .font(TextStyle::new(14., 700.))
                .wrap(),
        )
        .child(
            caption(
                [value(6), value(7), value(8), state, value(9)]
                    .into_iter()
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(", "),
            )
            .wrap(),
        );
    if !value(1).is_empty() {
        preview = preview.child(caption(format!("GSTIN/UIN: {}", value(1))).wrap());
    }
    panel(p,width)
        .child(col().gap(6.).child(row().gap(8.).center_y().child(icon(&icons::STORE,20.).color(p.primary)).child(title("Shop Owner & Seller Profile").w(w-28.)))
            .child(muted(p,"These details appear as the \"Billed By (Seller)\" on GST invoices and PDF printouts. A blank GSTIN prints no GSTIN line.").w(w)))
        .child(fields).child(preview)
        .child(col().gap(16.).child(col().h(1.).w(w).fill(p.border))
            .child(row().center_y().gap(8.).child(icon(&icons::CARD,16.).color(p.primary))
                .child(caption("Bank account details (printed on the invoice)").font(TextStyle::new(14.,600.)).wrap().w(w-24.)))
            .child(pair(field(10,"Account Holder","",half),field(11,"Bank Name","",half)))
            .child(pair(field(12,"Account Number","",half),field(13,"Branch & IFSC","",half))))
        .child(row().child(col().w((w-172.).max(0.))).child(save("Save shop details").w(172.)))
}

impl Startup {
    fn category_change(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let Some((key, name, remove)) = &self.editor.category else {
            return;
        };
        let result = session.change_category(
            self.companies[*i].id,
            (!key.is_empty()).then_some(key.as_str()),
            (!remove).then_some(name.text.as_str()),
        );
        if result.is_ok() {
            self.editor.category = None;
            self.notice = "Categories updated";
            tx.focus_when_shown("add-category", true);
        } else {
            self.notice = if *remove {
                "Cannot delete a category used by items or presets."
            } else {
                "Choose a unique category name."
            };
            tx.focus_when_shown(
                if *remove {
                    "cancel-category"
                } else {
                    "category-name"
                },
                true,
            );
        }
    }
}
fn categories(s: &Startup, p: &theme::Palette, w: f32) -> El {
    let Page::Open(session, i, ..) = &s.page else {
        return col();
    };
    let Ok(rows) = session.company_categories(s.companies[*i].id) else {
        return caption("Categories unavailable");
    };
    let mut body = col().w(w).gap(16.).child(
        row()
            .center_y()
            .child(muted(p, format!("{} categories", rows.len())).w(w - 130.))
            .child(
                action(p, "add-category", "Add Category", |s, tx| {
                    s.editor.category = Some((String::new(), TextEdit::new(""), false));
                    s.notice = "";
                    tx.focus_when_shown("category-name", true);
                })
                .w(130.),
            ),
    );
    let editor = |name: &TextEdit, remove: bool| {
        let mut form = col().padding(12.).w(w - 2.).gap(8.);
        if remove {
            form = form.child(caption(format!("Delete “{}”?", name.text)).wrap());
        } else {
            form = form.child(
                crate::desktop::field(p, name, "Category name".into())
                    .key("category-name")
                    .w(w - 26.)
                    .on_edit(|s: &mut Startup| &mut s.editor.category.as_mut().unwrap().1)
                    .on_submit(Startup::category_change),
            );
        }
        form.child(
            row()
                .gap(8.)
                .child(action(
                    p,
                    "confirm-category",
                    if remove { "Delete" } else { "Confirm" },
                    Startup::category_change,
                ))
                .child(action(p, "cancel-category", "Cancel", |s, tx| {
                    s.editor.category = None;
                    s.notice = "";
                    tx.focus_when_shown("add-category", true);
                })),
        )
    };
    if let Some((key, name, _)) = &s.editor.category
        && key.is_empty()
    {
        body = body.child(editor(name, false));
    }
    let mut table = glass::card(col().w(w), p).radius(16.);
    for (i, (key, name, count)) in rows.into_iter().enumerate() {
        if let Some((id, value, remove)) = &s.editor.category
            && *id == key
        {
            table = table.child(editor(value, *remove));
            continue;
        }
        let mut line = row().center_y().min_h(52.).px(12.).w(w - 2.).child(
            row()
                .w(w - 90.)
                .center_y()
                .gap(8.)
                .child(caption(name.clone()).font(TextStyle::new(14., 500.)).wrap())
                .child(
                    caption(format!(
                        "{count} {}",
                        if count == 1 { "item" } else { "items" }
                    ))
                    .font(TextStyle::new(12., 500.).mono())
                    .px(10.)
                    .py(3.)
                    .radius(12.)
                    .border(1., p.border),
                ),
        );
        if key != "uncategorized" {
            for (verb, glyph, remove) in [
                ("Edit", &icons::EDIT, false),
                ("Delete", &icons::TRASH, true),
            ] {
                let (key, name) = (key.clone(), name.clone());
                line = line.child(
                    control(
                        p,
                        &format!("category-{verb}-{i}"),
                        &format!("{verb} {name}"),
                        move |s, tx| {
                            s.editor.category = Some((key.clone(), TextEdit::new(&name), remove));
                            s.notice = "";
                            tx.focus_when_shown(
                                if remove {
                                    "cancel-category"
                                } else {
                                    "category-name"
                                },
                                true,
                            );
                        },
                    )
                    .size(32., 32.)
                    .center()
                    .hover(p.muted)
                    .child(icon(glyph, 16.).color(if remove {
                        p.destructive
                    } else {
                        p.foreground
                    })),
                );
            }
        }
        table = table
            .child(line)
            .child(col().w(w - 2.).h(1.).fill(p.border));
    }
    body.child(table)
}

fn users(s: &Startup, p: &theme::Palette, w: f32) -> El {
    let Page::Open(session, i, current) = &s.page else {
        return col();
    };
    let id = s.companies[*i].id;
    let (Ok(owner), Ok(mut staff)) = (session.owner_name(id), session.staff(id)) else {
        return caption("Access denied.");
    };
    staff.insert(0, (owner, crate::store::Role::Admin, true));
    let Some(query) = &s.editor.query else {
        return col();
    };
    let q = query.text.trim().to_lowercase();
    let mut header = if w > 650. {
        row().center_y()
    } else {
        col().gap(8.)
    };
    header=header.child(col().w(if w>650. {w-133.}else{w})
        .child(row().gap(8.).center_y().child(icon(&icons::PEOPLE,20.).color(p.primary)).child(title(format!("Store Team & Roles ({})",staff.len()))))
        .child(hint(p,"Manage your store’s authenticated team members. Each user signs in using their username.")))
        .child(glass::primary(control(p,"add-user","Add Store User",|s,tx|s.team(true,tx)),p)
            .size(133.,32.).radius(12.).center().child(row().center_y().gap(6.).child(icon(&icons::USER_PLUS,16.).color(p.primary_foreground)).child(caption("Add Store User").font(TextStyle::new(12.,600.)).color(p.primary_foreground))));
    let mut table = glass::card(col().w(w), p).radius(16.);
    let wide = w >= 820.;
    let widths = [0.24, 0.15, 0.25, 0.09, 0.19, 0.08];
    let names = [
        "User / Name",
        "Username",
        "Assignment",
        "Assigned Role",
        "Permissions",
        "Actions",
    ];
    if wide {
        let mut head = row().min_h(40.).center_y().fill(p.card);
        for (name, ratio) in names.iter().zip(widths) {
            head = head.child(hint(p, *name).w((w - 2.) * ratio).px(8.));
        }
        table = table.child(head);
    }
    let mut found = false;
    for (n, (name, role, enabled)) in staff.into_iter().enumerate() {
        let admin = matches!(role, crate::store::Role::Admin);
        let role = if admin { "Store Admin" } else { "Inventor" };
        let state = if n == 0 {
            "Primary Owner"
        } else if enabled {
            "Active"
        } else {
            "Disabled"
        };
        if !format!("{name} {role} {state}").to_lowercase().contains(&q) {
            continue;
        }
        found = true;
        let mut line = if wide {
            row().center_y()
        } else {
            col().gap(6.)
        };
        for (j, value) in [
            format!("{name}\n{state}"),
            format!("@{name}"),
            s.companies[*i].label.clone(),
            role.into(),
            if !enabled {
                "No access"
            } else if admin {
                "Full Store Access (Invoicing, Catalog, Daybook, Settings, Tally Import)"
            } else {
                "Invoicing, Catalog, Daybook"
            }
            .into(),
        ]
        .into_iter()
        .enumerate()
        {
            if wide && (j == 3 || j == 0) {
                let mut cell = col().w((w - 2.) * widths[j]).px(8.).gap(6.);
                if j == 0 {
                    cell = cell.child(caption(name.clone()).font(TextStyle::new(14., 600.)).wrap());
                }
                let badge = if j == 0 { state } else { role };
                cell = cell.child(
                    caption(badge)
                        .font(TextStyle::new(11., 600.).mono())
                        .wrap()
                        .px(8.)
                        .py(4.)
                        .border(1., p.primary.alpha(0.25))
                        .radius(6.)
                        .fill(p.primary.alpha(0.1)),
                );
                line = line.child(cell);
                continue;
            }
            let value = if wide {
                value
            } else {
                format!("{}   {value}", names[j])
            };
            line = line.child(
                caption(value)
                    .font(TextStyle::new(if j == 0 { 14. } else { 12. }, 500.).lh(17.))
                    .wrap()
                    .color(if j == 4 { p.primary } else { p.foreground })
                    .w(if wide { (w - 2.) * widths[j] } else { w - 2. })
                    .px(8.),
            );
        }
        let manage = if n == 0 || &name == current {
            hint(p, "Protected")
        } else {
            control(
                p,
                &format!("staff-{n}"),
                &format!("Manage {name}"),
                move |s, tx| {
                    s.team(true, tx);
                    s.name = TextEdit::new(&name);
                },
            )
            .size(32., 32.)
            .center()
            .child(icon(&icons::EDIT, 16.))
        };
        table = table.child(col().w(w - 2.).h(1.).fill(p.border)).child(
            line.min_h(if n == 0 && wide { 106. } else { 64. })
                .py(12.)
                .child(manage),
        );
    }
    if !found {
        table = table.child(muted(p, "No matching users").padding(16.));
    }
    col()
        .gap(24.)
        .child(header)
        .child(
            col()
                .child(
                    crate::desktop::field(p, query, "Search users".into())
                        .key("staff-query")
                        .px(34.)
                        .placeholder("Search by name, username, or role…", p.muted_foreground)
                        .w(w.min(384.))
                        .h(36.)
                        .radius(10.)
                        .on_edit(|s: &mut Startup| s.editor.query.as_mut().unwrap()),
                )
                .child(
                    icon(&icons::LENS, 16.)
                        .absolute(12., 10.)
                        .color(p.muted_foreground),
                ),
        )
        .child(table)
}

fn system(s: &Startup, p: &theme::Palette, width: f32, id: u64) -> El {
    let Page::Open(session, ..) = &s.page else {
        return col();
    };
    let (Ok(counts), Ok(current)) = (session.book_counts(id), session.timeout(id)) else {
        return caption("Database information unavailable.");
    };
    let w = width - 50.;
    let wide = w >= 640.;
    let mut metrics = if wide { row() } else { col() };
    metrics = metrics.gap(12.);
    for ((label, count), glyph) in [
        "Stock Items",
        "Customers",
        "Suppliers",
        "Tax Invoices",
        "Daybook",
    ]
    .into_iter()
    .zip(counts)
    .zip([
        &icons::BOX,
        &icons::PEOPLE,
        &icons::TRUCK,
        &icons::RECEIPT,
        &icons::BOOK,
    ]) {
        let mut number = count.to_string();
        let mut i = number.len().saturating_sub(3);
        while i > 0 {
            number.insert(i, ',');
            i = i.saturating_sub(3);
        }
        metrics = metrics.child(
            col()
                .w(if wide { (w - 48.) / 5. } else { w })
                .h(76.)
                .radius(16.)
                .fill(p.card)
                .border(1., p.border)
                .center()
                .child(caption(number).font(TextStyle::new(24., 700.).mono().lh(32.)))
                .child(
                    row()
                        .center_y()
                        .gap(4.)
                        .child(icon(glyph, 12.).color(p.primary))
                        .child(hint(p, label)),
                ),
        );
    }
    let mut cache = if wide {
        row().center_y().min_h(90.)
    } else {
        col()
    };
    cache=cache.w(w).gap(8.).padding(16.).border(1.,p.border).radius(16.)
        .child(col().w(if wide {w-398.}else{w-34.}).gap(4.).child(caption("Refresh Local Cache").font(TextStyle::new(14.,600.)))
            .child(hint(p,"Clear local cached data and reload this company’s records. Database records are not deleted.")));
    if s.editor.confirm_cache {
        cache = cache
            .child(action(p, "cancel-cache", "Cancel", |s, tx| {
                s.editor.confirm_cache = false;
                tx.focus_when_shown("clear-cache", true);
            }))
            .child(action(p, "confirm-cache", "Confirm clear", move |s, _| {
                let Page::Open(session, ..) = &s.page else {
                    return;
                };
                s.notice = if session.clear_cache(id).is_ok() {
                    s.shell.discard_summary();
                    "Local cache cleared."
                } else {
                    "Unable to clear local cache."
                };
                s.editor.confirm_cache = false;
            }));
    } else {
        cache = cache
            .child(action(p, "clear-cache", "Clear cached data", |s, tx| {
                s.editor.confirm_cache = true;
                tx.focus_when_shown("cancel-cache", true);
            }))
            .child(action(
                p,
                "refresh-books",
                "Refresh local books",
                Startup::refresh,
            ));
    }
    let database = panel(p, width)
        .child(
            col()
                .child(
                    row()
                        .center_y()
                        .gap(8.)
                        .child(icon(&icons::DATABASE, 20.).color(p.primary))
                        .child(title("Store Database & Maintenance").w(if wide {
                            w - 190.
                        } else {
                            w - 28.
                        }))
                        .child(if wide {
                            row()
                                .gap(4.)
                                .center_y()
                                .px(10.)
                                .h(24.)
                                .radius(12.)
                                .fill(p.primary.alpha(0.1))
                                .child(icon(&icons::SHIELD_CHECK, 14.).color(p.primary))
                                .child(
                                    caption("Database open")
                                        .font(TextStyle::new(12., 600.).mono())
                                        .color(p.primary),
                                )
                        } else {
                            col()
                        }),
                )
                .child(muted(
                    p,
                    "Overview of active business records in this company’s local books.",
                )),
        )
        .child(metrics)
        .child(cache);
    let mut info = panel(p, width).child(
        row()
            .center_y()
            .gap(8.)
            .child(icon(&icons::HELP, 16.).color(p.primary))
            .child(caption("System Information").font(TextStyle::new(16., 600.).lh(24.))),
    );
    let mut grid = col().gap(12.);
    for group in [
        ("Application", "Shoppi ERP & Invoicing"),
        ("Version", env!("CARGO_PKG_VERSION")),
        ("Database", "SQLCipher · local books"),
        ("Tax Compliance", "Indian GST (CGST + SGST / IGST)"),
    ]
    .chunks(2)
    {
        let mut line = if wide { row() } else { col() };
        for &(name, value) in group {
            line = line.child(
                col()
                    .w(if wide { (w - 12.) / 2. } else { w })
                    .padding(12.)
                    .border(1., p.border)
                    .radius(12.)
                    .child(hint(p, name))
                    .child(caption(value).font(TextStyle::new(12., 600.)).wrap()),
            );
        }
        grid = grid.child(line.gap(12.));
    }
    info = info.child(grid);
    let mut idle = if w >= 380. { row() } else { col() };
    for minutes in [5, 15, 30, 60, 0] {
        let short = if minutes == 0 {
            "Never".into()
        } else {
            format!("{minutes}m")
        };
        idle = idle.child(
            control(p, &format!("idle-{minutes}"), &short, move |s, tx| {
                let Page::Open(session, ..) = &mut s.page else {
                    return;
                };
                s.notice = if session.set_timeout(id, minutes).is_ok() {
                    "Saved"
                } else {
                    "Unable to save the inactivity timeout."
                };
                s.check_idle(true, tx);
            })
            .size(64., 32.)
            .center()
            .radius(10.)
            .fill(if minutes == current {
                p.primary
            } else {
                p.card
            })
            .child(caption(short).color(if minutes == current {
                p.primary_foreground
            } else {
                p.foreground
            })),
        );
    }
    let duration = if current == 0 {
        "Never".into()
    } else {
        format!("{current} minutes")
    };
    col().gap(24.).child(database).child(info).child(
        panel(p, width).gap(10.)
            .child(control(p, "interactive-animations",
                if s.animations { "Interactive animations · On" } else { "Interactive animations · Off" },
                Startup::toggle_animations)
                .role("switch").checked(s.animations).min_h(36.)
                .child(row().center_y().gap(12.)
                    .child(super::shell::toggle(p, s.animations))
                    .child(caption("Interactive animations"))
                    .child(super::speed::demo(s, p))))
            .child(super::speed::picker(s, p, width))
            .child(hint(p, "Animate icons, transitions and actions while you work. First-time company setup is separate."))
            .child(caption(format!(
                "Lock after inactivity · Current: {duration}"
            )))
            .child(idle.gap(8.)),
    )
}

pub(super) fn workspace(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    company: &super::Company,
    w: f32,
) -> El {
    let Page::Open(session, ..) = &s.page else {
        return el;
    };
    if session
        .shortcut(company.id, super::Operation::Settings)
        .is_err()
    {
        return el.child(caption("Access denied."));
    }
    let tab = s.editor.tab;
    el = el.gap(24.).child(
        col()
            .child(
                caption("Settings")
                    .font(TextStyle::new(24., 600.).lh(32.))
                    .label("Workspace: Settings"),
            )
            .child(muted(p, "System configuration and management")),
    );
    let mut tabs = row().w(w).padding(4.).gap(0.).fill(p.muted).radius(12.);
    if w < 750. {
        tabs = tabs.h(48.).scroll(ScrollSpec::default());
    }
    for (i, name) in TABS.into_iter().enumerate() {
        let mut t = control(p, &format!("settings-tab-{i}"), name, move |s, tx| {
            s.open_settings_tab(i, tx)
        })
        .h(if w < 750. { 40. } else { 28. })
        .w([133., 95., 135., 61., 155., 73., 74.][i])
        .center()
        .radius(10.);
        if tab == i {
            t = t
                .fill(p.background)
                .shadow(1., 2., Color::default().alpha(0.12))
                .label(format!("{name} · selected"));
        }
        tabs = tabs.child(t.child(caption(name).font(TextStyle::new(14., 500.)).color(
            if i == tab {
                p.foreground
            } else {
                p.muted_foreground
            },
        )));
    }
    el = el.child(tabs);
    if !s.notice.is_empty() {
        el = el.child(caption(s.notice).role("status").wrap());
    }
    if s.editor.library.is_some() || (s.editor.section.is_none() && !s.editor.fields.is_empty()) {
        return el.child(view(col().w(w), s, p, w, company));
    }
    el.child(match tab {
        0 | 2 => profile(s, p, w),
        1 => categories(s, p, w),
        3 => users(s, p, w),
        4 => panel(p, w)
            .child(title("WhatsApp Business"))
            .child(muted(
                p,
                "Manage WhatsApp Business in Shoppi web. Sign in separately in your browser.",
            ))
            .child(action(
                p,
                "whatsapp-browser",
                "WhatsApp status in browser",
                |s, _| {
                    s.notice = crate::cloud::site("/app/settings?tab=whatsapp")
                        .err()
                        .unwrap_or_default();
                },
            )),
        5 => system(s, p, w, company.id),
        _ => presets::workspace(s, p, w, session, company.id),
    })
}
