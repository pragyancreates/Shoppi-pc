use super::{El, Panel, Session, Startup, Tx, button, caption, control, resolve, theme};

const STEPS: &[(&str, &str, &str)] = &[
    ("Welcome to Shoppi!", "Explore your local books. Choose Next to continue or Esc to return to Help.", "/app/dashboard"),
    ("Navigation", "Use the sidebar to switch pages. Outside text fields, press G then B for Daybook or Ctrl+K to search.", "/app/daybook"),
    ("Stock health", "The catalog groups items by SKU. Check the reorder point to distinguish healthy stock from low stock.", "/app/catalog"),
    ("Needs attention", "Review low stock and pending orders together before reordering. Live dashboard alerts are pending on desktop.", "/app/purchase-orders"),
    ("You're all set!", "Finish to return to Help. To explore a destination now, choose Open below.", "/app/dashboard"),
];

fn move_to(s: &mut Startup, tx: &mut Tx, index: usize) {
    if let Some((panel, _)) = &mut s.shell.panel {
        *panel = Panel::Tour(index);
        tx.focus_when_shown("tour-next", true);
    }
}

pub(super) fn tour(mut dialog: El, index: usize, session: &Session, company: u64,
                   p: &theme::Palette, width: f32) -> El {
    let (title, description, path) = STEPS[index];
    let last = index + 1 == STEPS.len();
    dialog = dialog.label("Guided tour")
        .child(caption(format!("Step {} of {}", index + 1, STEPS.len())).role("status"))
        .child(rune::text(title).font(theme::TITLE).w(width).wrap())
        .child(caption(description).w(width).wrap())
        .child(button(p, "tour-next", if last { "Finish" } else { "Next" }, move |s, tx| {
            if last { s.dismiss(tx); s.effect(0, "tour-finished", tx); } else { move_to(s, tx, index + 1); }
        }).w(width));
    if index > 0 {
        dialog = dialog.child(button(p, "tour-back", "Back", move |s, tx| {
            move_to(s, tx, index - 1);
        }).w(width));
    }
    let settings = (index == 1).then_some("/app/settings");
    for path in [Some(path), settings].into_iter().flatten() {
        let Some(route) = resolve(session, company, path) else { continue };
        dialog = dialog.child(button(p, &format!("tour-{}", route.slug), &format!("Open {}", route.label), move |s, tx| {
            s.navigate(path, tx);
        }).w(width));
    }
    dialog
}

const FAQ: &[(&str, &str, &str)] = &[
    ("Getting Started", "What is Shoppi?", "Shoppi keeps billing, inventory and accounts for each company in separate local books."),
    ("Getting Started", "How do I enter demo mode?", "Try Demo is web-only. On desktop, open a separate test company with sample records."),
    ("Getting Started", "How do I navigate the app?", "Use the sidebar or press Ctrl+K outside a text field. Type a page name and press Enter. Press N then V to open the invoice draft."),
    ("Getting Started", "Can I reset demo data?", "Desktop has no demo reset. Create a new test company to start fresh."),
    ("Getting Started", "What roles are available?", "Admin manages users, Settings and Tally imports. Inventor can work with inventory, invoices, parties and Daybook."),
    ("Inventory Management", "How do I add a new item?", "Outside a text field, press N then I for New Item. Enter the name, SKU, category and stock."),
    ("Inventory Management", "What do the stock status colors mean?", "Green means above the reorder point, amber means low stock and red means out of stock."),
    ("Inventory Management", "How do I log a stock movement?", "Save an invoice, receive an order or adjust stock in Stock Catalog. Open the item's history to review movements."),
    ("Inventory Management", "What is a reorder point?", "Stock at or below this threshold triggers a low-stock alert."),
    ("Inventory Management", "How do I bulk update items?", "Select items in the web Catalog to change category, archive or delete them together. Bulk edits are pending on desktop."),
    ("Purchase Orders", "How do I create a purchase order?", "Press N then P for a new purchase order. Select the supplier and add items, quantities and costs."),
    ("Purchase Orders", "What are PO statuses?", "Draft, Submitted, Partially Received, Fully Received or Cancelled. A draft has not been sent."),
    ("Purchase Orders", "How do I receive a shipment?", "On the web, open the submitted order and choose Receive Shipment. Enter each quantity received to update stock. Desktop receiving is pending."),
    ("Purchase Orders", "Can I print a purchase order?", "Use the print icon on the web order details page. Desktop PO printing is pending."),
    ("Reports & Analytics", "What reports are available?", "As Admin, press Ctrl+K and open /app/analytics for stock value, movements and turnover. Show suppliers covers all deliveries, including partial orders."),
    ("Reports & Analytics", "Can I export data?", "Enter a new absolute .csv path outside Shoppi. Export all matches includes every filtered row. Analytics exports amounts in paise."),
    ("Reports & Analytics", "What are AI Insights?", "Open /app/ai-insights as Admin. The app uses 90 days of local movements. Enter supplier lead time to get a reorder point and quantity. You can undo an applied suggestion."),
    ("Account & Settings", "How do I manage users?", "An Admin can manage staff for the current company in Settings. Sign in to the correct company first."),
    ("Account & Settings", "How do I change categories?", "On the web, an Admin can use Settings → Categories. Deleting a category leaves its items uncategorized. Desktop editing is pending."),
    ("Account & Settings", "Where are notification preferences?", "Open the bell. Toggle low stock, zero stock, delivery reminders or overdue orders. Preferences save immediately for this account and company."),
];

pub(super) fn center(mut card: El, s: &Startup, p: &theme::Palette, width: f32) -> El {
    let shell = &s.shell;
    card = card.child(caption("Tab: move focus · Enter: open · Esc: close").wrap().w(width))
        .child(caption("Search questions and answers").color(p.muted_foreground))
        .child(super::super::super::field(p, &shell.faq, "Search questions".into())
            .key("faq-search").w(width)
            .on_edit(|s: &mut Startup| &mut s.shell.faq)
            .on_input_change(|s: &mut Startup, tx| {
                s.shell.answer = None;
                s.shell.closing_answer = None;
                s.shell.motion.effects[0] = None;
                tx.scroll_to("workspace", 0., 0.);
            }))
        .child({
            let start = button(p, "start-tour", "Start guided tour", |s, tx| {
                s.show_panel(Panel::Tour(0), tx);
            }).w(width);
            if let Some(icon) = s.outcome("tour-finished", p.primary) {
                start.child(icon.absolute(width - 32., 6.))
            } else { start }
        })
        .child(button(p, "shortcut-reference", "Keyboard shortcuts", |s, tx| {
            s.show_panel(Panel::Help, tx);
        }).w(width));
    let query = shell.faq.text.as_str().trim().to_lowercase();
    let mut group = "";
    for (i, &(category, question, answer)) in FAQ.iter().enumerate() {
        if !question.to_lowercase().contains(&query) && !answer.to_lowercase().contains(&query) {
            continue;
        }
        if group != category {
            group = category;
            card = card.child(caption(group).color(p.muted_foreground).py(4.));
        }
        let open = shell.answer == Some(i);
        let closing = shell.closing_answer == Some(i) && s.progress("hide-answer").is_some();
        let pose = if open || closing { s.disclosure(open) } else { 0. };
        let verb = if open { "Collapse" } else { "Expand" };
        card = card.child(control(p, &format!("faq-{i}"), &format!("{verb} {question}"), move |s, tx| {
            s.disclose(!open, open || closing, tx);
            s.shell.closing_answer = open.then_some(i);
            s.shell.answer = (!open).then_some(i);
            if !open { tx.scroll_into_view("faq-answer"); }
        }).w(width).padding(10.).radius(8.).fill(p.muted).hover(p.border)
            .child(rune::row().gap(6.).center_y()
                .child(super::gestures::question(pose, p.foreground).inert())
                .child(caption(question).wrap().w(width - 44.))));
        if open || closing {
            let text = caption(answer).key("faq-answer").label(answer).w(width).wrap();
            card = card.child(s.reveal(text, open));
        }
    }
    if group.is_empty() {
        card = card.child(caption("No matching questions").role("status"));
    }
    card
}
