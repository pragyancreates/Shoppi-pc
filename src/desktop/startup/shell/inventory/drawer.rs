use super::*;
use rune::{Color, ScrollSpec, col, row};

impl State {
    pub(in crate::desktop::startup::shell) fn drawer(&self, slug: &str) -> bool {
        match slug {
            "suppliers" => self.form.is_some() || self.history.is_some(),
            "dashboard" => self.form.is_some(),
            "catalog" => self.form.is_some() || self.product.is_some(),
            _ => false,
        }
    }
}

pub(in crate::desktop::startup::shell) fn drawer(
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
    height: f32,
) -> El {
    let state = &s.shell.inventory;
    let w = width.min(560.);
    let supplier = s.shell.current.slug == "suppliers";
    let catalog = s.shell.current.slug == "catalog";
    let chooser = catalog && state.form.as_ref().is_some_and(|f| f.picker == "preset");
    let can_create = chooser
        && session
            .shortcut(id, crate::store::Operation::Settings)
            .is_ok();
    let tv = catalog
        && state
            .form
            .as_ref()
            .is_some_and(|f| f.preset == "television" && f.id.is_empty() && f.picker.is_empty());
    let editing = (supplier || catalog) && state.form.as_ref().is_some_and(|f| f.picker.is_empty());
    let inset = if (tv || chooser) && w >= 560. {
        48.
    } else {
        20.
    };
    let inner = w - 2. * inset;
    let mut body = col()
        .key("drawer-body")
        .w(inner)
        .padding(5.)
        .gap(if chooser { 8. } else { 12. })
        .h((height
            - if can_create {
                224.
            } else if tv || chooser {
                190.
            } else if editing {
                168.
            } else if catalog {
                142.
            } else {
                108.
            })
        .max(100.))
        .scroll(ScrollSpec::default());
    if let Some((message, _)) = s.shell.feedback {
        body = body.child(caption(message).wrap().role("status"));
    }
    let title: &str = if let Some(fields) = &state.custom {
        body = custom_preset(body, p, fields, id);
        "Create custom preset"
    } else if let Some(f) = &state.form {
        body = editor(s, body, f, p, session, id, supplier, w >= 560., catalog);
        if chooser {
            "What are you adding?"
        } else {
            match (supplier, f.id.is_empty()) {
                (true, true) => "New supplier",
                (true, false) => "Edit supplier",
                (false, true) if catalog && f.preset == "television" => "Add Television",
                (false, true) => "New item",
                (false, false) => "Edit item",
            }
        }
    } else if let Some(item) = &state.product {
        body = tools::product(body, s, p, session, id, item, inner - 10.);
        &item.name
    } else if let Some((key, name)) = &state.history {
        body = supplier_detail(body, s, p, session, id, key, name);
        "Supplier details"
    } else {
        return col();
    };
    let mut panel = col()
        .key("record-drawer")
        .role("dialog")
        .label(title)
        .absolute(width - w, 0.)
        .size(w, height)
        .px(inset)
        .py(if tv || chooser { 28. } else { 20. })
        .gap(12.)
        .fill(if catalog { p.background } else { p.card })
        .box_shadow(rune::Shadow {
            x: -8.,
            blur: 32.,
            spread: -8.,
            color: Color::default().alpha(0.20),
            ..rune::Shadow::default()
        })
        .child(if catalog {
            caption(title.to_owned())
                .w(inner - if state.product.is_some() { 136. } else { 92. })
                .font(rune::TextStyle::new(18., 600.).lh(26.))
                .wrap()
        } else {
            caption(title.to_owned()).font(rune::TextStyle::new(18., 600.))
        });
    if tv {
        panel = panel.child(
            caption("Category: Televisions (automatic)")
                .label("Preset: Television")
                .font(rune::TextStyle::new(12., 400.))
                .color(p.muted_foreground),
        );
    }
    if let Some(item) = &state.product {
        let level = session
            .history(id, &item.id)
            .ok()
            .map(|(units, _)| {
                if units <= 0 {
                    "Out of stock"
                } else if units <= item.point.unwrap_or(0) {
                    "Low stock"
                } else {
                    "In stock"
                }
            })
            .unwrap_or("—");
        panel = panel.child(
            caption(format!(
                "●  {level}      ●  {}",
                if item.archived { "Archived" } else { "Active" }
            ))
            .font(rune::TextStyle::new(11., 500.))
            .color(p.primary),
        );
    }
    panel = panel.child(col().w_full().h(1.).fill(p.border)).child(body);
    if let Some(item) = &state.product
        && !item.archived
    {
        let product = item.clone();
        let edit = action(p, "edit-product", "Edit product", move |s, tx| {
            let Page::Open(session, ..) = &s.page else {
                return;
            };
            let mut form = Form::new(&product);
            if !form.select(session, id, &product.preset) {
                return s.feedback("Enable the preset before editing.", tx);
            }
            let state = &mut s.shell.inventory;
            state.product = None;
            state.confirm_archive = false;
            state.tools.history = None;
            state.form = Some(form);
            tx.scroll_to("drawer-body", 0., 0.);
            tx.focus_when_shown("record-0", true);
        });
        let archive = action(p, "archive-product", "Archive product", |s, tx| {
            s.shell.inventory.confirm_archive = true;
            tx.focus_when_shown("keep-product", true);
        });
        panel = panel.child(
            row()
                .gap(4.)
                .absolute(w - 142., 18.)
                .child(edit)
                .child(archive),
        );
        if state.confirm_archive {
            let key = item.id.clone();
            panel = panel.child(
                col()
                    .absolute(12., 12.)
                    .w(w - 24.)
                    .padding(16.)
                    .gap(10.)
                    .fill(p.card)
                    .radius(12.)
                    .border(1., p.border)
                    .child(caption(format!("Archive {}?", item.name)).wrap())
                    .child(
                        row()
                            .gap(8.)
                            .child(
                                button(p, "keep-product", "Cancel", |s, tx| {
                                    s.shell.inventory.confirm_archive = false;
                                    tx.focus_when_shown("archive-product", true);
                                })
                                .w(108.),
                            )
                            .child(
                                button(p, "archive-confirm", "Archive", move |s, tx| {
                                    let Page::Open(session, ..) = &s.page else {
                                        return;
                                    };
                                    if session.archive_item(id, &key).is_ok() {
                                        s.shell.inventory.opener = "inventory-search".into();
                                        s.close_record(tx);
                                        s.feedback("Item archived.", tx);
                                    } else {
                                        s.shell.inventory.confirm_archive = false;
                                        s.feedback("Unable to archive item.", tx);
                                    }
                                })
                                .w(110.),
                            ),
                    ),
            );
        }
    }
    if tv {
        panel = panel.child(
            button(p, "choose-preset", "Change", |s, tx| {
                let f = s.inventory_form();
                f.picker = "preset";
                f.query = TextEdit::new("");
                tx.scroll_to("drawer-body", 0., 0.);
                tx.focus_when_shown("choice-search", true);
            })
            .w(78.)
            .px(4.)
            .absolute(w - 128., 22.),
        );
    }
    if can_create && state.custom.is_none() {
        panel = panel.child(
            button(p, "create-custom", "+  Create custom preset", |s, tx| {
                s.shell.inventory.custom = Some(std::array::from_fn(|_| TextEdit::new("")));
                tx.scroll_to("drawer-body", 0., 0.);
                tx.focus_when_shown("custom-0", true);
            })
            .w_full()
            .fill(p.background),
        );
    }
    if catalog && (editing || chooser) {
        let mut foot = row()
            .gap(8.)
            .child(col().w((inner - if chooser { 90. } else { 208. }).max(0.)));
        if editing {
            foot = foot.child(
                super::super::glass::primary(
                    button(p, "save", "Save item", Startup::save_record).w(110.),
                    p,
                )
                .radius(12.),
            );
        }
        panel = panel.child(col().h(1.).w_full().fill(p.border)).child(
            foot.child(
                button(p, "cancel-item", "Cancel", Startup::close_record)
                    .key("cancel")
                    .w(82.)
                    .radius(12.),
            ),
        );
    } else if editing {
        panel = panel.child(
            row()
                .gap(12.)
                .child(super::super::glass::primary(
                    button(p, "save", "Save", Startup::save_record).w((inner - 12.) / 2.),
                    p,
                ))
                .child(
                    button(p, "cancel", "Cancel", Startup::close_record)
                        .radius(20.)
                        .w((inner - 12.) / 2.),
                ),
        );
    }
    // Keep Save and Cancel next in the keyboard sequence after the last field.
    if catalog {
        panel = panel.child(
            super::super::control(p, "close-product", "Close", Startup::close_record)
                .absolute(w - 38., 12.)
                .size(26., 26.)
                .center()
                .hover(p.muted)
                .radius(13.)
                .child(rune::icon(&super::super::icons::CROSS, 16.).color(p.muted_foreground)),
        );
    }
    col()
        .absolute(0., 0.)
        .size(width, height)
        .fill(Color::default().alpha(if catalog { 0.8 } else { 0.42 }))
        .child(panel)
}

pub(super) fn television(
    s: &Startup,
    mut body: El,
    f: &Form,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    wide: bool,
) -> El {
    use rune::TextStyle as Font;
    let heading = |text: &'static str| {
        caption(text)
            .font(Font::new(12., 600.).tracking(0.45).lh(16.))
            .color(p.primary)
    };
    let pair = || if wide { row() } else { col() }.gap(12.).w_full();
    let field = |n: usize, title: &'static str, hint: &'static str, half: bool| {
        let unavailable = n == 5 && f.no_model;
        let input = inventory_field(p, &f.fields[n], LABELS[n].into())
            .key(format!("record-{n}"))
            .disabled(unavailable)
            .h(36.)
            .radius(10.)
            .w_full()
            .fill(p.background)
            .border(1., p.input)
            .placeholder(hint, p.muted_foreground)
            .on_edit(move |s: &mut Startup| &mut s.inventory_form().fields[n]);
        let group = col()
            .gap(6.)
            .child(caption(title).font(Font::new(14., 500.).lh(20.)))
            .child(input);
        if half && wide {
            group.w(220.)
        } else {
            group.w_full()
        }
    };
    body = body
        .gap(16.)
        .child(heading("TELEVISION"))
        .child(field(0, "Name *", "TV", false))
        .child(
            pair()
                .child(field(4, "Brand / Make", "e.g. LG, Samsung", true))
                .child(field(
                    5,
                    if f.no_model {
                        "Model No."
                    } else {
                        "Model No. *"
                    },
                    "Exactly as printed on the box",
                    true,
                )),
        )
        .child(
            super::super::control(p, "no-model", "No model number", |s, _| {
                s.inventory_form().no_model ^= true
            })
            .child(
                row()
                    .gap(8.)
                    .center_y()
                    .child(
                        col()
                            .size(16., 16.)
                            .center()
                            .border(1., p.muted_foreground)
                            .radius(3.)
                            .child(caption(if f.no_model { "✓" } else { "" })),
                    )
                    .child(caption("No model number")),
            ),
        )
        .child(heading("TELEVISION DETAILS"));
    body = body.child(
        col()
            .w_full()
            .gap(6.)
            .child(caption("Size").font(Font::new(14., 500.).lh(20.)))
            .child(
                inventory_field(p, &f.tv[0], TV_FIELDS[0].into())
                    .key("tv-0")
                    .w_full()
                    .radius(10.)
                    .border(1., p.input)
                    .placeholder("in", p.muted_foreground)
                    .on_edit(|s: &mut Startup| &mut s.inventory_form().tv[0]),
            ),
    );
    let select =
        |n: usize, title: &'static str, hint: &'static str, options: &'static [&'static str]| {
            let gst = n == 9;
            let value = if gst {
                f.fields[9].text.trim()
            } else {
                f.tv[n].text.trim()
            };
            let display = if value.is_empty() {
                hint.to_owned()
            } else if gst {
                format!("{value}%")
            } else {
                value.to_owned()
            };
            let key = format!("tv-{n}");
            let mut group = col()
                .gap(6.)
                .child(caption(title).font(Font::new(14., 500.).lh(20.)))
                .child(
                    super::super::control(p, &key, title, move |s, tx| {
                        let form = s.inventory_form();
                        form.tv_menu = if form.tv_menu == Some(n) {
                            None
                        } else {
                            Some(n)
                        };
                        if form.tv_menu.is_some() {
                            tx.focus_when_shown("tv-choice-0", true);
                        }
                    })
                    .w_full()
                    .min_h(36.)
                    .center_y()
                    .border(1., p.input)
                    .fill(p.background)
                    .hover(p.muted)
                    .radius(10.)
                    .px(12.)
                    .child(caption(display).color(if value.is_empty() {
                        p.muted_foreground
                    } else {
                        p.foreground
                    }))
                    .child(
                        rune::icon(&super::super::icons::DOWN, 14.)
                            .absolute(
                                if gst && wide {
                                    192.
                                } else if wide {
                                    426.
                                } else {
                                    204.
                                },
                                11.,
                            )
                            .color(p.muted_foreground),
                    ),
                );
            if f.tv_menu == Some(n) {
                for (j, &option) in options.iter().enumerate() {
                    group = group.child(button(
                        p,
                        &format!("tv-choice-{j}"),
                        if option.is_empty() { "Clear" } else { option },
                        move |s, tx| {
                            let form = s.inventory_form();
                            if gst {
                                form.fields[9] = TextEdit::new(option);
                            } else {
                                form.tv[n] = TextEdit::new(option);
                            }
                            form.tv_menu = None;
                            tx.focus_when_shown(format!("tv-{n}"), true);
                        },
                    ));
                }
            }
            if gst && wide {
                group.w(220.)
            } else {
                group.w_full()
            }
        };
    body = body
        .child(select(
            1,
            "Display",
            "Select display",
            &["LED", "QLED", "OLED", ""],
        ))
        .child(select(
            2,
            "Resolution",
            "Select resolution",
            &["1080p", "2K", "4K", ""],
        ));
    body = body
        .child(heading("PRICING"))
        .child(
            pair()
                .child(field(8, "Cost Price (₹)", "0", true))
                .child(field(7, "Selling Price (₹)", "0", true)),
        )
        .child(heading("TAX & UNIT"))
        .child(
            pair()
                .child(select(
                    9,
                    "GST Slab",
                    "Select rate",
                    &["0", "5", "12", "18", "28"],
                ))
                .child(field(12, "Unit", "Nos", true)),
        )
        .child(field(10, "HSN / SAC Code", "8528", false));
    if let Some((_, description)) = code_choices(f.fields[10].text.trim(), false)
        .into_iter()
        .find(|(k, _)| k == f.fields[10].text.as_str())
    {
        body = body.child(
            caption(description)
                .font(Font::new(11., 400.))
                .color(p.muted_foreground)
                .wrap(),
        );
    }
    body = body
        .child(
            button(p, "choose-code", "Look up HSN / SAC", |s, tx| {
                let form = s.inventory_form();
                form.picker = "code";
                form.query = TextEdit::new("");
                tx.scroll_to("drawer-body", 0., 0.);
                tx.focus_when_shown("choice-search", true);
            })
            .radius(10.),
        )
        .child(
            pair()
                .child(field(11, "Current Stock", "1", true))
                .child(field(15, "Reorder Point", "2", true)),
        )
        .child(col().h(1.).fill(p.border).w_full())
        .child(heading("Advanced settings"))
        .child(field(
            2,
            "Barcode",
            "Scan or type barcode (optional)",
            false,
        ))
        .child(caption("Preferred supplier"))
        .child(
            button(
                p,
                "choose-supplier",
                &format!(
                    "Supplier: {}",
                    session
                        .inventory_supplier_name(id, &f.supplier)
                        .unwrap_or_default()
                ),
                |s, tx| {
                    let form = s.inventory_form();
                    form.picker = "supplier";
                    form.query = TextEdit::new("");
                    tx.scroll_to("drawer-body", 0., 0.);
                    tx.focus_when_shown("choice-search", true);
                },
            )
            .radius(10.),
        )
        .child(button(
            p,
            "extra-fields",
            if f.advanced {
                "Hide additional fields"
            } else {
                "Additional fields"
            },
            |s, tx| {
                let open = !s.inventory_form().advanced;
                if !open { tx.focus("extra-fields", true); }
                s.disclose(open, true, tx);
                s.inventory_form().advanced = open;
            },
        ));
    if f.advanced || s.progress("hide-answer").is_some() {
        let mut extra = col().w_full().gap(12.);
        for n in [1, 3, 6, 13, 14, 16, 17, 18] {
            extra = extra.child(field(n, LABELS[n], "", false));
        }
        extra = extra.child(button(
            p,
            "needs",
            if f.needs {
                "Needs Details: Yes"
            } else {
                "Needs Details: No"
            },
            |s, _| s.inventory_form().needs ^= true,
        ));
        body = body.child(s.reveal(extra, f.advanced));
    }
    body
}

fn custom_preset(mut el: El, p: &theme::Palette, fields: &[TextEdit; 4], id: u64) -> El {
    el = el.gap(12.).child(
        caption("Separate multiple aliases and fields with commas.")
            .wrap()
            .color(p.muted_foreground),
    );
    for (n, label) in [
        "Preset name",
        "Aliases",
        "Required fields",
        "Optional fields",
    ]
    .into_iter()
    .enumerate()
    {
        el = el.child(caption(label)).child(
            inventory_field(p, &fields[n], label.into())
                .key(format!("custom-{n}"))
                .w_full()
                .on_edit(move |s: &mut Startup| {
                    &mut s
                        .shell
                        .inventory
                        .custom
                        .as_mut()
                        .expect("mounted preset editor")[n]
                }),
        );
    }
    el.child(super::super::glass::primary(
        button(p, "save-custom", "Save and use preset", move |s, tx| {
            let Page::Open(session, ..) = &s.page else {
                return;
            };
            let Some([name, aliases, required, optional]) = &s.shell.inventory.custom else {
                return;
            };
            let Ok(key) = session.save_custom(
                id,
                None,
                &name.text,
                &aliases.text,
                &required.text,
                &optional.text,
            ) else {
                tx.focus_when_shown("custom-0", true);
                return s.feedback(
                    "Check the preset name, aliases and fields for blanks or duplicates.",
                    tx,
                );
            };
            let state = &mut s.shell.inventory;
            state.custom = None;
            let Some(form) = state.form.as_mut() else {
                return;
            };
            if !form.select(session, id, &key) {
                form.query = TextEdit::new("");
                tx.focus_when_shown("choice-search", true);
                return s.feedback("Preset saved. Choose it from the list.", tx);
            }
            state.picking = false;
            form.picker = "";
            s.shell.feedback = None;
            tx.scroll_to("drawer-body", 0., 0.);
            tx.focus_when_shown("record-0", true);
        }),
        p,
    ))
}
