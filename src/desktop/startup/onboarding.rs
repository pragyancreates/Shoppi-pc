use super::{El, Page, ScrollSpec, Startup, TextEdit, Tx, col, control, text, theme};
use rune::{Color, TextStyle, row};
use crate::store::{Action, Operation, Setup, Step};

#[derive(Clone, Copy)]
pub(super) enum AfterSetup {
    Done,
    AddItem,
    NewInvoice,
}

fn caption(value: impl Into<String>) -> El {
    text(value.into()).font(theme::BODY.lh(20.)).w_full().wrap()
}

pub(super) fn button(p: &theme::Palette, key: &str, label: &str,
          action: impl Fn(&mut Startup, &mut Tx) + Clone + 'static) -> El {
    let primary = key.starts_with("restock-") || key == "quick-add" ||
        matches!(key, "offline" | "prepare" | "save" | "confirm" | "start"
        | "save-details" | "finish" | "books");
    let ink = if primary { p.primary_foreground } else if key == "cancel" {
        p.destructive
    } else { p.foreground };
    control(p, key, label, action).w_full().min_h(36.).px(16.).py(8.).radius(8.).center()
        .fill(if primary { p.primary } else { p.card })
        .border(1., if primary { p.primary } else { p.border })
        .hover(if primary { p.primary.alpha(0.93) } else { p.muted })
        .press_fill(if primary { p.foreground } else { p.primary.alpha(0.16) })
        .shadow(1., 2., Color::default().alpha(0.06))
        .child(text(label.to_owned()).font(TextStyle::new(14., 500.).lh(20.)).color(ink).wrap())
}

fn inset(p: &theme::Palette, message: impl Into<String>) -> El {
    col().w_full().padding(12.).radius(8.).fill(p.muted)
        .child(caption(message).color(p.foreground))
}

fn notice(body: El, s: &Startup, p: &theme::Palette) -> El {
    if s.notice.is_empty() { return body; }
    let ink = if s.delivered && s.notice != "Could not finish setup. Check storage and retry." {
        p.primary
    } else { p.destructive };
    body.child(col().w_full().padding(10.).radius(8.).fill(ink.alpha(0.06))
        .border(1., ink.alpha(0.3)).child(caption(s.notice).color(ink).label(s.notice)))
}

fn panel() -> El {
    col().w_full().gap(10.)
}

fn frame(body: El, p: &theme::Palette, w: f32, title: &str, steps: &[&str], current: usize, form: El, artwork: Option<super::welcome::Layout>) -> El {
    let w = match artwork.as_ref() {
        Some(super::welcome::Layout::Wide(art, _)) => w - art,
        _ => w,
    };
    let width = (w - 32.).clamp(1., 640.);
    let mut progress = row().w_full().gap(6.).center();
    for (i, label) in steps.iter().enumerate() {
        if i > 0 {
            let rule = if width >= 520. { 34. } else { (width / steps.len() as f32 - 40.).max(4.) };
            progress = progress.child(col().w(rule).h(1.).fill(if i <= current { p.primary } else { p.border }));
        }
        let active = i <= current;
        progress = progress.child(col().size(26., 26.).radius(13.).center()
            .fill(if active { p.primary } else { p.muted })
            .child(text((i + 1).to_string()).font(TextStyle::new(12., 600.))
                .color(if active { p.primary_foreground } else { p.muted_foreground })));
        if width >= 520. {
            progress = progress.child(text(label.to_string()).font(TextStyle::new(12., 500.))
                .color(if active { p.foreground } else { p.muted_foreground }));
        }
    }
    let mut content = col().w(width).gap(16.);
    if !matches!(artwork, Some(super::welcome::Layout::Wide(..))) {
        content = content.child(text("Shoppi").font(theme::TITLE).color(p.primary));
        if artwork.is_some() {
            content = content.child(caption("Organize your shop").font(theme::DISPLAY.lh(42.)));
        }
    }
    content = content.child(caption(title).font(TextStyle::new(24., 700.).lh(32.).tracking(-0.6)));
    if !steps.is_empty() { content = content.child(progress); }
    content = content.child(form.padding(if w < 480. { 14. } else { 24. })
        .fill(p.card).radius(12.).border(1., p.border).shadow(3., 12., Color::default().alpha(0.07)));
    if let Some(super::welcome::Layout::Wide(_, scene)) = artwork {
        return body.child(row().w_full().h_full().child(scene).child(
            col().w(w).h_full().scroll(ScrollSpec::default()).py(32.)
                .child(row().child(col().w((w-width)/2.)).child(content))));
    }
    body.radial_gradient([0.1, 0.], w.max(400.) * 0.7, [(0., p.primary.alpha(0.12)), (1., p.background)])
        .scroll(ScrollSpec::default()).py(24.)
        .child(row().child(col().w(((w - width) / 2.).max(0.))).child(content))
}

pub(super) fn creation(body: El, s: &Startup, p: &theme::Palette, w: f32, artwork: Option<super::welcome::Layout>) -> El {
    let back = || button(p, "back", "Back to storage choices", |s, tx| s.go(Page::Create, tx));
    let field = |edit: &TextEdit, label: &str| super::super::field(p, edit, label.into()).w_full();
    let steps = ["Storage", "Administrator", "Recovery"];
    let (title, current, form) = match &s.page {
        Page::Create => {
            let mut form = panel()
                .child(inset(p, "Free offline storage · Encrypted books stay on this PC. No account, subscription or internet needed. Keep a separate backup."))
                .child(button(p, "offline", "Create offline company", |s, tx| s.go(Page::Offline, tx)))
                .child(caption("Optional cloud storage · Records are stored online with Supabase. Requires an internet connection and a cloud account."))
                .child(button(p, "cloud", "Sign in to cloud", |s, tx| s.go(Page::Cloud, tx)));
            if !s.companies.is_empty() {
                form = form.child(button(p, "picker", "Choose another company", |s, tx| s.go(Page::Picker, tx)));
            }
            ("Create a company", 0, s.updates.view(form, p))
        }
        Page::Cloud => return frame(body, p, w, "Cloud company", &[], 0,
            notice(s.cloud_form(p).child(back()), s, p), None),
        Page::Offline => ("Create offline company", 1, notice(panel(), s, p)
            .child(caption("Company name · This label will be visible before sign-in."))
            .child(field(&s.name, "Company name").key("company-name")
                .on_edit(|s: &mut Startup| &mut s.name)
                .on_submit(|_: &mut Startup, tx| tx.focus("admin", true)))
            .child(caption("Admin username"))
            .child(field(&s.admin, "Admin username").key("admin")
                .on_edit(|s: &mut Startup| &mut s.admin)
                .on_submit(|_: &mut Startup, tx| tx.focus("admin-password", true)))
            .child(caption("Admin password"))
            .child(field(&s.password, "Admin password").secure().key("admin-password")
                .on_edit(|s: &mut Startup| &mut s.password).on_submit(Startup::prepare))
            .child(button(p, "prepare", "Continue to recovery", Startup::prepare)).child(back())),
        Page::Recovery(_, label) => {
            let mut form = panel().child(caption(format!("Company: {label}")))
                .child(inset(p, "Losing both password and key can permanently lock you out. Back up your books too. A key cannot restore missing records."))
                .child(caption("Full file path on removable storage, or use a trusted default printer:"))
                .child(field(&s.name, "Full recovery file path").key("destination")
                    .on_edit(|s: &mut Startup| &mut s.name))
                .child(button(p, "save", "Save recovery key", |s, _| s.deliver(false)))
                .child(button(p, "print", "Print recovery key", |s, _| s.deliver(true)));
            form = notice(form, s, p).child(col().w_full().h(1.).fill(p.border));
            let confirm = button(p, "confirm", "Confirm safekeeping and create", Startup::confirm);
            form = if s.delivered {
                form.child(caption("I have stored the key separately from this PC and backups.")).child(confirm)
            } else {
                form.child(caption("Save or print your key first."))
                    .child(confirm.disabled(true).focusable(false).fill(p.primary.alpha(0.5)))
            };
            ("Secure your recovery key", 2, form.child(button(p, "cancel",
                "Cancel setup and discard this key", |s, tx| s.go(Page::Offline, tx))))
        }
        _ => return body,
    };
    frame(body, p, w, title, &steps, current, form, artwork)
}

fn done(body: El, p: &theme::Palette) -> El {
    body.child(caption("Done").label("Done"))
        .child(caption("Your store is ready."))
        .child(button(p, "add-item", "Add Item", |s, tx| s.request(AfterSetup::AddItem, tx)))
        .child(button(p, "new-invoice", "New Invoice", |s, tx| s.request(AfterSetup::NewInvoice, tx)))
        .child(button(p, "books", "Go to books", |s, tx| {
            s.after_setup = None;
            tx.focus_when_shown("logout", true);
        }))
}

const TYPES: [(&str, &str); 5] = [
    ("electronics", "Electronics"),
    ("grocery", "Grocery"),
    ("pharmacy", "Pharmacy"),
    ("stationery", "Stationery"),
    ("mixed", "Mixed / Custom"),
];

pub(super) struct Details {
    name: TextEdit,
    gstin: TextEdit,
    state: TextEdit,
}

impl Default for Details {
    fn default() -> Self {
        Self { name: TextEdit::new(""), gstin: TextEdit::new(""), state: TextEdit::new("") }
    }
}

impl Startup {
    fn request(&mut self, destination: AfterSetup, tx: &mut Tx) {
        let Page::Open(session, index, _) = &self.page else { return };
        let operation = match destination {
            AfterSetup::AddItem => Operation::Inventory,
            AfterSetup::NewInvoice => Operation::Billing,
            AfterSetup::Done => return,
        };
        if session.shortcut(self.companies[*index].id, operation).is_err() {
            self.go(Page::Picker, tx);
            return;
        }
        if matches!(destination, AfterSetup::AddItem) {
            if self.navigate("/app/catalog",tx) { self.new_record(tx); }
            return;
        }
        if self.navigate("/app/invoices", tx) { self.start_invoice(tx); }
    }

    pub(super) fn show_setup(&mut self, setup: Option<Setup>, tx: &mut Tx) {
        let mut focus = "logout";
        if let Some(Setup::Admin(profile)) = &setup {
            focus = match profile.step {
                Step::Welcome => "start",
                Step::Details => {
                    self.details = Details {
                        name: TextEdit::new(profile.name.as_str()),
                        gstin: TextEdit::new(profile.gstin.as_deref().unwrap_or_default()),
                        state: TextEdit::new(profile.state.as_str()),
                    };
                    "store-name"
                }
                Step::Products => "electronics",
                Step::Review => "finish",
            };
        }
        self.setup = setup;
        self.notice = "";
        tx.focus_when_shown(focus, true);
    }

    fn advance(&mut self, action: Action<'_>, tx: &mut Tx) {
        let Page::Open(session, index, _) = &self.page else { return };
        match session.advance(self.companies[*index].id, action) {
            Ok(None) if matches!(action, Action::Finish) => {
                self.setup = None;
                self.details = Details::default();
                self.after_setup = Some(AfterSetup::Done);
                self.notice = "";
                tx.focus_when_shown("add-item", true);
            }
            Ok(next) => self.show_setup(next, tx),
            Err(_) if matches!(action, Action::Finish) => self.notice = "Could not finish setup. Check storage and retry.",
            Err(_) => self.notice = "Could not save setup. Check the state name or GST code and try again.",
        }
    }

    fn save_details(&mut self, tx: &mut Tx) {
        if self.details.name.text.trim().is_empty() {
            self.notice = "Enter a store name.";
            tx.focus("store-name", true);
            return;
        }
        let Details { name, gstin, state } = &self.details;
        let values = (name.text.to_string(), gstin.text.to_string(), state.text.to_string());
        self.advance(Action::Details(&values.0, &values.1, &values.2), tx);
    }
}

pub(super) fn view(root: El, s: &Startup, p: &theme::Palette, w: f32) -> El {
    if matches!(s.after_setup, Some(AfterSetup::Done)) {
        return frame(root, p, w, "Setup complete", &[], 0, done(panel(), p), None);
    }
    let logout = button(p, "logout", "Sign out or switch company", |s, tx| s.go(Page::Picker, tx));
    let Some(Setup::Admin(profile)) = &s.setup else {
        let guidance = "Ask an Admin to finish company setup, then sign in again.";
        return frame(root, p, w, "Store setup", &[], 0,
            panel().child(caption(guidance).label(guidance)).child(logout), None);
    };
    let back = || button(p, "back", "Back", |s, tx| s.advance(Action::Back, tx));
    let skip = || button(p, "skip", "Skip", |s, tx| s.advance(Action::Skip, tx));
    let steps = ["Welcome", "Store details", "Product types", "Review"];
    let current = match profile.step {
        Step::Welcome => 0,
        Step::Details => 1,
        Step::Products => 2,
        Step::Review => 3,
    };
    let title = format!("Step {} of 4: {}", current + 1, steps[current]);
    let body = notice(panel(), s, p);
    let body = match profile.step {
        Step::Welcome => body
            .child(inset(p, "Set up your store and choose the products you sell. You can sign out and resume from the last saved step."))
            .child(button(p, "start", "Continue", |s, tx| s.advance(Action::Start, tx)))
            .child(skip()),
        Step::Details => {
            let field = |edit: &TextEdit, label: &str| super::super::field(p, edit, label.into()).w_full();
            body.child(caption("Store name"))
                .child(field(&s.details.name, "Store name").key("store-name")
                    .on_edit(|s: &mut Startup| &mut s.details.name)
                    .on_submit(|_: &mut Startup, tx| tx.focus("gstin", true)))
                .child(caption("GSTIN (optional)"))
                .child(field(&s.details.gstin, "GSTIN").key("gstin")
                    .on_edit(|s: &mut Startup| &mut s.details.gstin)
                    .on_submit(|_: &mut Startup, tx| tx.focus("state", true)))
                .child(caption("State name or GST state code (optional)"))
                .child(field(&s.details.state, "State name or GST state code").key("state")
                    .on_edit(|s: &mut Startup| &mut s.details.state)
                    .on_submit(Startup::save_details))
                .child(button(p, "save-details", "Save and continue", Startup::save_details))
                .child(skip()).child(back())
        }
        Step::Products => {
            let mut choices = body.child(caption("Choose a product type to review."));
            for (key, label) in TYPES {
                choices = choices.child(button(p, key, label, move |s, tx| s.advance(Action::Pick(key), tx)));
            }
            choices.child(skip()).child(back())
        }
        Step::Review => {
            let kind = TYPES.iter().find(|t| t.0 == profile.kind).map_or("Mixed / Custom", |t| t.1);
            body.child(caption(format!("Store name: {}", profile.name)))
                .child(caption(format!("GSTIN: {}", profile.gstin.as_deref().unwrap_or("Not provided"))))
                .child(caption(format!("State code: {}", profile.state)))
                .child(caption(format!("Product types: {kind}")))
                .child(button(p, "finish", "Finish setup", |s, tx| s.advance(Action::Finish, tx)))
                .child(back())
        }
    };
    frame(root, p, w, &title, &steps, current,
        body.child(col().w_full().h(1.).fill(p.border)).child(logout), None)
}

#[cfg(all(test, feature = "encrypted"))]
#[test]
fn setup_navigation_focus_and_inventor_guidance() -> Result<(), Box<dyn std::error::Error>> {
    use crate::store::{Role, StaffChange, Store, uuid};
    let root = std::env::temp_dir().join(format!("wizard-{:x?}", uuid()?));
    let owner = ("owner", "synthetic owner");
    let clerk = ("clerk", "synthetic clerk");
    let mut company = Store::prepare(&root, "North", owner)?;
    company.confirm()?;
    let id = company.id();
    let store = Store::new(&root, id)?;
    store.unlock(owner)?.manage(id, StaffChange::Create(clerk, Role::Inventor))?;
    for login in [clerk, owner] {
        let session = store.unlock(login)?;
        let mut state = Startup::launch(Ok(vec![super::Company { id, label: "North".into() }]));
        state.setup = session.setup_state(id)?;
        state.page = Page::Open(session, 0, login.0.into());
        let mut rt = rune::Runtime::new(state, super::view, (900.0, 600.0), rune::Env::new(false, 1.0));
        rt.frame(0.1);
        if login == clerk {
            let tree = rt.accessibility_tree();
            assert!(tree.nodes.iter().any(|(_, n)| n.label().is_some_and(|s| s.contains("Ask an Admin"))));
            assert!(!tree.nodes.iter().any(|(_, n)| matches!(n.label(), Some("Skip" | "Finish setup"))));
            continue;
        }
        for (key, expected) in [
            ("start", "Store name"), ("back", "Continue"), ("start", "Store name"),
            ("skip", "Electronics"), ("skip", "Finish setup"), ("finish", "Add Item"),
            ("new-invoice", "Find customer"),
        ] {
            rt.click(key);
            rt.frame(0.1);
            if key == "new-invoice" {
                // The bare Runtime does not run AppSpec.poll during the page fade.
                rt.frame(0.4);
                rt.update(|s, tx| { s.poll_shell(tx); });
                rt.frame(0.5);
            }
            let tree = rt.accessibility_tree();
            assert!(tree.nodes.iter().any(|(id, n)| *id == tree.focus && n.label() == Some(expected)), "{expected}");
            if key == "new-invoice" {
                assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some("Invoice number")));
            }
        }
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}
