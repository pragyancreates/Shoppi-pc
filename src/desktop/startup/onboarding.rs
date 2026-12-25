use super::{El, Page, Startup, TextEdit, Tx, button, caption, theme};
use crate::store::{Action, Operation, Setup, Step};

#[derive(Clone, Copy)]
pub(super) enum AfterSetup {
    Done,
    AddItem,
    NewInvoice,
}

pub(super) fn done(body: El, p: &theme::Palette) -> El {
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
        self.after_setup = Some(destination);
        tx.focus_when_shown("logout", true);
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

pub(super) fn view(body: El, s: &Startup, p: &theme::Palette) -> El {
    let logout = button(p, "logout", "Sign out or switch company", |s, tx| s.go(Page::Picker, tx));
    let Some(Setup::Admin(profile)) = &s.setup else {
        let guidance = "Ask an Admin to finish company setup, then sign in again.";
        return body.child(caption(guidance).label(guidance))
            .child(logout);
    };
    let back = || button(p, "back", "Back", |s, tx| s.advance(Action::Back, tx));
    let skip = || button(p, "skip", "Skip", |s, tx| s.advance(Action::Skip, tx));
    let body = body.gap(10.0).child(caption(match profile.step {
        Step::Welcome => "Step 1 of 4: Welcome",
        Step::Details => "Step 2 of 4: Store details",
        Step::Products => "Step 3 of 4: Product types",
        Step::Review => "Step 4 of 4: Review",
    })).child(caption(s.notice));
    let body = match profile.step {
        Step::Welcome => body
            .child(caption("Set up your store and choose the products you sell."))
            .child(button(p, "start", "Continue", |s, tx| s.advance(Action::Start, tx)))
            .child(skip()),
        Step::Details => {
            let field = |edit: &TextEdit, label: &str| super::super::field(p, edit, label.into()).w(340.0);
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
    body.child(logout)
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
            ("new-invoice", "Sign out or switch company"),
        ] {
            rt.click(key);
            rt.frame(0.1);
            let tree = rt.accessibility_tree();
            assert!(tree.nodes.iter().any(|(id, n)| *id == tree.focus && n.label() == Some(expected)), "{expected}");
            if key == "new-invoice" {
                assert!(tree.nodes.iter().any(|(_, n)| n.label() == Some("New Invoice is not yet available.")));
            }
        }
    }
    std::fs::remove_dir_all(root)?;
    Ok(())
}
