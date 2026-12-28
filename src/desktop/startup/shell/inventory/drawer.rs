use super::*;
use rune::{col, row, Color, ScrollSpec};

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
    s: &Startup, p: &theme::Palette, session: &Session, id: u64, width: f32, height: f32,
) -> El {
    let state = &s.shell.inventory;
    let w = width.min(560.);
    let inner = w - 40.;
    let supplier = s.shell.current.slug == "suppliers";
    let catalog = s.shell.current.slug == "catalog";
    let editing = (supplier || catalog) && state.form.as_ref().is_some_and(|f| f.picker.is_empty());
    let mut body = col().key("drawer-body").w(inner).padding(5.).gap(12.)
        .h((height - if editing { 168. } else { 108. }).max(100.)).scroll(ScrollSpec::default());
    if let Some((message, _)) = s.shell.feedback {
        body = body.child(caption(message).wrap().role("status"));
    }
    let title = if let Some(f) = &state.form {
        body = editor(body, f, p, session, id, supplier, w >= 560., catalog);
        if state.picking { "Choose a preset" } else { match (supplier, f.id.is_empty()) {
            (true, true) => "New supplier",
            (true, false) => "Edit supplier",
            (false, true) if catalog && f.preset == "television" => "Add Television",
            (false, true) => "New item",
            (false, false) => "Edit item",
        }}
    } else if let Some(item) = &state.product {
        body = tools::product(body, state, p, session, id, item, inner - 10.);
        "Product details"
    } else if let Some((key, name)) = &state.history {
        body = supplier_detail(body, s, p, session, id, key, name);
        "Supplier details"
    } else { return col() };
    let mut panel = col().key("record-drawer").role("dialog").label(title)
        .absolute(width - w, 0.).size(w, height).padding(20.).gap(12.).fill(p.card)
        .box_shadow(rune::Shadow { x: -8., blur: 32., spread: -8.,
            color: Color::default().alpha(0.20), ..rune::Shadow::default() })
        .child(caption(title).font(rune::TextStyle::new(18., 600.)))
        .child(col().w_full().h(1.).fill(p.border)).child(body);
    if catalog && !editing {
        panel = panel.child(button(p, "close-product", "Close", Startup::close_record)
            .absolute(w-110., 12.).w(90.));
    }
    if editing {
        panel = panel.child(row().gap(12.)
            .child(super::super::glass::primary(button(p, "save", "Save", Startup::save_record).w((inner - 12.) / 2.), p))
            .child(button(p, "cancel", "Cancel", Startup::close_record).radius(20.).w((inner - 12.) / 2.)));
    }
    col().absolute(0., 0.).size(width, height).fill(Color::default().alpha(0.42)).child(panel)
}
