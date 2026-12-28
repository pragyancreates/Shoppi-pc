use super::{
    paper::{Document, Paper, Surface},
    *,
};
use crate::{
    desktop::startup::output,
    store::{Operation, Store},
};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(super) enum Source {
    Order(String),
    Reference(String),
    Invoice(String),
    Receipt(String, String),
    Statement(String),
    AfterPayment(String),
    SavedPayment(String, String),
    Daybook,
}

impl Source {
    fn surface(&self) -> Surface {
        match self {
            Self::Order(_) => Surface::Order,
            Self::Reference(_) => Surface::Receipt,
            Self::Invoice(_) => Surface::Invoice,
            Self::SavedPayment(..) | Self::Receipt(..) => Surface::Receipt,
            Self::AfterPayment(_) | Self::Statement(_) => Surface::Statement,
            Self::Daybook => Surface::Daybook,
        }
    }
    fn focus(&self) -> String {
        match self {
            Self::Order(_) => "preview-order".into(),
            Self::Reference(key) => format!("reference-{key}"),
            Self::Invoice(_) => "preview-invoice".into(),
            Self::SavedPayment(..) | Self::AfterPayment(_) => "close-payment".into(),
            Self::Receipt(_, key) => format!("receipt-{key}"),
            Self::Statement(key) => format!("statement-{key}"),
            Self::Daybook => "preview-day".into(),
        }
    }
    fn document(&self, s: &Startup, paper: Paper) -> Option<Document> {
        let Page::Open(session, i, ..) = &s.page else {
            return None;
        };
        let id = s.companies[*i].id;
        session.shortcut(id, Operation::Export).ok()?;
        let mut doc = match self {
            Self::Order(key) => documents::order(&session.order(id, key).ok()?),
            Self::Reference(key) => {
                let book = session.daybook(id, ("", ""), "", "").ok()?;
                let row = book.rows.iter().find(|r| r.reference && r.key == *key)?;
                documents::receipt(row)
            }
            Self::Invoice(key) => documents::invoice(&session.invoice(id, key).ok()?, paper.roll()),
            Self::SavedPayment(buyer, key) | Self::Receipt(buyer, key) => {
                documents::receipt(&session.receipt_document(id, buyer, key).ok()?)
            }
            Self::AfterPayment(key) | Self::Statement(key) => {
                let customers = session.customers(id, "").ok()?;
                let customer = customers.iter().find(|c| c.id == *key)?;
                documents::statement(customer, &session.ledger(id, key).ok()?)
            }
            Self::Daybook => documents::daybook(&s.shell.day.load(session, id, true)?),
        };
        if !matches!(self, Self::Invoice(_)) || doc.header.first().is_none_or(String::is_empty) {
            doc.header.insert(0, s.companies[*i].label.clone());
        }
        Some(doc)
    }
}

fn directory() -> Option<PathBuf> {
    Some(Store::local_root().ok()?.join("Shoppi/paper"))
}

pub(super) struct Preview {
    source: Source,
    paper: Paper,
    settings: bool,
}

pub(super) fn open(p: &theme::Palette, source: Source, label: &str) -> El {
    button(p, &source.focus(), label, move |s, tx| {
        s.preview_document(source.clone(), tx)
    })
}

impl Startup {
    pub(super) fn preview_document(&mut self, source: Source, tx: &mut Tx) {
        let Some(dir) = directory() else {
            return self.feedback("Local preferences unavailable.", tx);
        };
        let paper = source.surface().read(&dir);
        self.shell.bill.preview = Some(Preview {
            source,
            paper,
            settings: false,
        });
        self.shell.bill.queue =
            TextEdit::new(&thermal::read(&dir).map(|v| v.0).unwrap_or_default());
        self.shell.bill.path = TextEdit::new("");
        tx.scroll_to(
            if matches!(self.shell.current.slug, "ledgers" | "customers") || self.shell.bill.receipt
            {
                "billing-body"
            } else {
                "workspace"
            },
            0.,
            0.,
        );
        tx.focus_when_shown("close-preview", true);
    }
    pub(super) fn close_preview(&mut self, tx: &mut Tx) {
        if let Some(preview) = self.shell.bill.preview.take() {
            self.shell.bill.path = TextEdit::new("");
            tx.focus_when_shown(preview.source.focus(), true);
            tx.scroll_center(preview.source.focus());
        }
    }
    fn deliver_document(&mut self, tx: &mut Tx, action: Action) {
        let Some(preview) = &self.shell.bill.preview else {
            return;
        };
        let path = Path::new(self.shell.bill.path.text.trim());
        if let Action::Csv = action {
            let Page::Open(session, i, ..) = &self.page else {
                return;
            };
            let bytes = self
                .shell
                .day
                .load(session, self.companies[*i].id, true)
                .and_then(|book| book.csv().ok());
            let saved = matches!(preview.source, Source::Daybook)
                && path.extension().is_some_and(|x| x == "csv")
                && bytes.is_some_and(|b| output::save_bytes(path, &b).is_ok());
            return self.feedback(
                if saved {
                    "Daybook CSV saved."
                } else {
                    "Cannot export. Enter a new absolute .csv path outside Shoppi."
                },
                tx,
            );
        }
        let Some(document) = preview.source.document(self, preview.paper) else {
            return self.feedback("Document unavailable. Check access.", tx);
        };
        let html = document.html(preview.paper);
        let message = match action {
            Action::Direct => {
                if matches!(preview.source, Source::Invoice(_))
                    && directory().is_some_and(|d| {
                        thermal::send(
                            &d,
                            self.shell.bill.queue.text.trim(),
                            preview.paper,
                            &html,
                            thermal::spool,
                        )
                        .is_ok()
                    })
                {
                    "Submitted. Check the selected queue before any retry."
                } else {
                    "Print unconfirmed. Check queue and width. Select a printer or retry only if missing."
                }
            }
            Action::Print => {
                if paper::print(&html).is_ok() {
                    "Print dialog requested. Check printer status before retrying."
                } else {
                    "Cannot open print dialog. Check Chrome, Chromium or Edge and retry."
                }
            }
            _ if path.extension().is_none_or(|x| x != "pdf") || !path.is_absolute() => {
                "Enter a new absolute .pdf path outside Shoppi."
            }
            _ => match paper::pdf(&html) {
                Ok(bytes) if output::save_bytes(path, &bytes).is_ok() => "PDF saved.",
                Ok(_) => "Cannot save. Choose a new writable .pdf path outside Shoppi.",
                Err(_) => "Cannot render PDF. Check Chrome, Chromium or Edge and retry.",
            },
        };
        self.feedback(message, tx);
    }
}

enum Action {
    Direct,
    Print,
    Pdf,
    Csv,
}

fn choices(mut el: El, p: &theme::Palette, surface: Surface, current: Paper) -> El {
    for paper in Paper::ALL {
        let name = paper.name();
        let key = format!("{}-{name}", surface.name());
        let label = if paper == current {
            format!("{name} · selected")
        } else {
            name.into()
        };
        el = el.child(button(p, &key.clone(), &label, move |s, tx| {
            if !directory().is_some_and(|d| surface.save(&d, paper).is_ok()) {
                return s.feedback("Cannot save paper size.", tx);
            }
            if let Some(preview) = &mut s.shell.bill.preview
                && preview.source.surface() == surface
            {
                preview.paper = paper;
            }
            tx.focus_when_shown(key.clone(), true);
        }));
    }
    el
}

impl Preview {
    pub(super) fn view(&self, mut el: El, s: &Startup, p: &theme::Palette, width: f32) -> El {
        el = el.child(button(
            p,
            "close-preview",
            "Close preview",
            Startup::close_preview,
        ));
        let surface = self.source.surface();
        if self.settings {
            el = el.child(button(p, "paper-settings", "Back to preview", |s, tx| {
                if let Some(v) = &mut s.shell.bill.preview {
                    v.settings = false;
                }
                tx.focus_when_shown("paper-settings", true);
            }));
            if let Some(dir) = directory() {
                for item in Surface::CHOICES {
                    el = choices(el.child(caption(item.name())), p, item, item.read(&dir));
                }
            }
            return el;
        }
        if surface != Surface::Daybook {
            el = choices(el, p, surface, self.paper);
        }
        let Some(doc) = self.source.document(s, self.paper) else {
            let source = self.source.clone();
            return el.child(caption("Document unavailable.")).child(button(
                p,
                "retry-document",
                "Retry original document",
                move |s, tx| s.preview_document(source.clone(), tx),
            ));
        };
        let mut sheet = rune::col().w_full().gap(8.);
        let statement = surface == Surface::Statement;
        let width = if statement {
            sheet = sheet.padding(18.).border(1., p.border).fill(p.card).shadow(
                2.,
                8.,
                rune::Color::default().alpha(0.08),
            );
            width - 40.
        } else {
            width
        };
        sheet = sheet.child(
            caption(format!("{} · {}", doc.title, self.paper.name()))
                .wrap()
                .font(rune::TextStyle::new(18., 600.)),
        );
        for value in &doc.header {
            sheet = sheet.child(caption(value.clone()).wrap());
        }
        let table = width >= doc.columns.len() as f32 * 88. && !self.paper.roll();
        let line_view = |cells: &[String]| {
            let share = width / (cells.len() + 1) as f32;
            let mut line = rune::row().w_full();
            for (n, value) in cells.iter().enumerate() {
                line = line.child(
                    caption(value.clone())
                        .w(if n == 0 { share * 2. } else { share })
                        .wrap(),
                );
            }
            line
        };
        if table {
            sheet = sheet.child(line_view(&doc.columns).fill(p.muted).py(6.));
        }
        for row in &doc.rows {
            if table {
                sheet = sheet.child(line_view(row));
                continue;
            }
            let line = doc
                .columns
                .iter()
                .zip(row)
                .filter(|(_, v)| !v.is_empty())
                .map(|(k, v)| format!("{k} {v}"))
                .collect::<Vec<_>>()
                .join(" · ");
            sheet = sheet.child(caption(line).wrap());
        }
        for value in doc.footer {
            sheet = sheet.child(caption(value).wrap());
        }
        el = el
            .child(sheet)
            .child(button(p, "print-document", "System print…", |s, tx| {
                s.deliver_document(tx, Action::Print)
            }))
            .child(caption("New file · full local path including extension").wrap())
            .child(
                inventory_field(p, &s.shell.bill.path, "Export file path".into())
                    .key("export-path")
                    .w_full()
                    .on_edit(|s: &mut Startup| &mut s.shell.bill.path),
            )
            .child(button(p, "save-pdf", "Save PDF", |s, tx| {
                s.deliver_document(tx, Action::Pdf)
            }));
        if surface == Surface::Daybook {
            el = el.child(button(p, "save-csv", "Save CSV", |s, tx| {
                s.deliver_document(tx, Action::Csv)
            }));
        }
        if surface == Surface::Invoice && self.paper.roll() {
            let width = self.paper;
            el = el
                .child(caption("Thermal printer · exact system queue name").wrap())
                .child(
                    inventory_field(p, &s.shell.bill.queue, "Thermal printer name".into())
                        .key("thermal-name")
                        .w_full()
                        .on_edit(|s: &mut Startup| &mut s.shell.bill.queue),
                )
                .child(button(
                    p,
                    "set-queue",
                    &format!("Remember printer · {}", width.name()),
                    move |s, tx| {
                        let ok = directory().is_some_and(|d| {
                            thermal::configure(&d, &s.shell.bill.queue.text, width).is_ok()
                        });
                        s.feedback(
                            if ok {
                                "Printer saved on this PC."
                            } else {
                                "Enter a named printer."
                            },
                            tx,
                        )
                    },
                ));
            if let Some((queue, w)) = directory().and_then(|d| thermal::read(&d))
                && w == width
                && s.shell.bill.queue.text.trim() == queue
            {
                el = el.child(button(
                    p,
                    "direct-print",
                    &format!("Print directly · {queue} · {}", width.name()),
                    |s, tx| s.deliver_document(tx, Action::Direct),
                ));
            }
        }
        el.child(button(
            p,
            "paper-settings",
            "Paper preferences on this PC",
            |s, tx| {
                if let Some(v) = &mut s.shell.bill.preview {
                    v.settings = true;
                }
                tx.focus_when_shown("paper-settings", true);
                tx.scroll_to("workspace", 0., 0.);
            },
        ))
    }
}
