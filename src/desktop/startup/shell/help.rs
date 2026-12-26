use super::{El, Shell, Startup, caption, control, theme};

const FAQ: &[(&str, &str, &str)] = &[
    ("Getting Started", "What is Shoppi?", "Shoppi keeps billing, inventory and accounts for each company in separate local books."),
    ("Getting Started", "How do I enter demo mode?", "Try Demo is web-only. On desktop, open a separate test company with sample records."),
    ("Getting Started", "How do I navigate the app?", "Use the sidebar or press Ctrl+K outside a text field. Type a page name and press Enter."),
    ("Getting Started", "Can I reset demo data?", "Desktop has no demo reset. Create a new test company to start fresh."),
    ("Getting Started", "What roles are available?", "Admin manages users, Settings and Tally imports. Inventor can work with inventory, invoices, parties and Daybook."),
    ("Inventory Management", "How do I add a new item?", "In the web Catalog, choose New Item and enter a unique SKU, name, category and stock. Desktop item entry is pending."),
    ("Inventory Management", "What do the stock status colors mean?", "Green means above the reorder point, amber means low stock and red means out of stock."),
    ("Inventory Management", "How do I log a stock movement?", "On the web, save an invoice, receive an order or adjust stock by barcode or SKU. Desktop stock editing is pending."),
    ("Inventory Management", "What is a reorder point?", "Stock at or below this threshold triggers a low-stock alert."),
    ("Inventory Management", "How do I bulk update items?", "Select items in the web Catalog to change category, archive or delete them together. Bulk edits are pending on desktop."),
    ("Purchase Orders", "How do I create a purchase order?", "Press N then P to request Purchase Orders. The web form takes a supplier, items, quantities and costs. Desktop entry is pending."),
    ("Purchase Orders", "What are PO statuses?", "Draft, Submitted, Partially Received, Fully Received or Cancelled. A draft has not been sent."),
    ("Purchase Orders", "How do I receive a shipment?", "On the web, open the submitted order and choose Receive Shipment. Enter each quantity received to update stock. Desktop receiving is pending."),
    ("Purchase Orders", "Can I print a purchase order?", "Use the print icon on the web order details page. Desktop PO printing is pending."),
    ("Reports & Analytics", "What reports are available?", "Web reports cover stock, movements, turnover, supplier performance and costs. Desktop reports are pending."),
    ("Reports & Analytics", "Can I export data?", "On the web, use Export CSV on a supported table. Desktop export requests do not yet write files."),
    ("Reports & Analytics", "What are AI Insights?", "These are web suggestions about demand, unusual movements and reordering. Offline Help sends no data for analysis."),
    ("Account & Settings", "How do I manage users?", "An Admin can manage staff for the current company in Settings. Sign in to the correct company first."),
    ("Account & Settings", "How do I change categories?", "On the web, an Admin can use Settings → Categories. Deleting a category leaves its items uncategorized. Desktop editing is pending."),
    ("Account & Settings", "Where are notification preferences?", "On the web, open the bell and choose the gear. Desktop notifications currently show local status only."),
];

pub(super) fn center(mut card: El, shell: &Shell, p: &theme::Palette, width: f32) -> El {
    card = card.child(caption("Tab: move focus · Enter: open · Esc: close").wrap().w(width))
        .child(super::super::super::field(p, &shell.faq, "Search questions".into())
            .key("faq-search").w(width)
            .on_edit(|s: &mut Startup| &mut s.shell.faq)
            .on_input_change(|s: &mut Startup, tx| {
                s.shell.answer = None;
                tx.scroll_to("workspace", 0., 0.);
            }));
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
        let verb = if open { "Collapse" } else { "Expand" };
        card = card.child(control(p, &format!("faq-{i}"), &format!("{verb} {question}"), move |s, tx| {
            s.shell.answer = (!open).then_some(i);
            if !open { tx.scroll_into_view("faq-answer"); }
        }).w(width).padding(10.).radius(8.).fill(p.muted).hover(p.border)
            .child(caption(format!("{}  {question}", if open { "−" } else { "+" })).wrap().w(width - 20.)));
        if open {
            card = card.child(caption(answer).key("faq-answer").label(answer).w(width).wrap());
        }
    }
    if group.is_empty() {
        card = card.child(caption("No matching questions").role("status"));
    }
    card
}
