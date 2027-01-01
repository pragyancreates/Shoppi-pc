use super::super::onboarding::button;
use super::{Effect, El, Page, Session, Startup, TextEdit, Tx, caption, theme};
use crate::store::inventory::{Item, SupplierTerms};

pub(super) fn inventory_field(p: &theme::Palette, edit: &TextEdit, label: String) -> El {
    crate::desktop::field(p, edit, label).border(2., p.muted_foreground)
}
pub(super) mod billing;
pub(in crate::desktop::startup) use billing::report_pdf;
pub(super) mod dashboard;
mod drawer;
mod tools;
pub(super) use drawer::drawer;

const FILTERS: [&str; 6] = [
    "Active",
    "Tracked",
    "Untracked",
    "Service",
    "Needs Details",
    "Archived",
];
const SUPPLIER_FIELDS: [&str; 9] = [
    "Supplier name",
    "Contact person",
    "Phone",
    "Email",
    "Address",
    "Notes",
    "Lead time (days)",
    "Payment terms",
    "Minimum order quantity",
];

#[test]
fn supplier_minimum_preserves_thousandths_and_blank() {
    assert_eq!(minimum_order(""), Some(None));
    assert_eq!(minimum_order("0"), Some(Some(0)));
    assert_eq!(minimum_order("2.075"), Some(Some(2075)));
    assert_eq!(show_minimum(Some(2500)), "2.5");
    for invalid in ["-1", "-0.1", "2.0001", "1000000000000"] {
        assert_eq!(minimum_order(invalid), None);
    }
}

fn minimum_order(text: &str) -> Option<Option<i64>> {
    let text = text.trim();
    if text.is_empty() {
        return Some(None);
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty()
        || fraction.len() > 3
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    format!("{whole}{fraction:0<3}")
        .parse::<i64>()
        .ok()
        .filter(|n| *n <= 999_999_999_999_999)
        .map(Some)
}

fn show_minimum(quantity: Option<i64>) -> String {
    quantity
        .map(|n| {
            format!("{}.{:03}", n / 1000, n % 1000)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        })
        .unwrap_or_default()
}

fn optional_count(text: &str) -> Option<Option<i64>> {
    let text = text.trim();
    if text.is_empty() {
        Some(None)
    } else {
        text.parse::<i32>()
            .ok()
            .filter(|n| *n >= 0)
            .map(|n| Some(i64::from(n)))
    }
}

const LABELS: [&str; 19] = [
    "Item name",
    "SKU",
    "Barcode",
    "Source",
    "Brand",
    "Model",
    "Specifications / attributes",
    "Sale price",
    "Purchase price",
    "GST (%)",
    "HSN",
    "Opening quantity",
    "Unit",
    "Description",
    "Category",
    "Reorder point",
    "Order quantity",
    "Item lead time (days)",
    "Item safety multiplier",
];

pub(super) struct State {
    pub(super) entering: bool,
    empty_shelf: std::cell::Cell<bool>,
    pub(super) search: TextEdit,
    pub(super) tools: tools::Tools,
    product: Option<Item>,
    confirm_archive: bool,
    facets: [(String, String); 3],
    facet_menu: Option<usize>,
    picking: bool,
    custom: Option<[TextEdit; 4]>,
    export_path: TextEdit,
    opener: String,
    offset: usize,
    filter: usize,
    reverse: bool,
    sort_from: f32,
    closing_facet: Option<usize>,
    facet_from: f32,
    history: Option<(String, String)>,
    selected: Option<usize>,
    pub(super) form: Option<Form>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            entering: false,
            empty_shelf: Default::default(),
            search: TextEdit::new(""),
            tools: tools::Tools::default(),
            product: None,
            confirm_archive: false,
            facets: Default::default(),
            facet_menu: None,
            picking: false,
            custom: None,
            export_path: TextEdit::new(""),
            opener: String::new(),
            offset: 0,
            filter: 0,
            reverse: false,
            sort_from: 0.,
            closing_facet: None,
            facet_from: 0.,
            history: None,
            selected: None,
            form: None,
        }
    }
}

pub(super) struct Form {
    id: String,
    fields: Vec<TextEdit>,
    kind: String,
    needs: bool,
    supplier: String,
    supplier_active: bool,
    inline_supplier: bool,
    from_shelf: bool,
    preset: String,
    specs: Vec<(String, bool, TextEdit)>,
    template: Option<crate::store::custom::Template>,
    tv: [TextEdit; 3],
    no_model: bool,
    advanced: bool,
    tv_menu: Option<usize>,
    attribute_menu: Option<usize>,
    pub(in crate::desktop::startup::shell) picker: &'static str,
    query: TextEdit,
}

fn decimal(n: i64) -> String {
    format!("{}.{:02}", n / 100, n % 100)
}

fn hundredths(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return Some(0);
    }
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() || part.len() > 2 || !text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return None;
    }
    format!("{whole}{part:0<2}").parse().ok()
}

// Shoppi web lib/presets/electronics-appliances.ts
const TV_FIELDS: [&str; 3] = ["Size (in)", "Display", "Resolution"];

impl Form {
    fn new(i: &Item) -> Self {
        let fields = [
            &i.name,
            &i.sku,
            &i.barcode,
            &i.source,
            &i.brand,
            &i.model,
            &i.specs,
            &decimal(i.price),
            &decimal(i.cost),
            &decimal(i.gst),
            &i.code,
            &i.opening.to_string(),
            &i.unit,
            &i.description,
            &i.category,
            &i.point.map(|v| v.to_string()).unwrap_or_default(),
            &i.quantity.map(|v| v.to_string()).unwrap_or_default(),
            &i.lead.map(|v| v.to_string()).unwrap_or_default(),
            &i.safety.map(|v| v.to_string()).unwrap_or_default(),
        ]
        .into_iter()
        .map(|v| TextEdit::new(v))
        .collect();
        Self {
            id: i.id.clone(),
            fields,
            kind: if i.kind.is_empty() {
                "Tracked".into()
            } else {
                i.kind.clone()
            },
            needs: i.needs,
            supplier: i.supplier.clone(),
            supplier_active: true,
            inline_supplier: false,
            from_shelf: false,
            preset: i.preset.clone(),
            specs: vec![],
            template: None,
            tv: [""; 3].map(TextEdit::new),
            no_model: false,
            advanced: false,
            tv_menu: None,
            attribute_menu: None,
            picker: "",
            query: TextEdit::new(""),
        }
    }

    fn item(&self) -> Option<Item> {
        let v = |n: usize| self.fields[n].text.trim().to_owned();
        let mut specs = v(6);
        if self.preset == "television" {
            for (label, field) in TV_FIELDS.iter().zip(&self.tv) {
                let value = field.text.trim();
                if !value.is_empty() {
                    if !specs.is_empty() {
                        specs.push_str(" · ");
                    }
                    specs.push_str(&format!("{label}: {value}"));
                }
            }
        }
        Some(Item {
            id: self.id.clone(),
            name: v(0),
            sku: v(1),
            barcode: v(2),
            source: v(3),
            brand: v(4),
            model: if self.preset == "television" && self.no_model {
                String::new()
            } else {
                v(5)
            },
            specs,
            price: hundredths(&v(7))?,
            cost: hundredths(&v(8))?,
            gst: hundredths(&v(9))?,
            code: v(10),
            opening: v(11).parse().ok()?,
            kind: self.kind.clone(),
            needs: self.needs,
            preset: self.preset.clone(),
            supplier: self.supplier.clone(),
            unit: v(12),
            description: v(13),
            category: v(14),
            point: if v(15).is_empty() {
                None
            } else {
                Some(v(15).parse().ok()?)
            },
            quantity: if v(16).is_empty() {
                None
            } else {
                Some(v(16).parse().ok()?)
            },
            lead: if v(17).is_empty() {
                None
            } else {
                Some(v(17).parse().ok()?)
            },
            safety: if v(18).is_empty() {
                None
            } else {
                Some(v(18).parse().ok()?)
            },
            ..Item::default()
        })
    }

    fn select(&mut self, session: &Session, id: u64, key: &str) -> bool {
        self.template = None;
        self.specs = if key.starts_with("custom:") {
            let Ok(rows) = session.spec_fields(id, &self.id, key) else {
                return false;
            };
            let Ok(template) = session.template(id, key) else {
                return false;
            };
            if self.id.is_empty()
                && let Some(t) = &template
            {
                self.fields[9] = TextEdit::new(&t.gst);
                self.fields[10] = TextEdit::new(&t.hsn);
                self.fields[12] = TextEdit::new(&t.unit);
                self.fields[14] = TextEdit::new(&t.category);
                self.kind = if t.track { "Tracked" } else { "Untracked" }.into();
            }
            self.template = template;
            rows.into_iter()
                .map(|(k, r, v)| (k, r, TextEdit::new(&v)))
                .collect()
        } else {
            vec![]
        };
        if key == "television"
            && self.id.is_empty()
            && self.kind != "Service"
            && self.fields[10].text.is_empty()
        {
            self.fields[10] = TextEdit::new("8528");
        }
        self.attribute_menu = None;
        self.tv_menu = None;
        self.preset = key.into();
        true
    }
}

impl Startup {
    fn inventory_form(&mut self) -> &mut Form {
        self.shell
            .inventory
            .form
            .as_mut()
            .expect("only bound to mounted editor")
    }

    pub(in crate::desktop::startup) fn new_record(&mut self, tx: &mut Tx) {
        let mut form = Form::new(&Item::default());
        form.from_shelf = self.shell.inventory.empty_shelf.get();
        if self.shell.current.slug == "suppliers" {
            form.fields = SUPPLIER_FIELDS.iter().map(|_| TextEdit::new("")).collect();
        }
        self.shell.inventory.form = Some(form);
        if matches!(self.shell.current.slug, "suppliers" | "catalog") {
            self.shell.inventory.opener = "new-record".into();
        } else {
            tx.scroll_to("workspace", 0., 0.);
        }
        tx.focus_when_shown("record-0", true);
    }

    pub(in crate::desktop::startup::shell) fn close_record(&mut self, tx: &mut Tx) {
        if self.shell.inventory.custom.take().is_some() {
            self.shell.feedback = None;
            tx.focus_when_shown("create-custom", true);
            return;
        }
        self.shell.inventory.confirm_archive = false;
        if self.shell.current.slug == "catalog" && self.shell.inventory.product.take().is_some() {
            self.shell.inventory.tools.history = None;
            tx.focus_when_shown(std::mem::take(&mut self.shell.inventory.opener), true);
            return;
        }
        if matches!(
            self.shell.current.slug,
            "suppliers" | "dashboard" | "catalog"
        ) && self.shell.inventory.form.is_some()
        {
            self.shell.inventory.picking = false;
            let state = &mut self.shell.inventory;
            state.form = None;
            self.shell.request = None;
            tx.focus_when_shown(std::mem::take(&mut state.opener), true);
            return;
        }
        self.shell.inventory = State::default();
        self.shell.request = None;
        if self.shell.current.slug == "invoices" {
            self.focus_product(tx);
        } else if self.shell.current.slug == "purchase-orders" {
            tx.focus_when_shown(self.shell.po.entry_focus(), true);
        } else {
            tx.scroll_to("workspace", 0., 0.);
            tx.focus_when_shown("new-record", true);
        }
    }

    fn save_record(&mut self, tx: &mut Tx) {
        let Page::Open(session, index, _) = &self.page else {
            return;
        };
        let id = self.companies[*index].id;
        let Some(form) = &self.shell.inventory.form else {
            return;
        };
        if form.fields[0].text.trim().is_empty() {
            tx.focus("record-0", true);
            return self.feedback("Enter a name.", tx);
        }
        if self.shell.current.slug == "catalog" && form.preset == "television" && form.id.is_empty()
        {
            if !form.no_model && form.fields[5].text.trim().is_empty() {
                tx.focus("record-5", true);
                return self.feedback("Enter a model or select No model number.", tx);
            }
            let size = form.tv[0].text.trim();
            if !size.is_empty() && !size.parse::<f64>().is_ok_and(|n| n.is_finite() && n > 0.) {
                tx.focus("tv-0", true);
                return self.feedback("Enter a positive screen size in inches.", tx);
            }
        }
        let product = form.id.is_empty() && !form.inline_supplier && self.shell.current.slug != "suppliers";
        let shelf = product && form.from_shelf && self.shell.current.slug == "catalog"
            && self.shell.inventory.empty_shelf.get() && matches!(session.catalog_counts(id), Ok((0, _)));
        let result = if self.shell.current.slug == "suppliers" || form.inline_supplier {
            let value = |i: usize| form.fields[i].text.trim().to_owned();
            let Some(lead_days) = optional_count(&value(6)) else {
                self.shell.invalid_record = 6;
                self.effect("invalid", tx);
                tx.focus("record-6", true);
                return;
            };
            let Some(minimum_milliunits) = minimum_order(&value(8)) else {
                self.shell.invalid_record = 8;
                self.effect("invalid", tx);
                tx.focus("record-8", true);
                return;
            };
            session.save_profile(
                id,
                &form.id,
                &value(0),
                &value(1),
                &SupplierTerms {
                    phone: value(2),
                    email: value(3),
                    address: value(4),
                    notes: value(5),
                    lead_days,
                    payment: value(7),
                    minimum_milliunits,
                },
                form.supplier_active,
            )
        } else {
            let Some(item) = form.item() else {
                return self.feedback("Check prices, GST and whole opening units.", tx);
            };
            if let Some(n) = form
                .specs
                .iter()
                .position(|(_, required, v)| *required && v.text.trim().is_empty())
            {
                tx.focus(format!("attribute-{n}"), true);
                return self.feedback("Complete the required fields.", tx);
            }
            if let Some(t) = &form.template
                && let Some(n) = form.specs.iter().position(|(name, _, v)| {
                    !v.text.trim().is_empty()
                        && !t
                            .fields
                            .iter()
                            .any(|f| &f.key == name && f.accepts(v.text.trim()))
                })
            {
                tx.focus(format!("attribute-{n}"), true);
                return self.feedback("Check the attribute type and available choices.", tx);
            }
            let values: Vec<_> = form
                .specs
                .iter()
                .map(|(k, _, v)| (k.as_str(), v.text.as_str()))
                .collect();
            session.save_item(id, &item, &values)
        };
        if let Ok(key) = result {
            if self.shell.current.slug == "invoices" {
                self.shell.bill.choose_catalog(session, id, &key, false);
            }
            if form.inline_supplier {
                self.shell
                    .po
                    .choose_supplier(&key, form.fields[0].text.trim());
            } else if self.shell.current.slug == "purchase-orders"
                && let Ok(item) = session.catalog_item(id, &key)
            {
                self.shell.po.add(&item);
            }
            if self.shell.current.slug == "suppliers" && !form.supplier_active {
                self.shell.inventory.opener = "inventory-filter".into();
            }
            let supplier = form.inline_supplier;
            self.close_record(tx);
            self.feedback("Saved to local books.", tx);
            if supplier {
                self.effect("supplier", tx);
            } else if product {
                self.shell.feedback_icon = (!shelf).then_some("product");
                self.effect(if shelf { "shelf" } else { "product" }, tx);
            }
        } else {
            if self.shell.inventory.drawer(self.shell.current.slug) {
                tx.scroll_to("drawer-body", 0., 0.);
            } else {
                tx.scroll_to("workspace", 0., 0.);
            }
            self.feedback(
                if self.shell.current.slug == "suppliers" || form.inline_supplier {
                    "Could not save this supplier. Check the details and try again."
                } else {
                    "Save failed. Check barcode, code, amounts and preset."
                },
                tx,
            );
        }
    }
}

pub(super) fn view(el: El, s: &Startup, p: &theme::Palette, session: &Session, id: u64) -> El {
    directory(el, s, p, session, id, 0.)
}

fn action(
    p: &theme::Palette,
    key: &str,
    label: &str,
    callback: impl Fn(&mut Startup, &mut Tx) + Clone + 'static,
) -> El {
    let short = match key.split('-').next() {
        Some("history") => "Details",
        Some("edit") => "Edit",
        Some("resume") => "Reactivate",
        Some("archive") => "Archive",
        _ => "Deactivate",
    };
    let glyph = match short {
        "Details" => &super::icons::BOOK,
        "Edit" => &super::icons::EDIT,
        "Reactivate" => &super::icons::CHECK,
        _ => &super::icons::ARCHIVE,
    };
    super::control(p, key, label, callback)
        .help(short)
        .size(36., 36.)
        .center()
        .radius(18.)
        .hover(p.muted)
        .child(rune::icon(glyph, 16.).color(p.muted_foreground))
}

type SupplierRows = (
    Vec<crate::store::inventory::Supplier>,
    std::collections::HashMap<String, i64>,
);

fn supplier_rows(
    session: &Session,
    id: u64,
    term: &str,
    inactive: bool,
) -> Result<SupplierRows, Box<dyn std::error::Error>> {
    let mut rows = Vec::new();
    loop {
        let page = session.suppliers(id, term, inactive, rows.len())?;
        let done = page.len() < 11;
        rows.extend(page);
        if done {
            break;
        }
    }
    Ok((rows, session.supplier_links(id)?))
}

fn export_suppliers(
    session: &Session,
    id: u64,
    term: &str,
    inactive: bool,
    path: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let (rows, links) = supplier_rows(session, id, term, inactive)?;
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record([
        "Supplier",
        "Contact",
        "Phone",
        "Email",
        "Address",
        "Notes",
        "Lead days",
        "Payment terms",
        "Minimum",
        "Status",
        "Linked items",
    ])?;
    for row in rows {
        let t = row.terms;
        csv.write_record(
            [
                row.name,
                row.contact,
                t.phone,
                t.email,
                t.address,
                t.notes,
                t.lead_days.map(|v| v.to_string()).unwrap_or_default(),
                t.payment,
                show_minimum(t.minimum_milliunits),
                if inactive { "Inactive" } else { "Active" }.into(),
                links.get(&row.id).unwrap_or(&0).to_string(),
            ]
            .map(|value| {
                if value.trim_start().starts_with(['=', '+', '-', '@']) {
                    format!("'{value}")
                } else {
                    value
                }
            }),
        )?;
    }
    crate::desktop::startup::output::save_bytes(path, &csv.into_inner()?)?;
    Ok(())
}

fn sort_pose(s: &Startup) -> f32 {
    let state = &s.shell.inventory;
    let t = s.progress("sort").unwrap_or(1.);
    let target = if state.reverse { 180. } else { 0. };
    state.sort_from + (target - state.sort_from) * t * t * (3. - 2. * t)
}

fn facet_pose(s: &Startup, n: usize) -> f32 {
    let state = &s.shell.inventory;
    if state.facet_menu != Some(n) && state.closing_facet != Some(n) { return 0.; }
    s.dropdown_pose(state.facet_menu == Some(n), state.facet_from)
}

fn toggle_facet(s: &mut Startup, n: usize, tx: &mut Tx) {
    let from = facet_pose(s, n);
    let state = &mut s.shell.inventory;
    let open = state.facet_menu != Some(n);
    state.facet_from = from;
    state.facet_menu = open.then_some(n);
    state.closing_facet = (!open).then_some(n);
    if open { tx.focus_when_shown("facet-option-0", true); }
    else { tx.focus_when_shown(format!("facet-{n}"), true); }
    s.effect(if open { "dropdown" } else { "collapse" }, tx);
}

pub(super) fn directory(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    width: f32,
) -> El {
    let state = &s.shell.inventory;
    let suppliers = s.shell.current.slug == "suppliers";
    if !suppliers
        && s.shell.current.slug != "catalog"
        && let Some(f) = &state.form
    {
        return editor(
            s, el,
            f,
            p,
            session,
            id,
            suppliers || f.inline_supplier,
            false,
            false,
        );
    }
    let filter = FILTERS[state.filter];
    let inactive = filter == "Archived";

    let search_label = if suppliers {
        "Search suppliers"
    } else {
        "Search stock"
    };
    let wide = suppliers && width >= 840.;
    let create = if suppliers {
        super::glass::primary(
            super::control(p, "new-record", "Add supplier", Startup::new_record)
                .w(width.min(148.))
                .min_h(36.)
                .center()
                .fill(p.primary)
                .child(
                    caption("+   New Supplier")
                        .font(rune::TextStyle::new(12., 600.))
                        .color(p.primary_foreground),
                ),
            p,
        )
        .radius(12.)
    } else {
        super::glass::primary(
            button(p, "save", "+  New Item", |s, tx| {
                s.new_record(tx);
                let state = &mut s.shell.inventory;
                state.picking = true;
                state.form.as_mut().unwrap().picker = "preset";
                tx.focus_when_shown("choice-search", true);
            })
            .key("new-record")
            .label("Add Item")
            .w(148.),
            p,
        )
        .radius(10.)
    };
    let search = inventory_field(p, &state.search, search_label.into())
        .key("inventory-search")
        .border(
            if suppliers { 1. } else { 2. },
            if suppliers {
                p.input
            } else {
                p.muted_foreground
            },
        )
        .w(if suppliers { width.min(300.) } else { 284. })
        .on_edit(|s: &mut Startup| {
            s.shell.inventory.offset = 0;
            &mut s.shell.inventory.search
        });
    let status_filter = button(
        p,
        "inventory-filter",
        &format!(
            "Show: {}",
            if suppliers && inactive {
                "Inactive"
            } else {
                filter
            }
        ),
        move |s, _| {
            let state = &mut s.shell.inventory;
            state.offset = 0;
            state.filter = if suppliers {
                if inactive { 0 } else { 5 }
            } else {
                (state.filter + 1) % FILTERS.len()
            };
        },
    )
    .w(if suppliers { width.min(180.) } else { 284. });
    let toolbar = if !suppliers && width >= 1170. && !state.tools.selected() {
        let count = session
            .catalog_counts(id)
            .ok()
            .map(|(all, needs)| format!("{all} items · {needs} need details"))
            .unwrap_or_default();
        rune::col()
            .w(width)
            .h(148.)
            .child(
                caption(count)
                    .absolute(0., -16.)
                    .font(rune::TextStyle::new(14., 400.))
                    .color(p.muted_foreground),
            )
            .child(
                super::glass::card(
                    rune::col().w(width).h(112.).padding(16.).child(
                        caption("Needs details     Items missing key fields or awaiting review")
                            .font(rune::TextStyle::new(12., 500.))
                            .color(p.muted_foreground),
                    ),
                    p,
                )
                .radius(16.)
                .absolute(0., 32.),
            )
            .child(create.absolute(width - 148., -22.))
            .child(
                search
                    .absolute(16., 88.)
                    .w(224.)
                    .border(1., p.input)
                    .radius(10.)
                    .placeholder("Search products, SKU, model…", p.muted_foreground),
            )
            .child(status_filter.absolute(820., 88.).w(160.))
    } else if wide {
        rune::col()
            .w(width)
            .h(140.)
            .child(create.absolute(width - 148., 0.))
            .child(
                caption(search_label)
                    .absolute(0., 70.)
                    .font(rune::TextStyle::new(12., 500.))
                    .color(p.muted_foreground),
            )
            .child(
                search
                    .absolute(0., 94.)
                    .placeholder("Search suppliers…", p.muted_foreground),
            )
            .child(status_filter.absolute(0., 22.).radius(10.))
    } else {
        rune::col()
            .w_full()
            .gap(8.)
            .child(create)
            .child(caption(search_label))
            .child(search)
            .child(status_filter)
    };
    let more;
    if suppliers {
        let Ok((rows, links)) = supplier_rows(session, id, &state.search.text, inactive) else {
            return el.child(caption("Cannot load suppliers."));
        };
        more = rows.len() > state.offset + 10;
        let export_bar = if width >= 840. {
            rune::row().center_y()
        } else {
            rune::col()
        };
        let export_bar = export_bar
            .gap(8.)
            .child(
                inventory_field(p, &state.export_path, "Supplier CSV path".into())
                    .placeholder("CSV file path…", p.muted_foreground)
                    .key("supplier-file")
                    .border(1., p.input)
                    .radius(10.)
                    .w(width.min(250.))
                    .on_edit(|s: &mut Startup| &mut s.shell.inventory.export_path),
            )
            .child(
                button(p, "export-suppliers", "Export CSV", move |s, tx| {
                    let Page::Open(session, ..) = &s.page else {
                        return;
                    };
                    let state = &s.shell.inventory;
                    let path = std::path::Path::new(state.export_path.text.trim());
                    if path.extension().and_then(|v| v.to_str()) == Some("csv")
                        && export_suppliers(session, id, &state.search.text, inactive, path).is_ok()
                    {
                        s.exported("Supplier CSV saved.", tx);
                    } else {
                        s.feedback("Enter a new absolute .csv path outside local books.", tx);
                    }
                })
                .label("Export filtered suppliers CSV")
                .radius(12.)
                .w(width.min(120.)),
            );
        let count = caption(format!("{} suppliers", rows.len())).color(p.muted_foreground);
        el = if wide {
            el.child(
                toolbar
                    .child(export_bar.absolute(width - 534., 0.))
                    .child(count.absolute(0., 0.)),
            )
        } else {
            el.child(count).child(toolbar).child(export_bar)
        };
        let mut table = super::glass::card(rune::col().w(width).py(6.), p).radius(16.);
        let width = width - 2.;
        let inline = width >= 1010.;
        let data_width = if inline { width - 210. } else { width };
        let labels = [
            "Name",
            "Phone",
            "Lead time",
            "Linked items",
            "Contact person",
            "Email",
            "Payment terms",
        ];
        let widths = [0.24, 0.14, 0.10, 0.10, 0.14, 0.14, 0.14];
        if width >= 840. {
            let heading = super::table_row(
                p,
                data_width,
                labels,
                labels.map(String::from),
                widths,
                7,
                true,
            );
            table = table.child(if inline {
                rune::row()
                    .center_y()
                    .w_full()
                    .fill(p.muted.alpha(0.5))
                    .child(heading)
                    .child(
                        caption("Status       Actions")
                            .font(rune::TextStyle::new(14., 500.).lh(20.))
                            .color(p.muted_foreground),
                    )
            } else {
                heading
            });
        }
        for row in rows.into_iter().skip(state.offset).take(10) {
            let status = if inactive { "Inactive" } else { "Active" };
            let blank = |v: &String| {
                if v.is_empty() {
                    "—".to_owned()
                } else {
                    v.clone()
                }
            };
            let line = if inline {
                rune::row().center_y()
            } else {
                rune::col()
            };
            table = table.child(rune::col().w_full().h(1.).fill(p.border.alpha(0.6)));
            let line = line
                .gap(6.)
                .w_full()
                .min_h(52.)
                .hover(p.muted.alpha(0.4))
                .child(super::table_row(
                    p,
                    data_width,
                    labels,
                    [
                        row.name.clone(),
                        blank(&row.terms.phone),
                        row.terms
                            .lead_days
                            .map_or("—".into(), |d| format!("{d} days")),
                        links.get(&row.id).unwrap_or(&0).to_string(),
                        blank(&row.contact),
                        blank(&row.terms.email),
                        blank(&row.terms.payment),
                    ],
                    widths,
                    7,
                    false,
                ));
            let mut actions = if width >= 840. {
                rune::row().center_y()
            } else {
                rune::col()
            };
            actions = actions.gap(6.).child(
                caption(status)
                    .font(rune::TextStyle::new(12., 500.))
                    .px(9.)
                    .py(3.)
                    .radius(16.)
                    .border(
                        1.,
                        if inactive {
                            p.border
                        } else {
                            p.stock_healthy.alpha(0.3)
                        },
                    )
                    .fill(if inactive {
                        p.muted
                    } else {
                        p.stock_healthy.alpha(0.15)
                    }),
            );
            let supplier = row.id.clone();
            let name = row.name.clone();
            let history = action(
                p,
                &format!("history-{supplier}"),
                &format!("History for {name}"),
                move |s, tx| {
                    s.shell.inventory.history = Some((supplier.clone(), name.clone()));
                    s.shell.inventory.selected = None;
                    tx.focus_when_shown("back-suppliers", true);
                },
            );
            if inactive {
                actions = actions
                    .child(action(
                        p,
                        &format!("resume-{}", row.id),
                        &format!("Reactivate supplier {}", row.name),
                        move |s, tx| {
                            let Page::Open(session, ..) = &s.page else {
                                return;
                            };
                            if session.reactivate_supplier(id, &row.id).is_ok() {
                                s.close_record(tx);
                                s.feedback("Supplier reactivated.", tx)
                            } else {
                                s.feedback("Unable to reactivate supplier.", tx)
                            }
                        },
                    ))
                    .child(history);
                table = table.child(line.child(actions));
                continue;
            }
            let key = row.id.clone();
            let record_name = row.name.clone();
            actions = actions
                .child(action(
                    p,
                    &format!("edit-{key}"),
                    &format!("Edit {}", row.name),
                    move |s, tx| {
                        s.new_record(tx);
                        s.shell.inventory.opener = format!("edit-{}", row.id);
                        let f = s.inventory_form();
                        f.id = row.id.clone();
                        let t = &row.terms;
                        let number = |n: Option<i64>| n.map(|v| v.to_string()).unwrap_or_default();
                        f.fields = [
                            &row.name,
                            &row.contact,
                            &t.phone,
                            &t.email,
                            &t.address,
                            &t.notes,
                            &number(t.lead_days),
                            &t.payment,
                            &show_minimum(t.minimum_milliunits),
                        ]
                        .into_iter()
                        .map(|v| TextEdit::new(v))
                        .collect();
                    },
                ))
                .child(action(
                    p,
                    &format!("stop-{key}"),
                    &format!("Deactivate supplier {record_name}"),
                    move |s, tx| {
                        let Page::Open(session, ..) = &s.page else {
                            return;
                        };
                        if session.deactivate_supplier(id, &key).is_ok() {
                            s.close_record(tx);
                            s.feedback("Supplier deactivated.", tx)
                        } else {
                            s.feedback("Unable to deactivate supplier.", tx)
                        }
                    },
                ))
                .child(history);
            table = table.child(line.child(actions));
        }
        el = el.child(table);
    } else {
        let mut toolbar = tools::toolbar(toolbar, state, p, id, width);
        let sort = button(
            p,
            "sort",
            if state.reverse {
                "Name Z–A"
            } else {
                "Name A–Z"
            },
            |s, tx| {
                s.shell.inventory.sort_from = sort_pose(s);
                s.shell.inventory.reverse ^= true;
                s.shell.inventory.offset = 0;
                s.effect("sort", tx);
            },
        )
        .w(158.);
        let sort = if s.progress("sort").is_some() {
            sort.child(super::gestures::sort_arrow(sort_pose(s), p.foreground).inert().absolute(127., 8.))
        } else { sort };
        toolbar = toolbar.child(if width >= 1170. && !state.tools.selected() {
            sort.absolute(992., 88.)
        } else {
            sort
        });
        for (n, (label, x, w)) in [
            ("All Groups / Categories", 252., 176.),
            ("All Brands", 440., 160.),
            ("All Suppliers", 612., 196.),
        ]
        .into_iter()
        .enumerate()
        {
            let choice = &state.facets[n].1;
            let heading = if choice.is_empty() {
                label
            } else {
                choice.as_str()
            };
            let trigger = super::control(p, &format!("facet-{n}"), heading, move |s, tx| {
                toggle_facet(s, n, tx);
            })
            .w(w)
            .min_h(36.)
            .radius(10.)
            .center()
            .fill(p.card)
            .border(1., p.input)
            .hover(p.muted)
            .child(
                rune::row()
                    .center_y()
                    .child(
                        caption(heading.to_owned())
                            .font(rune::TextStyle::new(12., 500.))
                            .w(w - 34.)
                            .wrap(),
                    )
                    .child(super::gestures::chevron(facet_pose(s, n), 14., p.muted_foreground)),
            );
            toolbar = toolbar.child(if width >= 1170. && !state.tools.selected() {
                trigger.absolute(x, 88.)
            } else {
                trigger.w_full()
            });
        }
        state.empty_shelf.set(false);
        el = tools::feedback(el.child(toolbar), state, s, p);
        if let Some(n) = state.facet_menu.or(state.closing_facet.filter(|_| s.progress("collapse").is_some())) {
            let mut choices = session.catalog_choices(id, n).unwrap_or_default();
            choices.insert(0, (String::new(), String::new()));
            let h = (choices.len() as f32 * 42. + 12.).min(224.);
            let mut list = rune::col()
                .w_full()
                .padding(6.)
                .gap(4.)
                .h(h)
                .scroll(rune::ScrollSpec::default())
                .radius(12.)
                .fill(p.card);
            for (j, (key, name)) in choices.into_iter().enumerate() {
                let title = if j == 0 {
                    "All".to_owned()
                } else {
                    name.clone()
                };
                list = list.child(button(
                    p,
                    &format!("facet-option-{j}"),
                    &title,
                    move |s, tx| {
                        let state = &mut s.shell.inventory;
                        state.facets[n] = (key.clone(), name.clone());
                        state.offset = 0;
                        toggle_facet(s, n, tx);
                    },
                ));
            }
            let k = facet_pose(s, n);
            if state.facet_menu.is_none() { list = list.inert(); }
            el = el.child(rune::col().w_full().h(h).clip_rounded(0.)
                .child(list.opacity(k).absolute(0., -4. * (1. - k))));
        }
        if super::replay_outcome("catalog").as_deref() == Some("failed") {
            return el.child(caption("Cannot load items."));
        }
        let Ok(rows) = session.catalog_with_units(
            id,
            &state.search.text,
            filter,
            state.reverse,
            state.offset,
            None,
            state.facets.each_ref().map(|(key, _)| key.as_str()),
        ) else {
            return el.child(caption("Cannot load items."));
        };
        more = rows.len() > 10;
        let inline = width >= 1090.;
        let data = if inline {
            width - 174.
        } else {
            (width - 2.).min(790.)
        };
        let labels = [
            "Item Name",
            "Model Number",
            "Brand / Preset",
            "Stock Qty",
            "Rate / Price (₹)",
            "HSN Code",
        ];
        let shares = [0.26, 0.15, 0.20, 0.15, 0.14, 0.10];
        let mut table = super::glass::card(rune::col().w(width).py(6.), p).radius(12.);
        if inline {
            table = table.child(
                rune::row()
                    .center_y()
                    .fill(p.muted.alpha(0.5))
                    .w_full()
                    .child(super::table_row(
                        p,
                        data,
                        labels,
                        labels.map(String::from),
                        shares,
                        4,
                        true,
                    ))
                    .child(caption("Actions")),
            );
        }
        if rows.is_empty() {
            let mut empty = rune::row().center_y().gap(10.).padding(16.);
            if state.filter == 0 && state.offset == 0 && state.search.text.is_empty()
                && state.facets.iter().all(|(key, _)| key.is_empty())
                && matches!(session.catalog_counts(id), Ok((0, _)))
            {
                state.empty_shelf.set(true);
                let t = s.progress("empty-box").or_else(|| {
                    s.progress("catalog").filter(|_| state.entering).map(|t| t * 440. / 300.)
                });
                empty = empty.child(super::gestures::open_box(t.unwrap_or(1.), p.primary));
            }
            table = table.child(empty.child(caption("No products found.")));
        }
        if !rows.is_empty() && let Some(parcel) = s.outcome("shelf", p.primary) {
            table = table.child(parcel.absolute(16., 44.).inert());
        }
        for (item, units) in rows.into_iter().take(10) {
            let status = if item.kind != "Tracked" {
                item.kind.clone()
            } else {
                let label = if units < 0 {
                    "Negative"
                } else if units == 0 {
                    "Out of stock"
                } else if units <= item.point.unwrap_or(0) {
                    "Low stock"
                } else {
                    "In stock"
                };
                format!("{units}  ·  {label}")
            };
            let details = if item.needs { " · Needs Details" } else { "" };
            let values = [
                format!("{}\n{}{details}", item.name, item.sku),
                item.model.clone(),
                format!(
                    "{}\n{}",
                    item.brand,
                    if item.preset.is_empty() {
                        &item.category
                    } else {
                        &item.preset
                    }
                ),
                status,
                format!("₹{}", billing::reports::money(item.price)),
                item.code.clone(),
            ];
            let line = if inline {
                rune::row().center_y()
            } else {
                rune::col()
            };
            let line = line
                .w_full()
                .hover(p.muted.alpha(0.4))
                .child(super::table_row(p, data, labels, values, shares, 4, false));
            let mut actions = tools::actions(rune::row().gap(6.), state, p, &item, inactive);
            if !inactive {
                let key = item.id.clone();
                let name = item.name.clone();
                actions = actions
                    .child(action(
                        p,
                        &format!("edit-{key}"),
                        &format!("Edit {name}"),
                        move |s, tx| {
                            let Page::Open(session, ..) = &s.page else {
                                return;
                            };
                            let mut form = Form::new(&item);
                            if !form.select(session, id, &item.preset) {
                                return s.feedback("Enable the preset before editing.", tx);
                            }
                            s.shell.inventory.opener = format!("edit-{}", item.id);
                            s.shell.inventory.form = Some(form);
                            tx.focus_when_shown("record-0", true);
                        },
                    ))
                    .child(action(
                        p,
                        &format!("archive-{key}"),
                        &format!("Archive item {name}"),
                        move |s, tx| {
                            let Page::Open(session, ..) = &s.page else {
                                return;
                            };
                            if session.archive_item(id, &key).is_ok() {
                                let last = matches!(session.catalog_counts(id), Ok((0, _)));
                                s.close_record(tx);
                                if last {
                                    s.animate("empty-box", tx);
                                }
                                s.feedback("Item archived.", tx)
                            } else {
                                s.feedback("Unable to archive item.", tx)
                            }
                        },
                    ));
            }
            table = table
                .child(rune::col().h(1.).w_full().fill(p.border))
                .child(line.child(actions));
        }
        el = el.child(table);
    }
    el = el.child(caption(format!("Page {}", state.offset / 10 + 1)));
    if state.offset > 0 {
        el = el.child(button(p, "previous", "Previous page", |s, _| {
            s.shell.inventory.offset -= 10
        }))
    }
    if more {
        el = el.child(button(p, "next", "Next page", |s, _| {
            s.shell.inventory.offset += 10
        }))
    }
    el
}

fn editor(
    s: &Startup,
    mut el: El,
    f: &Form,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    suppliers: bool,
    paired: bool,
    catalog: bool,
) -> El {
    if !f.picker.is_empty() {
        let picker = f.picker;
        let presets = catalog && picker == "preset";
        if !presets {
            el = el
                .child(button(p, "back-editor", "Back to item", |s, _| {
                    s.shell.inventory.picking = false;
                    s.inventory_form().picker = ""
                }))
                .child(caption(format!("Search {picker}")));
        }
        el = el.child(
            inventory_field(p, &f.query, format!("Search {picker}"))
                .key("choice-search")
                .border(1., p.input)
                .radius(10.)
                .h(44.)
                .py(12.)
                .placeholder(
                    if presets {
                        "Search presets, e.g. fridge, tv, fan…"
                    } else {
                        "Search…"
                    },
                    p.muted_foreground,
                )
                .w_full()
                .on_edit(|s: &mut Startup| &mut s.inventory_form().query),
        );
        let query = f.query.text.to_lowercase();
        let mut choices = match picker {
            "supplier" => session.suppliers(id, &query, false, 0).map(|rows| {
                rows.into_iter()
                    .map(|r| (r.id, format!("{} · {}", r.name, r.contact)))
                    .collect()
            }),
            "preset" => session.item_presets(id),
            _ => Ok(code_choices(&query, f.kind == "Service")),
        }
        .unwrap_or_default();
        if picker == "preset" {
            choices.retain(|(key, name)| {
                name.to_lowercase().contains(query.trim())
                    || Session::preset_group(key)
                        .to_lowercase()
                        .contains(query.trim())
                    || key == "television" && matches!(query.trim(), "tv" | "led tv" | "smart tv")
                    || key == "refrigerator" && query.trim() == "fridge"
            });
        }
        if presets {
            el = el.child(
                caption("ENABLED FOR YOUR STORE")
                    .font(rune::TextStyle::new(12., 600.).tracking(0.4))
                    .color(p.muted_foreground),
            );
        } else {
            choices.insert(0, (String::new(), format!("Clear {picker}")));
        }
        for (key, name) in choices
            .into_iter()
            .take(if presets { usize::MAX } else { 12 })
        {
            let group = Session::preset_group(&key);
            let select = super::control(p, &format!("choice-{key}"), &name, move |s, tx| {
                let Page::Open(session, ..) = &s.page else {
                    return;
                };
                let initial = s.shell.inventory.picking;
                let Some(form) = s.shell.inventory.form.as_mut() else {
                    return;
                };
                match picker {
                    "supplier" => form.supplier = key.clone(),
                    "preset" => {
                        if initial && key == "television" {
                            // Apply the web defaults only to the untouched picker draft.
                            for (index, value) in [(9, "18"), (11, "1"), (12, "Nos"), (15, "2")] {
                                form.fields[index] = TextEdit::new(value);
                            }
                        }
                        if !form.select(session, id, &key) {
                            return s.feedback("Cannot load preset.", tx);
                        }
                    }
                    _ => form.fields[10] = TextEdit::new(&key),
                }
                form.picker = "";
                if s.shell.inventory.picking {
                    s.shell.inventory.picking = false;
                    tx.focus_when_shown("record-0", true);
                } else {
                    tx.focus_when_shown(format!("choose-{picker}"), true);
                }
                tx.scroll_to("drawer-body", 0., 0.);
            });
            let mut choice = select
                .w_full()
                .px(12.)
                .py(10.)
                .gap(2.)
                .radius(10.)
                .border(1., p.border)
                .fill(p.card)
                .hover(p.muted)
                .child(
                    caption(name)
                        .font(rune::TextStyle::new(14., 500.).lh(20.))
                        .wrap(),
                );
            if presets {
                choice = choice
                    .child(
                        caption("›")
                            .color(p.muted_foreground)
                            .absolute(if paired { 424. } else { 192. }, 18.),
                    )
                    .child(
                        caption(group)
                            .font(rune::TextStyle::new(11., 400.))
                            .color(p.muted_foreground)
                            .wrap(),
                    );
            }
            el = el.child(choice);
        }
        if presets {
            el = el.child(button(
                p,
                "back-editor",
                "Continue without a preset",
                |s, tx| {
                    s.shell.inventory.picking = false;
                    let form = s.inventory_form();
                    form.picker = "";
                    form.preset.clear();
                    form.specs.clear();
                    form.template = None;
                    tx.focus_when_shown("record-0", true);
                    tx.scroll_to("drawer-body", 0., 0.);
                },
            ));
        }
        return el;
    }
    if catalog && f.preset == "television" && f.id.is_empty() {
        return drawer::television(s, el, f, p, session, id, paired);
    }
    let paired = (suppliers || catalog) && !f.inline_supplier && paired;
    let mut pair = rune::row().gap(12.);
    let labels: &[&str] = if suppliers { &SUPPLIER_FIELDS } else { &LABELS };
    for (n, &label) in labels.iter().enumerate() {
        if n == 11 && (f.kind != "Tracked" || !f.id.is_empty()) {
            continue;
        }
        if !suppliers && catalog {
            let heading = match n {
                0 if f.preset == "television" => "Television",
                0 => "Item Details",
                7 => "Pricing & Tax",
                12 => "Advanced Settings",
                14 => "Reorder & Supplier Details",
                _ => "",
            };
            if !heading.is_empty() {
                el = el.child(
                    caption(heading.to_uppercase())
                        .font(rune::TextStyle::new(12., 600.).tracking(0.35))
                        .color(p.primary)
                        .py(6.),
                );
            }
        }
        if n == 5 && f.template.as_ref().is_some_and(|t| !t.model) && f.fields[5].text.is_empty() {
            continue;
        }
        let label = if n == 10 && f.kind == "Service" {
            "SAC"
        } else {
            label
        };
        let mut field = rune::col()
            .gap(6.)
            .child(caption(label).font(rune::TextStyle::new(12., 500.)).wrap());
        let mut border = p.input;
        if suppliers {
            let invalid = match n {
                6 if optional_count(&f.fields[n].text).is_none() => {
                    Some("Enter zero or more whole days, or leave blank.")
                }
                8 if minimum_order(&f.fields[n].text).is_none() => Some(
                    "Use a nonnegative quantity with up to three decimal places, or leave blank.",
                ),
                _ => None,
            };
            if let Some(message) = invalid {
                border = p.destructive;
                if s.shell.invalid_record == n && let Some(t) = s.progress("invalid") {
                    let pulse = (t / 0.375).min((1. - t) / 0.625);
                    border = border.mix(p.foreground, 0.35 * pulse);
                }
                field = field.child(caption(message).wrap().role("status").label(message));
            }
        }
        let unavailable = n == 5 && f.preset == "television" && f.no_model;
        field = field.child(
            inventory_field(p, &f.fields[n], label.into())
                .disabled(unavailable)
                .border(1., border)
                .radius(12.)
                .w_full()
                .key(format!("record-{n}"))
                .on_edit(move |s: &mut Startup| &mut s.inventory_form().fields[n]),
        );
        if paired && ((suppliers && n < 8) || (catalog && matches!(n, 1..=4 | 7..=10 | 12..=17))) {
            pair = pair.child(field.w(246.));
            let end_pair = if suppliers {
                n % 2 == 1
            } else {
                matches!(n, 2 | 4 | 8 | 10 | 13 | 15 | 17)
            };
            if end_pair {
                el = el.child(pair);
                pair = rune::row().gap(12.);
            }
        } else {
            el = el.child(field.w_full());
        }
        if n == 0 && !suppliers {
            if f.id.is_empty() {
                el = el.child(button(p, "kind", &format!("Type: {}", f.kind), |s, _| {
                    let f = s.inventory_form();
                    f.kind = match f.kind.as_str() {
                        "Tracked" => "Untracked",
                        "Untracked" => "Service",
                        _ => "Tracked",
                    }
                    .into();
                    f.fields[11] = TextEdit::new("0");
                    f.fields[10] = TextEdit::new("");
                }));
            } else if f.kind != "Tracked" {
                el = el.child(caption(f.kind.clone()));
            } else {
                el = el.child(caption(format!(
                    "{} · Opening units: {}",
                    f.kind,
                    f.fields[11].text.as_str()
                )));
            }
        }
    }
    if !suppliers {
        for (picker, label) in [
            ("code", "Look up HSN / SAC".to_string()),
            (
                "supplier",
                format!(
                    "Supplier: {}",
                    session
                        .inventory_supplier_name(id, &f.supplier)
                        .unwrap_or_default()
                ),
            ),
            (
                "preset",
                format!(
                    "Preset: {}",
                    session
                        .item_presets(id)
                        .unwrap_or_default()
                        .into_iter()
                        .find(|r| r.0 == f.preset)
                        .map_or_else(|| "None".to_owned(), |r| r.1)
                ),
            ),
        ] {
            el = el.child(button(
                p,
                &format!("choose-{picker}"),
                &label,
                move |s, tx| {
                    let form = s.inventory_form();
                    form.picker = picker;
                    form.query = TextEdit::new("");
                    tx.focus_when_shown("choice-search", true);
                },
            ));
        }
        for (n, (name, required, v)) in f.specs.iter().enumerate() {
            let attr = f
                .template
                .as_ref()
                .and_then(|t| t.fields.iter().find(|a| &a.key == name));
            if let Some(a) = attr
                && matches!(a.kind, 2 | 3)
            {
                let mut choices = vec![""];
                choices.extend(if a.kind == 2 {
                    a.detail.split(',').map(str::trim).collect::<Vec<_>>()
                } else {
                    vec!["Yes", "No"]
                });
                let selected = if v.text.is_empty() {
                    "Choose…"
                } else {
                    v.text.as_str()
                };
                el = el.child(button(
                    p,
                    &format!("attribute-{n}"),
                    &format!("{} · {selected}", a.label),
                    move |s, tx| {
                        let f = s.inventory_form();
                        f.attribute_menu = if f.attribute_menu == Some(n) {
                            None
                        } else {
                            Some(n)
                        };
                        if f.attribute_menu.is_some() {
                            tx.focus_when_shown(format!("attribute-{n}-0"), true);
                        }
                    },
                ));
                if f.attribute_menu == Some(n) {
                    let mut list = rune::col()
                        .h((choices.len() as f32 * 42.).min(180.))
                        .scroll(rune::ScrollSpec::default());
                    for (i, option) in choices.into_iter().enumerate() {
                        let value = option.to_owned();
                        list = list.child(button(
                            p,
                            &format!("attribute-{n}-{i}"),
                            if i == 0 { "Clear selection" } else { option },
                            move |s, tx| {
                                let f = s.inventory_form();
                                f.specs[n].2 = TextEdit::new(&value);
                                f.attribute_menu = None;
                                tx.focus_when_shown(format!("attribute-{n}"), true);
                            },
                        ));
                    }
                    el = el.child(list);
                }
                continue;
            }
            let label = if let Some(attr) = attr {
                match attr.kind {
                    1 => format!("{} (number) {}", attr.label, attr.detail),
                    2 => format!("{} · {}", attr.label, attr.detail),
                    3 => format!("{} · Yes / No", attr.label),
                    _ => attr.label.clone(),
                }
            } else if *required {
                format!("{name} (required)")
            } else {
                name.clone()
            };
            el = el.child(caption(label.clone())).child(
                inventory_field(p, v, label)
                    .key(format!("attribute-{n}"))
                    .w_full()
                    .on_edit(move |s: &mut Startup| &mut s.inventory_form().specs[n].2),
            );
        }
        el = el.child(button(
            p,
            "needs",
            if f.needs {
                "Needs Details: Yes"
            } else {
                "Needs Details: No"
            },
            |s, _| s.inventory_form().needs ^= true,
        ));
    }
    if suppliers && !f.inline_supplier {
        el = el.child(
            button(
                p,
                "supplier-active",
                if f.supplier_active {
                    "Supplier status: Active"
                } else {
                    "Supplier status: Inactive"
                },
                |s, _| s.inventory_form().supplier_active ^= true,
            )
            .radius(12.)
            .border(1., p.border)
            .fill(if f.supplier_active {
                p.stock_healthy.alpha(0.12)
            } else {
                p.muted
            }),
        );
    }
    if catalog || (suppliers && !f.inline_supplier) {
        return el;
    }
    el.child(button(p, "save", "Save", Startup::save_record))
        .child(button(p, "cancel", "Cancel", Startup::close_record))
}

// Web 2533a26 public/hsn/*.json, pack hsn-051108e31063. Union by code,
// followed by description and optional search aliases. Never infer GST.
fn code_choices(query: &str, service: bool) -> Vec<(String, String)> {
    let query = query.trim();
    include_str!("../../../../assets/item-codes.tsv")
        .lines()
        .filter(|line| line.starts_with("99") == service)
        .filter(|line| {
            if query.bytes().all(|b| b.is_ascii_digit()) {
                line.starts_with(query)
            } else {
                line.to_lowercase().contains(query)
            }
        })
        .take(11)
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let code = fields.next()?;
            let description = fields.next()?;
            Some((
                code.to_owned(),
                format!(
                    "{code} · {}",
                    description.chars().take(64).collect::<String>()
                ),
            ))
        })
        .collect()
}

#[test]
fn offline_lookup_separates_services_and_preserves_zeroes() {
    assert!(
        code_choices("chai", false)
            .iter()
            .any(|(code, _)| code == "0902")
    );
    assert_eq!(code_choices("9987", true)[0].0, "9987");
    assert!(code_choices("9987", false).is_empty());
}

fn supplier_detail(
    mut el: El,
    s: &Startup,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    key: &str,
    name: &str,
) -> El {
    let focus = format!("history-{key}");
    el = el
        .child(button(
            p,
            "back-suppliers",
            "Back to suppliers",
            move |s, tx| {
                s.shell.inventory.history = None;
                tx.focus_when_shown(focus.clone(), true);
            },
        ))
        .child(caption(format!("Supplier · {name}")).wrap());
    let Ok(h) = session.supplier_history(id, key) else {
        return el.child(caption("Cannot load supplier history."));
    };
    el = el.child(caption(format!("Purchases ₹{}", decimal(h.total))));
    let mut records = Vec::new();
    for (item, title) in h.items {
        let detail = session
            .catalog_item(id, &item)
            .map(|i| {
                format!(
                    "{} · SKU {} · {} · Cost ₹{}",
                    i.kind,
                    i.sku,
                    i.model,
                    decimal(i.cost)
                )
            })
            .unwrap_or_else(|_| format!("Archived item · {item}"));
        records.push((format!("Item · {title}"), detail));
    }
    for o in h.orders {
        let mut details = vec![format!(
            "{} · Expected {}",
            o.party,
            if o.due.is_empty() { "—" } else { &o.due }
        )];
        for l in o.lines {
            details.push(format!(
                "{} · {} × ₹{} · Received {}",
                l.name,
                l.qty,
                decimal(l.cost),
                l.received
            ));
        }
        records.push((format!("{} · {}", o.number, o.status), details.join(" · ")));
    }
    for delivery in h.deliveries {
        records.push((
            format!(
                "Delivery {} · {} · ₹{}",
                delivery.voucher,
                delivery.day,
                decimal(delivery.amount)
            ),
            delivery
                .lines
                .iter()
                .map(|l| format!("{} · {} × ₹{}", l.name, l.qty, decimal(l.cost)))
                .collect::<Vec<_>>()
                .join(" · "),
        ));
    }
    if h.unassigned > 0 {
        el = el.child(
            caption(format!(
                "{} imported purchases without a verified supplier · see Daybook",
                h.unassigned
            ))
            .wrap(),
        );
    }
    for v in h.imports {
        records.push((
            format!(
                "Imported · Read only · {} · {} · ₹{}",
                v.number,
                v.date,
                decimal(v.amount)
            ),
            v.note,
        ));
    }
    if records.is_empty() {
        return el.child(caption("No linked items or purchases."));
    }
    for (n, (label, detail)) in records.into_iter().enumerate() {
        let selected = s.shell.inventory.selected == Some(n);
        el = el.child(button(p, &format!("linked-{n}"), &label, move |s, tx| {
            s.shell.inventory.selected = (!selected).then_some(n);
            tx.focus_when_shown(format!("linked-{n}"), true);
        }));
        if selected {
            el = el.child(caption(detail).wrap());
        }
    }
    el
}

impl State {
    pub(super) fn open_search_result(&mut self, item: Item, tx: &mut Tx) {
        self.opener = "inventory-search".into();
        self.product = Some(item);
        tx.focus_when_shown("overview-tab", true);
    }
}
