use super::super::shell::thumb;
use super::*;
use crate::store::{
    Session,
    custom::{Attribute, Template, normalize},
};

#[derive(Default)]
pub(super) struct State {
    library: Option<TextEdit>,
    draft: Option<Draft>,
    disable: Option<(String, String)>,
    menu: Option<usize>,
    error: &'static str,
}

struct Draft {
    key: Option<String>,
    edits: [TextEdit; 4],
    template: Template,
    fields: Vec<([TextEdit; 3], usize)>,
    manual_keys: Vec<bool>,
}

impl Draft {
    fn new(key: Option<String>, label: &str, t: Template) -> Self {
        let fields = t
            .fields
            .iter()
            .map(|a| {
                (
                    [a.label.as_str(), &a.key, &a.detail].map(TextEdit::new),
                    a.kind,
                )
            })
            .collect();
        Self {
            key,
            manual_keys: vec![true; t.fields.len()],
            edits: [label, &t.hsn, &t.gst, &t.unit].map(TextEdit::new),
            template: t,
            fields,
        }
    }
}

impl Startup {
    pub(in crate::desktop::startup) fn preset_open(&self) -> bool {
        let p = &self.editor.presets;
        self.settings && (p.draft.is_some() || p.library.is_some() || p.disable.is_some())
    }
    pub(in crate::desktop::startup) fn escape_preset(&mut self, tx: &mut Tx) {
        if let Some(menu) = self.editor.presets.menu.take() {
            tx.focus_when_shown(
                match menu {
                    0 => "template-category".to_owned(),
                    1 => "template-clone".to_owned(),
                    n => format!("type-{}", n - 2),
                },
                true,
            );
        } else {
            self.close_preset(tx);
        }
    }
    pub(in crate::desktop::startup) fn close_preset(&mut self, tx: &mut Tx) {
        let p = &mut self.editor.presets;
        let key = if p.library.is_some() {
            "preset-library".to_string()
        } else if let Some((k, _)) = &p.disable {
            format!("switch-{k}")
        } else if let Some(k) = p.draft.as_ref().and_then(|d| d.key.as_ref()) {
            format!("edit-{k}")
        } else {
            "create-template".to_string()
        };
        *p = State::default();
        tx.focus_when_shown(key, true);
    }
    pub(super) fn begin_template(&mut self, key: &str, label: &str, t: Template, tx: &mut Tx) {
        self.editor.presets.draft = Some(Draft::new(Some(key.into()), label, t));
        tx.focus_when_shown("template-label", true);
    }
    fn draft(&mut self) -> &mut Draft {
        self.editor
            .presets
            .draft
            .as_mut()
            .expect("mounted template editor")
    }
    fn save_template(&mut self, tx: &mut Tx) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        let id = self.companies[*i].id;
        let Some(d) = &self.editor.presets.draft else {
            return;
        };
        let [label, hsn, gst, unit] = d.edits.each_ref().map(|e| e.text.trim().to_string());
        let mut t = d.template.clone();
        t.hsn = hsn;
        t.gst = gst;
        t.unit = unit;
        t.fields = d
            .fields
            .iter()
            .map(|([name, key, detail], kind)| Attribute {
                label: name.text.trim().into(),
                key: normalize(&key.text),
                kind: *kind,
                detail: match kind {
                    1 => detail.text.trim().into(),
                    2 => detail
                        .text
                        .trim_end_matches(|c: char| c == ',' || c.is_whitespace())
                        .split(',')
                        .map(str::trim)
                        .collect::<Vec<_>>()
                        .join(", "),
                    _ => String::new(),
                },
            })
            .collect();
        if let Err((error, key)) = t.validate(&label) {
            self.editor.presets.error = error;
            tx.focus_when_shown(key.clone(), true);
            tx.scroll_center(&key);
            return;
        }
        if session
            .save_template(id, d.key.as_deref(), &label, &t)
            .is_err()
        {
            self.editor.presets.error = "Could not save preset. Check the label and category.";
            return;
        }
        self.close_preset(tx);
        self.notice = "Preset saved.";
    }
    fn switch_preset(&mut self, key: &str, on: bool) {
        let Page::Open(session, i, ..) = &self.page else {
            return;
        };
        self.notice = if session
            .set_classification(self.companies[*i].id, key, on)
            .is_ok()
        {
            ""
        } else {
            "Could not change preset."
        };
    }
}

fn label(name: impl Into<String>) -> El {
    caption(name.into()).font(TextStyle::new(14., 500.).lh(20.))
}
fn form_label(p: &theme::Palette, name: &str) -> El {
    if let Some(text) = name.strip_suffix(" *") {
        row()
            .gap(4.)
            .child(label(text))
            .child(label("*").color(p.destructive))
    } else if let Some(text) = name.strip_suffix(" (optional)") {
        row()
            .gap(4.)
            .child(label(text))
            .child(label("(optional)").color(p.muted_foreground))
    } else {
        label(name)
    }
}
fn primary(el: El, p: &theme::Palette, name: &str) -> El {
    glass::primary(el, p)
        .h(36.)
        .center()
        .radius(12.)
        .child(label(name).color(p.primary_foreground))
}
fn switch(s: &Startup, p: &theme::Palette, key: &str, name: &str, on: bool, count: i64) -> El {
    let target = key.to_owned();
    let text = name.to_owned();
    control(
        p,
        &format!("switch-{key}"),
        &format!("{name} · {}", if on { "On" } else { "Off" }),
        move |s, tx| {
            if on && (count > 0 || target.starts_with("group:") || target.starts_with("custom:")) {
                s.editor.presets.disable = Some((target.clone(), text.clone()));
                tx.focus_when_shown("cancel-preset", true);
            } else {
                s.switch_preset(&target, !on);
                if s.notice.is_empty() { s.flip(&target, on, tx); }
            }
        },
    )
    .role("switch").checked(on)
    .center()
    .size(36., 32.)
    .child(thumb(p, on, s.thumb(key, on)))
}

pub(super) fn workspace(s: &Startup, p: &theme::Palette, w: f32, session: &Session, id: u64) -> El {
    let Ok(rows) = session.classifications(id) else {
        return caption("Presets could not be loaded.");
    };
    let Ok(counts) = session.preset_counts(id) else {
        return caption("Item counts unavailable.");
    };
    let wide = w >= 740.;
    let mut header = if wide { row() } else { col() };
    header = header
        .gap(8.)
        .child(
            col()
                .w(if wide { w - 430. } else { w })
                .child(title("Presets"))
                .child(muted(p, "What you sell and how items are classified.")),
        )
        .child(
            control(p, "preset-library", "Add preset from library", |s, tx| {
                s.editor.presets.library = Some(TextEdit::new(""));
                tx.focus_when_shown("library-query", true);
            })
            .size(212., 36.)
            .radius(12.)
            .center()
            .border(1., p.border)
            .fill(p.card)
            .hover(p.muted)
            .child(
                row()
                    .center_y()
                    .gap(12.)
                    .child(icon(&icons::BOOK, 16.))
                    .child(label("Add preset from library")),
            ),
        )
        .child(
            glass::primary(
                control(p, "create-template", "Create custom preset", |s, tx| {
                    s.editor.presets.draft = Some(Draft::new(
                        None,
                        "",
                        Template {
                            gst: "18".into(),
                            unit: "Nos".into(),
                            track: true,
                            ..Default::default()
                        },
                    ));
                    tx.focus_when_shown("template-label", true);
                }),
                p,
            )
            .size(202., 36.)
            .center()
            .radius(12.)
            .child(
                row()
                    .center_y()
                    .gap(12.)
                    .child(icon(&icons::PLUS, 16.).color(p.primary_foreground))
                    .child(label("Create custom preset").color(p.primary_foreground)),
            ),
        );
    let mut body = col()
        .w(w)
        .gap(16.)
        .child(col().child(header).child(col().h(4.)));
    let count = |key: &str| {
        counts
            .get(key.strip_prefix("preset:").unwrap_or(key))
            .copied()
            .unwrap_or_default()
    };
    for (target, group, on) in rows.iter().filter(|r| r.0.starts_with("group:")) {
        let group = group.split(" (").next().unwrap_or(group);
        let items = rows
            .iter()
            .filter(|r| {
                r.0.strip_prefix("preset:")
                    .is_some_and(|k| Session::preset_group(k) == group)
            })
            .collect::<Vec<_>>();
        let total = items.iter().map(|r| count(&r.0)).sum::<i64>();
        let n = items.iter().filter(|r| r.2).count();
        let mut line = row().h(56.).px(12.).center_y().child(
            col()
                .w(if wide { w - 156. } else { w - 62. })
                .child(label(group))
                .child(hint(
                    p,
                    format!("{n}/{} presets on · {total} items", items.len()),
                )),
        );
        if wide {
            line = line.child(hint(p, if *on { "Disable group" } else { "Enable group" }).w(94.));
        }
        let mut card = glass::card(col().w(w), p)
            .radius(16.)
            .child(line.child(switch(s, p, target, group, *on, total)));
        for (key, name, enabled) in items {
            let num = count(key);
            let fields =
                Template::system(key.trim_start_matches("preset:")).map_or(0, |t| t.fields.len());
            let mut line = row().px(16.).min_h(36.).center_y().child(
                caption(name.clone())
                    .font(TextStyle::new(14., 400.))
                    .help(format!("{fields} fields"))
                    .w(w - 150.)
                    .wrap(),
            );
            line = line.child(
                hint(
                    p,
                    format!("{num} {}", if num == 1 { "item" } else { "items" }),
                )
                .font(TextStyle::new(12., 400.).mono())
                .w(80.),
            );
            card = card
                .child(row().px(16.).child(col().size(w - 34., 1.).fill(p.border)))
                .child(line.child(switch(s, p, key, name, *enabled, num)));
        }
        body = body.child(card);
    }
    body = body.child(title("Custom presets"));
    for (key, name, on) in rows.iter().filter(|r| r.0.starts_with("custom:")) {
        let t = session.template(id, key).ok().flatten();
        let n = t.as_ref().map_or_else(
            || {
                session.custom_definition(id, key).map_or(0, |v| {
                    v[2..]
                        .iter()
                        .flat_map(|v| v.split(','))
                        .filter(|v| !v.is_empty())
                        .count()
                })
            },
            |t| t.fields.len(),
        );
        let (k, title) = (key.clone(), name.clone());
        body = body.child(
            row()
                .center_y()
                .gap(8.)
                .child(
                    col()
                        .w(w - 108.)
                        .child(label(name))
                        .child(hint(p, format!("{n} fields · {} items", count(key)))),
                )
                .child(action(p, &format!("edit-{key}"), "Edit", move |s, tx| {
                    if let Some(t) = &t {
                        s.begin_template(&k, &title, t.clone(), tx);
                    } else {
                        s.edit_custom(Some(&k), 0, tx);
                    }
                }))
                .child(switch(s, p, key, name, *on, count(key))),
        );
    }
    body.child(action(
        p,
        "classifications",
        "Categories and presets",
        |s, tx| s.library("Preset groups", 0, tx),
    ))
}

pub(in crate::desktop::startup) fn dialog(
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
    height: f32,
) -> El {
    let state = &s.editor.presets;
    let w = (width - 24.).min(576.);
    let inner = w - 50.;
    let layer = col()
        .absolute(0., 0.)
        .size(width, height)
        .center()
        .fill(Color::default().alpha(0.3));
    let mut panel = col()
        .key("template-modal")
        .role("dialog")
        .w(w)
        .gap(12.)
        .padding(24.)
        .radius(12.)
        .fill(p.background)
        .border(1., p.border)
        .shadow(6., 16., Color::default().alpha(0.15))
        .child(
            control(p, "close-template", "Close", Startup::close_preset)
                .absolute(w - 38., 12.)
                .size(24., 24.)
                .center()
                .child(icon(&icons::CROSS, 16.).color(p.muted_foreground)),
        );
    let cancel = action(p, "cancel-preset", "Cancel", Startup::close_preset).size(79., 36.);
    if let Some((target, name)) = &state.disable {
        let key = target.clone();
        return layer.child(panel.child(title(format!("Disable {name}?")))
            .child(muted(p,"Existing items keep their values. This selection will be hidden in Add Item and on the homepage."))
            .child(row().gap(12.).child(cancel).child(action(p,"disable-preset","Disable",move|s,tx|{
                s.switch_preset(&key,false);s.close_preset(tx);
            }))));
    }
    let rows = session.classifications(id).unwrap_or_default();
    let presets = rows.iter().filter(|r| r.0.starts_with("preset:"));
    if let Some(search) = &state.library {
        let h = height * 0.85;
        let query = search.text.trim().to_lowercase();
        panel=panel.h(h).child(col().w(inner-32.).gap(6.).child(title("Add preset from library"))
            .child(muted(p,"All 73 presets. Adding one makes it available in Add Item and on the homepage.")))
            .child(col().w(inner).child(crate::desktop::field(p,search,"Search preset library".into())
                .placeholder("Search presets… e.g. charger, rice, pen",p.muted_foreground)
                .key("library-query").focus_ring(1.,0.,p.ring).h(44.).w(inner).px(36.).py(12.).radius(10.).fill(p.background)
                .on_edit(|s:&mut Startup|s.editor.presets.library.as_mut().unwrap())
                .on_input_change(|_:&mut Startup,tx|tx.scroll_to("template-results",0.,0.)))
                .child(icon(&icons::LENS,16.).color(p.muted_foreground).absolute(12.,14.)));
        let mut list = col()
            .w(inner)
            .key("template-results")
            .h((h - 192.).max(64.))
            .scroll(ScrollSpec::default())
            .gap(8.);
        let mut found = false;
        for enabled in [true, false] {
            let mut first = true;
            for (target, name, on) in presets.clone() {
                let key = target.trim_start_matches("preset:");
                let Some(t) = Template::system(key) else {
                    continue;
                };
                if *on != enabled
                    || !format!("{name} {key} {}", t.terms)
                        .to_lowercase()
                        .contains(&query)
                {
                    continue;
                }
                if first {
                    list = list.child(hint(
                        p,
                        if enabled {
                            "ENABLED FOR YOUR STORE"
                        } else {
                            "AVAILABLE TO ADD"
                        },
                    ));
                    first = false;
                    found = true;
                }
                let source = match Session::preset_group(key) {
                    "Grocery / Kirana" => "Grocery / Kirana",
                    "Stationery" => "Stationery",
                    "Pharmacy" => "Pharmacy",
                    _ => "Electronics & Electrical",
                };
                let target = target.clone();
                let add = if enabled {
                    row()
                        .center_y()
                        .gap(4.)
                        .child(icon(&icons::TICK, 12.).color(p.muted_foreground))
                        .child(hint(p, "Enabled"))
                } else {
                    action(p, &format!("enable-{key}"), "+ Add", move |s, tx| {
                        s.switch_preset(&target, true);
                        s.editor.presets.error = s.notice;
                        tx.focus_when_shown("library-query", true);
                    })
                };
                list = list.child(
                    row()
                        .min_h(60.)
                        .px(12.)
                        .center_y()
                        .radius(12.)
                        .border(1., p.border)
                        .fill(p.card)
                        .w(inner - 15.)
                        .child(
                            col()
                                .w(inner - 118.)
                                .child(label(name).wrap())
                                .child(hint(p, format!("From {source}"))),
                        )
                        .child(add),
                );
            }
        }
        if !found {
            list = list.child(muted(
                p,
                format!(
                    "No presets match “{query}”. Close this and create a custom preset instead."
                ),
            ));
        }
        if !state.error.is_empty() {
            panel = panel.child(caption(state.error).color(p.destructive));
        }
        return layer.child(panel.child(list));
    }
    let Some(d) = &state.draft else { return layer };
    let edit = d.key.is_some();
    panel = panel.child(
        col()
            .gap(6.)
            .child(
                title(if edit {
                    "Edit custom preset"
                } else {
                    "Create custom preset"
                })
                .font(TextStyle::new(18., 600.).lh(18.)),
            )
            .child(muted(
                p,
                if edit {
                    "Changes apply to new items. Existing items keep their values."
                } else {
                    "Define the fields your shop asks for. Every field stays optional."
                },
            )),
    );
    if !state.error.is_empty() {
        panel = panel.child(caption(state.error).role("status").color(p.destructive));
    }
    let field = |i: usize, name: &str, key: &str, placeholder: &str, width: f32| {
        col().w(width).gap(4.).child(form_label(p, name)).child(
            crate::desktop::field(p, &d.edits[i], name.into())
                .key(key.to_owned())
                .focus_ring(1., 0., p.ring)
                .placeholder(placeholder.to_owned(), p.muted_foreground)
                .w(width)
                .fill(p.background)
                .radius(10.)
                .border(1., p.border)
                .shadow(1., 3., Color::default().alpha(0.12))
                .on_edit(move |s: &mut Startup| &mut s.draft().edits[i]),
        )
    };
    panel = panel.child(field(
        0,
        "Label *",
        "template-label",
        "e.g. Solar Panel",
        inner,
    ));
    for i in 0..if edit { 1 } else { 2 } {
        let key = if i == 0 {
            "template-category"
        } else {
            "template-clone"
        };
        let name = if i == 0 {
            "Category *"
        } else {
            "Clone from (optional)"
        };
        let options = if i == 0 {
            session
                .company_categories(id)
                .unwrap_or_default()
                .into_iter()
                .filter(|(k, _, _)| !rows.iter().any(|r| r.0 == format!("category:{k}") && !r.2))
                .map(|(k, n, _)| (k, n))
                .collect::<Vec<_>>()
        } else {
            std::iter::once((String::new(), "None — start from scratch".into()))
                .chain(
                    presets
                        .clone()
                        .map(|(k, n, _)| (k.trim_start_matches("preset:").to_owned(), n.clone())),
                )
                .collect()
        };
        let value = if i == 0 {
            &d.template.category
        } else {
            &d.template.base
        };
        let selected = options
            .iter()
            .find(|r| &r.0 == value)
            .map_or("Choose a category", |r| r.1.as_str());
        let mut field = col()
            .gap(4.)
            .child(form_label(p, name))
            .child(picker(p, key, selected, i, inner, state.menu));
        if state.menu == Some(i) {
            let mut menu = col()
                .h(170.)
                .scroll(ScrollSpec::default())
                .w(inner)
                .fill(p.card);
            for (index, (k, n)) in options.into_iter().enumerate() {
                let text = n.clone();
                menu = menu.child(
                    control(p, &format!("{key}-{index}"), &n, move |s, tx| {
                        let d = s.draft();
                        if i == 0 {
                            d.template.category = k.clone();
                        } else if let Some(t) = Template::system(&k) {
                            *d = Draft::new(None, &format!("Copy of {text}"), t.clone());
                            d.template.base = k.clone();
                        } else {
                            d.fields.clear();
                            d.manual_keys.clear();
                            d.edits[0] = TextEdit::new("");
                            d.template.base.clear();
                        }
                        s.editor.presets.menu = None;
                        s.editor.presets.error = "";
                        tx.focus_when_shown(key, true);
                    })
                    .w(inner - 14.)
                    .hover(p.muted)
                    .padding(6.)
                    .child(label(n)),
                );
            }
            field = field.child(menu);
        }
        if i == 1 {
            field = field.child(hint(
                p,
                "Choosing “None — start from scratch” clears the label and fields.",
            ));
        }
        panel = panel.child(field);
    }
    let wide = inner >= 450.;
    let third = if wide { (inner - 24.) / 3. } else { inner };
    panel = panel.child(
        (if wide { row() } else { col() })
            .gap(12.)
            .child(field(
                1,
                "Default HSN (optional)",
                "template-hsn",
                "8541",
                third,
            ))
            .child(field(2, "GST % *", "template-gst", "", third))
            .child(field(3, "Default unit *", "template-unit", "Nos", third)),
    );
    let mut toggles = col()
        .w(inner)
        .px(12.)
        .py(14.)
        .border(1., p.border)
        .radius(12.)
        .gap(8.);
    for (n, name, desc, value) in [
        (
            0,
            "Track stock",
            "Turn off for services. A sale then creates no stock movement.",
            d.template.track,
        ),
        (
            1,
            "Show model number",
            "Optional field. Custom presets never require a model number.",
            d.template.model,
        ),
    ] {
        toggles = toggles.child(
            row()
                .center_y()
                .child(col().w(inner - 62.).child(label(name)).child(hint(p, desc)))
                .child(
                    control(
                        p,
                        &format!("template-toggle-{n}"),
                        &format!("{name} · {}", if value { "On" } else { "Off" }),
                        move |s, tx| {
                            s.flip(&format!("template-toggle-{n}"), value, tx);
                            let t = &mut s.draft().template;
                            if n == 0 {
                                t.track ^= true;
                            } else {
                                t.model ^= true;
                            }
                        },
                    )
                    .role("switch").checked(value)
                    .child(thumb(p, value, s.thumb(&format!("template-toggle-{n}"), value))),
                ),
        );
    }
    panel = panel.child(toggles).child(
        row()
            .center_y()
            .child(col().w(inner - 104.).child(label("Fields")).child(hint(
                p,
                format!("{}/12 fields · every field stays optional", d.fields.len()),
            )))
            .child(
                control(p, "add-field", "Add field", |s, _| {
                    if s.draft().fields.len() < 12 {
                        s.draft().manual_keys.push(false);
                        s.draft().fields.push(([""; 3].map(TextEdit::new), 0));
                        s.editor.presets.error = "";
                        s.editor.presets.menu = None;
                    }
                })
                .size(104., 32.)
                .radius(12.)
                .center()
                .border(1., p.border)
                .fill(p.card)
                .hover(p.muted)
                .shadow(1., 3., Color::default().alpha(0.12))
                .child(
                    row()
                        .center_y()
                        .gap(10.)
                        .child(icon(&icons::PLUS, 16.))
                        .child(label("Add field").font(TextStyle::new(12., 500.))),
                )
                .disabled(d.fields.len() >= 12),
            ),
    );
    if d.fields.is_empty() {
        panel = panel
            .child(
                col()
                    .size(inner, 70.)
                    .center()
                    .radius(12.)
                    .border(1., p.border)
                    .child(muted(
                        p,
                        "Add at least one field, such as Wattage or Panel type.",
                    )),
            )
            .child(col().h(0.));
    }
    for (n, (edits, kind)) in d.fields.iter().enumerate() {
        let input = |i: usize, name: &str, key: &str, placeholder: &str, w: f32| {
            col().gap(4.).w(w).child(hint(p, name)).child(
                crate::desktop::field(p, &edits[i], name.into())
                    .key(format!("field-{key}-{n}"))
                    .w(w)
                    .placeholder(placeholder.to_owned(), p.muted_foreground)
                    .fill(p.background)
                    .border(1., p.border)
                    .radius(10.)
                    .on_edit(move |s: &mut Startup| &mut s.draft().fields[n].0[i])
                    .on_input_change(move |s: &mut Startup, _| {
                        s.editor.presets.error = "";
                        if i == 1 {
                            s.draft().manual_keys[n] = true;
                        }
                        if i == 0 && !s.draft().manual_keys[n] {
                            let row = &mut s.draft().fields[n].0;
                            let field = normalize(&row[0].text);
                            row[1] = TextEdit::new(if field.is_empty() { "field" } else { &field });
                        }
                    }),
            )
        };
        let types = ["Text", "Number", "Select", "Yes / No"];
        let mut field = col()
            .w(inner)
            .padding(12.)
            .gap(16.)
            .radius(12.)
            .border(1., p.border)
            .child(
                (if wide { row().center_y() } else { col() })
                    .gap(8.)
                    .child(input(
                        0,
                        "Field label",
                        "label",
                        "e.g. Wattage",
                        if wide { inner - 202. } else { inner - 26. },
                    ))
                    .child(col().gap(4.).child(hint(p, "Type")).child(picker(
                        p,
                        &format!("type-{n}"),
                        types[*kind],
                        n + 2,
                        128.,
                        state.menu,
                    )))
                    .child(
                        control(
                            p,
                            &format!("remove-field-{n}"),
                            "Remove field",
                            move |s, _| {
                                s.draft().fields.remove(n);
                                s.draft().manual_keys.remove(n);
                                s.editor.presets.menu = None;
                                s.editor.presets.error = "";
                            },
                        )
                        .size(32., 32.)
                        .center()
                        .child(icon(&icons::TRASH, 16.).color(p.destructive)),
                    ),
            );
        if state.menu == Some(n + 2) {
            for (k, name) in types.into_iter().enumerate() {
                field = field.child(action(
                    p,
                    &format!("field-type-{n}-{k}"),
                    name,
                    move |s, tx| {
                        s.draft().fields[n].1 = k;
                        s.editor.presets.menu = None;
                        tx.focus_when_shown(format!("type-{n}"), true);
                    },
                ));
            }
        }
        field = field.child(input(1, "Key", "key", "wattage", inner - 26.));
        if *kind == 1 {
            field = field.child(input(
                2,
                "Unit (optional)",
                "detail",
                "W, litre, kg…",
                inner - 26.,
            ));
        }
        if *kind == 2 {
            field = field.child(input(
                2,
                "Options (comma separated, 2–20)",
                "detail",
                "Mono, Poly",
                inner - 26.,
            ));
        }
        panel = panel.child(field);
    }
    let save = if edit { "Save changes" } else { "Save preset" };
    panel = panel.child(
        row()
            .gap(16.)
            .child(col().w((inner - 221.).max(0.)))
            .child(cancel)
            .child(primary(
                control(p, "save-template", save, Startup::save_template).w(110.),
                p,
                save,
            )),
    );
    let limit = height * 0.9;
    if !wide
        || limit < if d.fields.is_empty() { 710. } else { 782. }
        || d.fields.len() > 1
        || d.fields.iter().any(|r| matches!(r.1, 1 | 2))
        || state.menu.is_some()
        || !state.error.is_empty()
    {
        panel = panel.h(limit).scroll(ScrollSpec::default());
    }
    layer.child(panel)
}

fn picker(
    p: &theme::Palette,
    key: &str,
    selected: &str,
    index: usize,
    w: f32,
    menu: Option<usize>,
) -> El {
    control(p, key, selected, move |s, _| {
        s.editor.presets.menu = if menu == Some(index) {
            None
        } else {
            Some(index)
        }
    })
    .w(w)
    .h(36.)
    .center()
    .radius(10.)
    .border(1., p.border)
    .fill(p.card)
    .shadow(1., 3., Color::default().alpha(0.12))
    .child(
        row()
            .center_y()
            .child(caption(selected.to_owned()).w(w - 42.))
            .child(icon(&icons::DOWN, 16.).color(p.muted_foreground)),
    )
}
