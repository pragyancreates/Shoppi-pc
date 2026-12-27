use super::workspace_action as button;
use super::*;
use crate::store::inventory::tally::{Bundle, Parsing};

impl Startup {
    pub(super) fn poll_migration(&mut self, tx: &mut Tx) -> bool {
        let Some(job) = self.shell.migration.parsing.as_ref() else {
            return false;
        };
        if job.pending() {
            tx.wake_at(tx.clock() + 0.05);
            return false;
        }
        let Some(job) = self.shell.migration.parsing.take() else {
            return false;
        };
        if let Page::Open(session, index, ..) = &self.page {
            match session.finish_xml(self.companies[*index].id, job) {
                Ok(b) => {
                    self.shell.migration.review = Some(b);
                    tx.focus_when_shown("cancel-import", true);
                    tx.scroll_to("workspace", 0., 0.);
                }
                Err(_) => {
                    self.feedback("Check local XML paths, Master and DayBooks.", tx);
                    tx.focus_when_shown("xml-0", true);
                }
            }
        }
        true
    }
}

pub(super) struct State {
    parsing: Option<Parsing>,
    paths: Vec<TextEdit>,
    review: Option<Bundle>,
    staged: bool,
    page: usize,
}
impl Default for State {
    fn default() -> Self {
        Self {
            parsing: None,
            paths: vec![TextEdit::new(""), TextEdit::new("")],
            review: None,
            staged: false,
            page: 0,
        }
    }
}

pub(super) fn view(
    mut el: El,
    p: &theme::Palette,
    session: &Session,
    id: u64,
    state: &State,
) -> El {
    el=el.child(caption("1  Files     2  Parse     3  Review     4  Import").font(theme::TITLE).wrap())
        .child(caption("Admin only · local XML files stay on this device. Import into empty books. Sales enter as paid history.").wrap());
    if state.parsing.is_some() {
        return el
            .child(caption("Parsing local XML…").role("status"))
            .child(button(p, "stop", "Cancel parsing", |s, tx| {
                s.shell.migration.parsing = None;
                tx.focus_when_shown("xml-0", true);
            }));
    }
    if let Some(bundle) = &state.review {
        el = el.child(caption(bundle.summary()).wrap().role("status"));
        if state.staged {
            el = el.child(caption("Staged · publishing this history cannot be undone.").wrap());
        }
        el = el.child(button(
            p,
            "cancel-import",
            if state.staged {
                "Abort staged import"
            } else {
                "Return to files"
            },
            move |s, tx| {
                let Page::Open(session, ..) = &s.page else {
                    return;
                };
                let state = &mut s.shell.migration;
                if state.staged
                    && let Some(b) = &state.review
                    && session.abort_import(id, b).is_err()
                {
                    return s.feedback("Cannot abort this stage.", tx);
                }
                state.review = None;
                state.staged = false;
                state.page = 0;
                tx.focus_when_shown("xml-0", true);
            },
        ));
        if bundle.errors().is_empty() {
            let staged = state.staged;
            el = el.child(button(
                p,
                "publish",
                if staged {
                    "Commit reviewed import"
                } else {
                    "Stage reviewed records"
                },
                move |s, tx| {
                    let Page::Open(session, ..) = &s.page else {
                        return;
                    };
                    let state = &mut s.shell.migration;
                    let Some(b) = &state.review else { return };
                    if staged {
                        if session.commit_import(id, b).is_err() {
                            return s
                                .feedback("Cannot commit. Check staging and empty company.", tx);
                        }
                        *state = State::default();
                        s.feedback("History imported. Open Daybook to review.", tx);
                    } else {
                        if session.stage_import(id, b).is_err() {
                            return s.feedback("Use an empty company with no pending import.", tx);
                        }
                        state.staged = true;
                        tx.focus_when_shown("cancel-import", true);
                    }
                },
            ));
        }
        let mut details = bundle
            .errors()
            .iter()
            .map(|e| format!("Blocker · {e}"))
            .chain(bundle.warnings.iter().map(|w| format!("Review · {w}")))
            .chain(bundle.details())
            .skip(state.page * 30);
        for line in details.by_ref().take(30) {
            el = el.child(caption(line).wrap())
        }
        if state.page > 0 {
            el = el.child(button(p, "prev-review", "Previous records", |s, tx| {
                s.shell.migration.page -= 1;
                tx.scroll_to("workspace", 0., 0.)
            }))
        }
        if details.next().is_some() {
            el = el.child(button(p, "next-review", "Next records", |s, tx| {
                s.shell.migration.page += 1;
                tx.scroll_to("workspace", 0., 0.)
            }))
        }
        return el;
    }
    match session.has_stage(id) {
        Ok(true) => {
            return el
                .child(caption("Unfinished import · review before committing.").wrap())
                .child(button(p, "resume", "Resume staged review", move |s, tx| {
                    if let Page::Open(session, ..) = &s.page
                        && let Ok(Some(bundle)) = session.staged(id)
                    {
                        s.shell.migration.review = Some(bundle);
                        s.shell.migration.staged = true;
                        tx.focus_when_shown("cancel-import", true);
                    }
                }));
        }
        Err(_) => return el.child(caption("Staged import unavailable.")),
        _ => {}
    }
    for (i, path) in state.paths.iter().enumerate() {
        let label = if i == 0 {
            "Master XML".to_string()
        } else {
            format!("DayBook XML {i}")
        };
        el = el.child(caption(label.clone())).child(
            inventory::inventory_field(p, path, label)
                .key(format!("xml-{i}"))
                .w_full()
                .on_edit(move |s: &mut Startup| &mut s.shell.migration.paths[i]),
        );
    }
    el.child(button(p, "add-day", "Add DayBook", |s, tx| {
        let paths = &mut s.shell.migration.paths;
        paths.push(TextEdit::new(""));
        tx.focus_when_shown(&format!("xml-{}", paths.len() - 1), true);
    }))
    .child(button(p, "parse", "Parse local files", move |s, tx| {
        let Page::Open(session, ..) = &s.page else {
            return;
        };
        let files: Vec<_> = s
            .shell
            .migration
            .paths
            .iter()
            .map(|e| std::path::PathBuf::from(e.text.trim()))
            .collect();
        match session.begin_xml(id, files) {
            Ok(job) => {
                s.shell.migration.parsing = Some(job);
                tx.wake_at(tx.clock() + 0.05);
                tx.focus_when_shown("stop", true);
                tx.scroll_to("workspace", 0., 0.);
            }
            Err(_) => s.feedback("Check local XML paths, Master and DayBooks.", tx),
        }
    }))
    .child(button(p, "clear-files", "Cancel selection", |s, tx| {
        s.shell.migration = Default::default();
        tx.focus_when_shown("xml-0", true)
    }))
}
