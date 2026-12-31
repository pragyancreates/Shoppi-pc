use rune::{AppSpec, Cx, El, Key, ScrollSpec, TextEdit, Tx, col, row, text, text_input};
mod theme;

const BUYERS: [&str; 2] = ["Test Buyer · Zone A", "Test Buyer · Zone B"];
const LINES: usize = 200;

struct Bill {
    search: TextEdit,
    choice: usize,
    buyer: Option<&'static str>,
    quantities: Vec<TextEdit>,
    item: Option<usize>,
    note: TextEdit,
    detail: TextEdit,
    complete: bool,
}

impl Bill {
    fn new() -> Self {
        Self {
            search: TextEdit::new(""),
            choice: 0,
            buyer: None,
            quantities: (0..LINES).map(|_| TextEdit::new("")).collect(),
            item: None,
            note: TextEdit::new(""),
            detail: TextEdit::new(""),
            complete: false,
        }
    }

    fn matches(&self) -> Vec<&'static str> {
        let query = self.search.text.to_lowercase();
        BUYERS.into_iter().filter(|name| name.to_lowercase().contains(&query)).collect()
    }
}

fn caption(value: impl Into<String>) -> El {
    text(value.into()).font(theme::BODY)
}

fn field(p: &theme::Palette, edit: &TextEdit, label: String) -> El {
    text_input(edit, theme::BODY).single_line().label(label)
        .h(36.0).px(12.0).py(8.0).radius(theme::RADIUS - 2.0)
        .fill(p.card).color(p.foreground).border(1.0, p.input)
        .focus_ring(startup::speed::field_ring(), 2.0, p.ring)
}

fn amount(edit: &TextEdit) -> Option<u64> {
    match edit.text.as_str() {
        "" => Some(0),
        value => value.parse::<u32>().ok().filter(|&n| n > 0).map(|n| u64::from(n) * 118),
    }
}

fn line(p: &theme::Palette, index: usize, edit: &TextEdit) -> El {
    let number = index + 1;
    let quantity = field(p, edit, format!("Quantity for line {number}"))
        .key(format!("qty-{index}")).w(110.0)
        .on_edit(move |s: &mut Bill| &mut s.quantities[index])
        .on_input_change(|s: &mut Bill, _| s.complete = false)
        .on_input_key(move |_: &mut Bill, ev, tx| {
            let next = match ev.key {
                Key::PageDown => (index + 20).min(LINES - 1),
                Key::PageUp => index.saturating_sub(20),
                Key::Function(8) => {
                    tx.focus("note", true);
                    return true;
                }
                _ => return false,
            };
            tx.scroll_into_view(format!("qty-{next}"));
            tx.focus(format!("qty-{next}"), true);
            true
        })
        .on_submit(move |s: &mut Bill, tx| {
            s.item = Some(index);
            s.detail = TextEdit::new("Test Pack");
            tx.focus_when_shown("item-name", true);
        });
    let subtotal = amount(edit).map_or("Invalid quantity".into(), |v| format!("₹{v}"));
    row().h(44.0).w_full().gap(16.0).px(8.0).center_y()
        .fill(if index.is_multiple_of(2) { p.card } else { p.muted })
        .child(text(format!("{number}")).font(theme::FIGURE).w(48.0))
        .child(caption("Test Pack").w(180.0))
        .child(text("₹118").font(theme::FIGURE).w(100.0))
        .child(quantity)
        .child(text(format!("Line {number} · {subtotal}")).font(theme::FIGURE))
}

fn view(s: &Bill, cx: &mut Cx<Bill>) -> El {
    let dark = match std::env::var("SHOPPI_BILLING_THEME").as_deref() {
        Ok("dark") => true,
        Ok("light") => false,
        _ => cx.env().system_dark,
    };
    let p = theme::apply(cx, dark);
    let matches = s.matches();
    let search = field(p, &s.search, "Find buyer".into()).key("buyer").w(300.0)
        .on_edit(|s: &mut Bill| &mut s.search)
        .on_input_change(|s: &mut Bill, _| {
            s.choice = 0;
            s.buyer = None;
            s.complete = false;
        })
        .on_input_key(|s: &mut Bill, ev, _| {
            match ev.key {
                Key::Down => s.choice = (s.choice + 1).min(s.matches().len().saturating_sub(1)),
                Key::Up => s.choice = s.choice.saturating_sub(1),
                _ => return false,
            }
            true
        })
        .on_submit(|s: &mut Bill, tx: &mut Tx| {
            s.buyer = s.matches().get(s.choice).copied();
            if s.buyer.is_some() {
                tx.focus("qty-0", true);
            }
        });
    let buyer = match s.buyer {
        Some(name) => format!("Buyer: {name}"),
        None => format!("↑ ↓  {}  ·  Enter to select", matches.get(s.choice).unwrap_or(&"No match")),
    };
    let total: Option<u64> = s.quantities.iter().map(amount).sum();
    let status = match total {
        None => "Check quantities".into(),
        Some(0) => "Enter a quantity".into(),
        Some(_) if s.buyer.is_none() => "Select a buyer".into(),
        Some(value) if s.complete => format!("Draft ready · ₹{value}"),
        Some(value) => format!("Total · ₹{value}"),
    };
    let grid = col().key("lines").w_full().grow(1.0).min_h(0.0)
        .scroll(ScrollSpec::default())
        .children(s.quantities.iter().enumerate().map(|(i, edit)| line(p, i, edit)));
    let note = field(p, &s.note, "Payment note".into()).key("note").w(270.0)
        .on_edit(|s: &mut Bill| &mut s.note)
        .on_input_change(|s: &mut Bill, _| s.complete = false)
        .on_submit(|s: &mut Bill, _| s.complete = true);
    col()
        .w_full()
        .h_full()
        .padding(20.0).gap(10.0)
        .fill(p.background)
        .child(text("Shoppi").font(theme::TITLE))
        .child(row().gap(12.0).center_y().child(caption("Buyer"))
            .child(rune::icon(&theme::SEARCH, 16.0).color(p.muted_foreground))
            .child(search).child(caption(buyer)))
        .child(caption("Quantity · PgUp/PgDn moves 20 lines · Enter opens item · F8 goes to payment note"))
        .child(grid)
        .child(row().center_y().gap(16.0).child(caption("Payment note")).child(note)
            .child(caption("Enter to finish draft"))
            .child(row().radius(theme::RADIUS).px(12.0).py(4.0).fill(p.primary)
                .child(text(status).font(theme::FIGURE).color(p.primary_foreground))))
        .child(caption(format!("Note: {}", s.note.text)))
        .children(s.item.map(|index| {
            let title = format!("Item details · Line {}", index + 1);
            col().key("item").absolute(100.0, 100.0).size(420.0, 210.0)
                .fill(p.popover).radius(theme::RADIUS).border(1.0, p.border).padding(24.0).gap(16.0)
                .modal(true, |s: &mut Bill| s.item = None).label(title.clone())
                .child(caption(title))
                .child(field(p, &s.detail, "Item name".into()).key("item-name").w_full()
                    .on_edit(|s: &mut Bill| &mut s.detail))
                .child(caption("Escape to discard item changes"))
        }))
}

pub(super) fn run() {
    workstation::arm();
    if std::env::var_os("SHOPPI_SYNTHETIC_BILLING").as_deref() == Some(std::ffi::OsStr::new("1")) {
        let mut spec = AppSpec::new("Shoppi", (900.0, 600.0), Bill::new, view);
        theme::fonts(&mut spec);
        rune::run(spec);
    } else {
        startup::run();
    }
}

mod startup;
mod workstation;

#[test]
fn desktop_background_matches_the_web_reference() {
    for (dark, lightness, chroma) in [(false, 0.978, 0.004), (true, 0.145, 0.011)] {
        let background = theme::palette(dark).background;
        assert_eq!(background, rune::oklch(lightness, chroma, 160.0));
    }
}

#[test]
fn cashier_fields_have_accessible_names() {
    let mut rt = rune::Runtime::new(Bill::new(), view, (900.0, 600.0), rune::Env::new(false, 1.0));
    rt.frame(0.1);
    let tree = rt.accessibility_tree();
    for label in ["Find buyer", "Quantity for line 1", "Payment note"] {
        assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some(label)), "{label}");
    }
}
