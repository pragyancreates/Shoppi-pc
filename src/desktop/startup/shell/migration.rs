use super::workspace_action as button;
use super::*;
use crate::store::inventory::tally::{Bundle, Parsing};

impl Startup {
    pub(super) fn poll_migration(&mut self, tx: &mut Tx) -> bool {
        if let Some(picker) = &self.shell.migration.picker {
            if !picker.is_finished() {
                tx.wake_at(tx.clock() + 0.1);
                return false;
            }
            if let Some(handle) = self.shell.migration.picker.take() {
                match handle.join() {
                    Ok(Ok(files)) => self.shell.migration.add_files(files),
                    _ => {
                        self.shell.migration.manual = true;
                        self.feedback("File picker unavailable. Enter local XML paths.", tx);
                        tx.focus_when_shown("xml-0", true);
                    }
                }
            }
            return true;
        }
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
    picker: Option<std::thread::JoinHandle<Result<Vec<String>, ()>>>,
    manual: bool,
    parsing: Option<Parsing>,
    paths: Vec<TextEdit>,
    review: Option<Bundle>,
    staged: bool,
    page: usize,
}
impl Default for State {
    fn default() -> Self {
        Self {
            picker: None,
            manual: false,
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
    width: f32,
) -> El {
    el = el.gap(20.).child(heading(p, state, width));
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
                        let posted = b.has_vouchers();
                        *state = State::default();
                        s.feedback("History imported. Open Daybook to review.", tx);
                        if posted {
                            s.shell.feedback_icon = Some("entry");
                            s.effect(1, "entry", tx);
                        }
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
    files(el, p, id, state, width)
}
use rune::TextStyle;

fn browse() -> Result<Vec<String>, ()> {
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("powershell.exe")
            .creation_flags(0x08000000)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-STA",
                "-Command",
                r#"
                $ErrorActionPreference='Stop'
                Add-Type -AssemblyName System.Windows.Forms
                $dialog=New-Object System.Windows.Forms.OpenFileDialog
                $dialog.Title='Choose Tally files'
                $dialog.Filter='Tally XML|*.xml'
                $dialog.Multiselect=$true
                if ($dialog.ShowDialog() -ne 'OK') {exit 2}
                [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
                [Console]::Write(($dialog.FileNames -join [char]10))
            "#,
            ])
            .output()
    };
    #[cfg(not(windows))]
    let result = std::process::Command::new("zenity")
        .args([
            "--file-selection",
            "--multiple",
            "--separator=\n",
            "--title=Choose Tally files",
            "--file-filter=Tally XML | *.xml *.XML",
        ])
        .output();
    let out = result.map_err(|_| ())?;
    if out.status.code() == Some(if cfg!(windows) { 2 } else { 1 }) {
        return Ok(vec![]);
    }
    if !out.status.success() {
        return Err(());
    }
    Ok(String::from_utf8(out.stdout)
        .map_err(|_| ())?
        .lines()
        .map(str::to_owned)
        .collect())
}

impl State {
    fn add_files(&mut self, files: Vec<String>) {
        for file in files {
            if self.paths.iter().any(|p| p.text.as_str() == file) {
                continue;
            }
            let filename = std::path::Path::new(&file)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            let slot = if filename.contains("master") {
                0
            } else if filename.contains("day") || !self.paths[0].text.is_empty() {
                1
            } else {
                0
            };
            if self.paths[slot].text.is_empty() {
                self.paths[slot] = TextEdit::new(&file);
            } else {
                self.paths.push(TextEdit::new(&file));
            }
        }
    }
}

fn heading(p: &theme::Palette, state: &State, width: f32) -> El {
    let stage = if state.staged {
        3
    } else if state.review.is_some() {
        2
    } else if state.parsing.is_some() {
        1
    } else {
        0
    };
    let wide = width >= 520.;
    let mut steps = if wide { row().center_y() } else { col() };
    for (i, name) in ["Files", "Parse", "Review", "Import"]
        .into_iter()
        .enumerate()
    {
        let current = i == stage;
        let mut dot = col()
            .size(28., 28.)
            .center()
            .radius(14.)
            .border(1., p.border)
            .fill(if i <= stage { p.primary } else { p.card });
        if current {
            dot = dot.shadow(0., 4., p.primary);
        }
        dot = dot.child(
            caption((i + 1).to_string())
                .font(TextStyle::new(12., 600.))
                .color(if i <= stage {
                    p.primary_foreground
                } else {
                    p.muted_foreground
                }),
        );
        let mut step = row().gap(8.).center_y().child(dot).child(
            caption(name)
                .font(TextStyle::new(14., 500.))
                .color(if current {
                    p.foreground
                } else {
                    p.muted_foreground
                }),
        );
        if wide {
            let span = (width + 8.) / 4.;
            step = step.w(span);
            if i < 3 {
                step = step.child(col().h(1.).w(span - 110.).fill(p.border));
            }
        }
        steps = steps.child(step);
    }
    col().gap(20.).w(width)
        .child(col().gap(4.).child(caption("Tally migration").font(TextStyle::new(24.,700.).lh(32.).tracking(-0.6)).label("Workspace: Tally XML Import"))
            .child(caption("Import Master and DayBook exports into this company. Files are parsed and merged locally, you review the bundle, and only then is anything written.")
                .w(width).font(theme::BODY.lh(20.)).color(p.muted_foreground).wrap()))
        .child(steps)
}

fn files(el: El, p: &theme::Palette, id: u64, state: &State, width: f32) -> El {
    let pad = if width < 480. { 12. } else { 24. };
    let inner = width - pad * 2. - 2.;
    let mut card=glass::card(col().padding(pad+1.).w(width).gap(16.),p).radius(16.)
        .child(col().gap(6.).child(caption("Choose Tally files").font(TextStyle::new(16.,600.).lh(24.)))
            .child(caption("Select your Master.xml export and one or multiple DayBook exports (for example a file per year or month). Files can also be added in more than one selection.")
                .font(theme::BODY.lh(20.)).color(p.muted_foreground).wrap().w(inner)))
        .child(col().py(5.).child(control(p,"browse-xml","Browse files",|s,tx|{
            let state=&mut s.shell.migration;
            if state.picker.is_none() {
                state.picker=Some(std::thread::spawn(browse));
                tx.wake_at(tx.clock()+0.1);
            }
        }).size(136.,36.).center().fill(p.card).radius(12.).border(1.,p.border).shadow(1.,2.,Color::default().alpha(0.08))
            .child(row().center_y().gap(8.).child(icon(&icons::XML,16.)).child(caption("Browse files")))));
    let count = state
        .paths
        .iter()
        .filter(|p| !p.text.trim().is_empty())
        .count();
    if state.manual || count > 0 {
        for (i, path) in state.paths.iter().enumerate() {
            let name = if i == 0 {
                "Master XML".into()
            } else {
                format!("DayBook XML {i}")
            };
            card = card.child(
                col().gap(4.).child(caption(name.clone())).child(
                    row()
                        .gap(8.)
                        .center_y()
                        .child(
                            inventory::inventory_field(p, path, name.clone())
                                .key(format!("xml-{i}"))
                                .w(inner - 40.)
                                .radius(10.)
                                .on_edit(move |s: &mut Startup| &mut s.shell.migration.paths[i]),
                        )
                        .child(
                            control(
                                p,
                                &format!("remove-xml-{i}"),
                                &format!("Remove {name}"),
                                move |s, _| {
                                    let paths = &mut s.shell.migration.paths;
                                    if i == 0 || paths.len() == 2 {
                                        paths[i] = TextEdit::new("");
                                    } else {
                                        paths.remove(i);
                                    }
                                },
                            )
                            .size(32., 32.)
                            .center()
                            .child(icon(&icons::CROSS, 16.)),
                        ),
                ),
            );
        }
        card = card
            .child(
                button(p, "add-day", "Add DayBook", |s, tx| {
                    let paths = &mut s.shell.migration.paths;
                    paths.push(TextEdit::new(""));
                    tx.focus_when_shown(format!("xml-{}", paths.len() - 1), true);
                })
                .w(inner.min(180.)),
            )
            .child(
                button(p, "clear-files", "Cancel selection", |s, tx| {
                    s.shell.migration = State::default();
                    tx.focus_when_shown("browse-xml", true);
                })
                .w(inner.min(180.)),
            );
    }
    card=card.child(row().gap(12.).padding(16.).w(inner).fill(p.muted.alpha(0.2)).radius(16.)
        .child(icon(&icons::COMBINE,20.).color(p.primary))
        .child(caption("How the files merge: every selected file is parsed together in one background pass and merged into a single bundle. Master items and ledgers are matched with DayBook invoice lines, duplicates are resolved, and you review the merged result before anything is written.")
            .w(inner-64.).font(TextStyle::new(12.,400.).lh(16.)).wrap()));
    let ready = state.picker.is_none() && state.paths.iter().all(|p| !p.text.trim().is_empty());
    let status = if state.picker.is_some() {
        "Choosing files…".into()
    } else if count == 0 {
        "No files selected yet.".into()
    } else if !ready {
        "Select Master and DayBook XML files.".into()
    } else {
        format!("{count} files")
    };
    let action = if ready {
        control(p, "parse", "Parse files", move |s, tx| {
            let Page::Open(session, ..) = &s.page else {
                return;
            };
            let files = s
                .shell
                .migration
                .paths
                .iter()
                .map(|v| std::path::PathBuf::from(v.text.trim()))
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
        })
    } else {
        col()
            .role("button")
            .label("Parse files · disabled")
            .opacity(0.5)
            .inert()
    };
    let mut footer = if width < 400. {
        col()
    } else {
        row().center_y()
    };
    footer = footer
        .px(13.)
        .py(9.)
        .gap(12.)
        .w(width)
        .radius(16.)
        .border(1., p.border)
        .fill(p.background)
        .child(
            control(
                p,
                "manual-xml",
                "Enter Master and DayBook paths",
                |s, tx| {
                    s.shell.migration.manual = true;
                    tx.focus_when_shown("xml-0", true);
                },
            )
            .child(
                caption(status)
                    .color(p.muted_foreground)
                    .w(if width < 400. {
                        width - 26.
                    } else {
                        width - 161.
                    })
                    .wrap(),
            ),
        )
        .child(
            glass::primary(action, p)
                .size(123., 36.)
                .center()
                .radius(12.)
                .child(
                    row()
                        .center_y()
                        .gap(6.)
                        .child(icon(&icons::PLAY, 16.).color(p.primary_foreground))
                        .child(
                            caption("Parse files")
                                .font(TextStyle::new(14., 600.))
                                .color(p.primary_foreground),
                        ),
                ),
        );
    el.child(col().gap(16.).child(card).child(footer))
}
