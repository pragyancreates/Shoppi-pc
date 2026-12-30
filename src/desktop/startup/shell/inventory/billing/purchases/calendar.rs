use super::super::super::super::{control, icons};
use super::*;
use rune::{TextStyle, col, icon, row};

pub(super) fn key(field: usize) -> &'static str {
    ["po-date-0", "po-date-1", "po-date"][field]
}

fn set(s: &mut Startup, tx: &mut Tx, field: usize, text: &str) {
    let po = &mut s.shell.po;
    if field == 2 {
        po.due = TextEdit::new(text);
        po.date_dirty = false;
    } else {
        po.list.dates[field] = Some(TextEdit::new(text));
        po.list.page[0] = 0;
    }
    po.calendar = None;
    if field == 2 {
        if text.is_empty() { s.shell.motion.effects[1] = None; }
        else { s.effect(1, "expected", tx); }
    }
    tx.focus_when_shown(key(field), true);
}

pub(super) fn trigger(p: &theme::Palette, field: usize, cue: Option<El>) -> El {
    let name = [
        "Choose start date",
        "Choose end date",
        "Choose expected delivery",
    ][field];
    control(p, &format!("calendar-{field}"), name, move |s, tx| {
        let Page::Open(session, i, ..) = &s.page else {
            return;
        };
        let id = s.companies[*i].id;
        let po = &mut s.shell.po;
        if po.calendar.is_some_and(|c| c.0 == field) {
            po.calendar = None;
            return;
        }
        let value = if field == 2 {
            po.due.text.as_str()
        } else {
            po.list.dates[field]
                .as_ref()
                .map_or("", |e| e.text.as_str())
        };
        let Some(date) = session
            .order_filter_date(id, value)
            .ok()
            .filter(|d| !d.is_empty())
            .or_else(|| session.draft_defaults(id).ok().map(|d| d.0))
        else {
            return;
        };
        let (Ok(year), Ok(month)) = (date[..4].parse::<i32>(), date[5..7].parse::<i32>()) else {
            return;
        };
        po.calendar = Some((field, year * 12 + month - 1));
        tx.focus_when_shown("calendar-today", true);
        tx.scroll_into_view("calendar-today");
    })
    .size(24., 24.)
    .radius(8.)
    .center()
    .hover(p.muted)
    .child(cue.unwrap_or_else(|| icon(&icons::CALENDAR, 14.)))
}

pub(super) fn view(p: &theme::Palette, field: usize, index: i32, width: f32) -> El {
    let w = width.min(310.);
    let (year, month) = (index / 12, index % 12 + 1);
    let days = match month {
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => 31,
    };
    // Gregorian weekday of the first of the selected month, Sunday first.
    let y = year - i32::from(month <= 2);
    let offset = (y + y / 4 - y / 100
        + y / 400
        + [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][month as usize - 1]
        + 1)
        % 7;
    let step = |by: i32, name: &str| {
        control(p, name, name, move |s, _| {
            s.shell.po.calendar = Some((field, index + by))
        })
        .disabled(!(12..120000).contains(&(index + by)))
        .size(30., 30.)
        .center()
        .radius(8.)
        .hover(p.muted)
        .child(caption(if by < 0 { "‹" } else { "›" }))
    };
    let mut grid = col()
        .role("group")
        .label("Choose date")
        .w(w)
        .padding(8.)
        .fill(p.card)
        .border(1., p.border)
        .radius(12.)
        .child(
            row()
                .center_y()
                .child(step(-1, "Previous month"))
                .child(
                    col()
                        .w(w - 78.)
                        .center()
                        .child(caption(format!("{month:02} / {year:04}"))),
                )
                .child(step(1, "Next month")),
        );
    let cell = (w - 18.) / 7.;
    let mut labels = row();
    for day in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] {
        labels = labels.child(
            col().size(cell, 24.).center().child(
                caption(day)
                    .font(TextStyle::new(12., 500.))
                    .color(p.muted_foreground),
            ),
        );
    }
    grid = grid.child(labels);
    for week in 0..(offset + days + 6) / 7 {
        let mut line = row();
        for col_index in 0..7 {
            let n = week * 7 + col_index - offset + 1;
            let date = format!("{n:02}-{month:02}-{year:04}");
            line = line.child(if (1..=days).contains(&n) {
                control(p, &format!("day-{n}"), &date.clone(), move |s, tx| {
                    set(s, tx, field, &date)
                })
                .size(cell, 30.)
                .radius(8.)
                .hover(p.muted)
                .center()
                .child(caption(n.to_string()))
            } else {
                col().size(cell, 30.)
            });
        }
        grid = grid.child(line);
    }
    grid.child(
        row()
            .child(
                control(p, "calendar-clear", "Clear date", move |s, tx| {
                    set(s, tx, field, "")
                })
                .size((w - 18.) / 2., 32.)
                .center()
                .child(caption("Clear").color(p.primary)),
            )
            .child(
                control(p, "calendar-today", "Today", move |s, tx| {
                    if let Page::Open(session, i, ..) = &s.page
                        && let Ok((today, _)) = session.draft_defaults(s.companies[*i].id)
                    {
                        set(s, tx, field, &today);
                    }
                })
                .size((w - 18.) / 2., 32.)
                .center()
                .child(caption("Today").color(p.primary)),
            ),
    )
}
