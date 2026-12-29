use super::{El, Page, Startup, Tx, col, text, theme};
use rune::{Color, Icon, TextStyle, icon, oklch_mapped as ink};
use std::{cell::Cell, f32::consts::TAU, path::PathBuf};

mod motion;
const GATHER_MS: f32 = 720.;

pub(super) enum Layout {
    Compact,
    Wide(f32, El),
}

pub(super) struct Scene {
    eligible: bool,
    field: Box<motion::Field>,
    marker: Option<PathBuf>,
    drift: f32,
    gathering: Option<f64>,
    elapsed: f32,
    last: Option<f64>,
    running: Cell<bool>,
}

impl Scene {
    pub fn new(empty: bool, marker: Option<PathBuf>) -> Self {
        if !empty && let Some(path) = &marker {
            let _ = std::fs::create_dir_all(path);
        }
        let eligible = empty && marker.as_ref().is_none_or(|p| !p.exists());
        Self {
            eligible,
            field: Box::new(motion::Field::new()),
            marker,
            drift: 0.,
            gathering: None,
            elapsed: if eligible { 0. } else { GATHER_MS },
            last: None,
            running: Cell::new(false),
        }
    }

    pub fn change(&mut self, from: &Page, to: &Page, tx: &mut Tx) {
        self.running.set(false);
        self.field.held = None;
        self.last = None;
        if !self.eligible {
            return;
        }
        // This scene owns every interpolated position. A second layout spring
        // would continue moving the letters and ghost the form after Back.
        tx.settle();
        if matches!((from, to), (Page::Create, Page::Offline))
            && self.elapsed == 0.
            && self.gathering.is_none()
        {
            if let Some(path) = &self.marker {
                let _ = std::fs::create_dir_all(path);
            }
            self.gathering = Some(tx.clock());
            self.running.set(true);
            tx.wake_at(tx.clock() + 1. / 60.);
        } else if self.gathering.take().is_some() {
            self.elapsed = GATHER_MS;
        }
        if !matches!(
            to,
            Page::Create | Page::Cloud | Page::Offline | Page::Recovery(..)
        ) {
            self.eligible = false;
        }
    }

    pub fn needs_wake(&self) -> bool {
        self.running.get() && self.last.is_none() && self.gathering.is_none()
    }

    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        if !self.running.get() {
            self.last = None;
            if self.gathering.take().is_some() {
                self.elapsed = GATHER_MS;
            }
            return false;
        }
        let now = tx.clock();
        if let Some(start) = self.gathering {
            self.elapsed = ((now - start) * 1000.) as f32;
            if self.elapsed >= GATHER_MS - 0.1 {
                self.elapsed = GATHER_MS;
                self.gathering = None;
                self.running.set(false);
            }
        } else if let Some(prev) = self.last.replace(now) {
            let seconds = (now - prev).clamp(0., 0.06) as f32;
            self.drift += seconds;
            self.field.advance(self.drift * 0.5, seconds);
        }
        tx.instant();
        if self.running.get() {
            tx.wake_at(now + 1. / 60.);
        }
        true
    }

    pub fn layout(
        &self,
        page: &Page,
        w: f32,
        h: f32,
        reduced: bool,
        focused: bool,
    ) -> Option<Layout> {
        self.running.set(false);
        if !self.eligible || matches!(page, Page::Cloud) {
            return None;
        }
        if w < 840. || h < 440. {
            return Some(Layout::Compact);
        }
        let width = (w * 0.55).min(w - 390.);
        self.running
            .set(!reduced && focused && self.elapsed < GATHER_MS);
        let ms = if reduced { GATHER_MS } else { self.elapsed };
        Some(Layout::Wide(width, artwork(width, h, self, ms)))
    }
}

fn ease(ms: f32, start: f32, end: f32) -> f32 {
    let x = ((ms - start) / (end - start)).clamp(0., 1.);
    x * x * (3. - 2. * x)
}

impl Scene {
    fn piece(&self, item: El, id: usize, (x, y): (f32, f32), (w, h): (f32, f32), ms: f32) -> El {
        let item = item.key(format!("welcome-{id}")).a11y_hidden();
        if ms > 0. || self.gathering.is_some() {
            return item;
        }
        item.cursor(if self.field.held == Some(id) {
            rune::Cursor::Grabbing
        } else {
            rune::Cursor::Grab
        })
        .on_drag(move |s: &mut Startup, drag, tx| {
            let scene = &mut s.welcome;
            if !matches!(s.page, Page::Create)
                || scene.gathering.is_some()
                || scene.elapsed > 0.
                || s.system_still.get()
            {
                return;
            }
            let field = &mut scene.field;
            if matches!(drag.phase, rune::Phase::Down) {
                field.grab(id);
                drag.data_xy = [x, y];
            }
            if field.held != Some(id) {
                return;
            }
            field.move_to(
                id,
                [
                    (drag.data_xy[0] + drag.dx) / w,
                    (drag.data_xy[1] + drag.dy) / h,
                ],
                drag.dx.hypot(drag.dy),
            );
            if matches!(drag.phase, rune::Phase::Up) {
                field.release(
                    id,
                    if drag.cancelled || drag.escaped {
                        [0.; 2]
                    } else {
                        drag.velocity
                    },
                );
            }
            tx.instant();
        })
    }
}

macro_rules! outline {
    ($name:ident,$path:literal) => {
        const $name: Icon = Icon::svg(stringify!($name),concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="none" stroke="currentColor" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"><path d=""#,
            $path,r#""/></svg>"#));
    }
}
outline!(
    PARCEL,
    "M18 34L50 19 82 34V66L50 81 18 66Z M18 34L50 49 82 34M50 49V81M34 42L66 26M34 42v6l3 1v-6"
);
outline!(
    VAN,
    "M5 36H25M1 45H20M1 54H21M31 63H39M53 63H74V31Q74 28 71 28H34Q31 28 31 31V63M74 37H86L97 51V63H94M74 63H80M39 64a7 7 0 1 0 14 0a7 7 0 1 0-14 0M80 64a7 7 0 1 0 14 0a7 7 0 1 0-14 0"
);
outline!(
    TAG,
    "M24 54L52 25Q79 15 77 42L76 48 47 78Q44 81 40 77L24 62Q20 58 24 54Z M59 35a4 4 0 1 0 8 0a4 4 0 1 0-8 0"
);
outline!(
    PAPER,
    "M24 81V25Q24 19 30 19H70Q76 19 76 25V81L67 75 58 81 50 75 42 81 33 75Z M37 35H63M37 46H63M37 57H54"
);

outline!(
    BARCODE,
    "M15 33V19H30 M70 19H85V33 M85 67V81H70 M30 81H15V67 M26 31V68 M35 31V68 M40 31V68 M49 31V68 M59 31V68 M64 31V68 M74 31V68"
);
outline!(
    BASKET,
    "M13 43H87L78 78Q77 82 72 82H28Q23 82 22 78Z M27 43L43 19M73 43L57 19 M36 55L38 70 M50 55V70 M64 55L62 70"
);
outline!(
    BAG,
    "M23 33H77L83 81Q83 86 77 86H23Q17 86 17 81Z M37 43V25A13 13 0 0 1 63 25V43 M34 51Q50 70 66 51"
);
outline!(
    COIN,
    "M84 50A34 34 0 1 1 16 50A34 34 0 1 1 84 50 M37 32H64 M37 41H64 M42 32C60 32 60 52 41 52H38L57 71"
);

// Match the prototype's local font stack without distributing the user's fonts.
static FLOATING: std::sync::LazyLock<&'static str> = std::sync::LazyLock::new(|| {
    ["Bookman Old Style", "URW Bookman", "Bookman"]
        .into_iter()
        .find(|family| rune::text::family_maps(family, 'O') == Some(true))
        .unwrap_or("Fraunces")
});

fn artwork(w: f32, h: f32, scene: &Scene, ms: f32) -> El {
    scene.field.size.set([w, h]);
    let unit = w.min(h * 1.22);
    let green = ink(0.37, 0.079, 163.);
    let p = ease(ms, 0., GATHER_MS);
    let mut art = col()
        .size(w, h)
        .role("img")
        .label("Organize your shop")
        .on_pointer_move(move |s: &mut Startup, point| {
            if s.welcome.eligible && s.welcome.elapsed == 0. {
                s.welcome.field.pointer = [
                    (point.x / w - 0.5).clamp(-0.5, 0.5),
                    (point.y / h - 0.5).clamp(-0.5, 0.5),
                ];
            }
        });
    let size = unit * 0.155;
    for (id, shape, end) in [
        (0, &PARCEL, 0.15),
        (1, &VAN, 0.36),
        (2, &TAG, 0.57),
        (3, &PAPER, 0.74),
        (20, &BARCODE, 0.57),
        (21, &BASKET, 0.15),
        (22, &BAG, 0.36),
        (23, &COIN, 0.74),
    ] {
        if id >= 20 && p >= 1. {
            continue;
        }
        let target = (w * 0.5 + unit * (end - 0.5), h * 0.5 - unit * 0.008);
        let (x, y, mut angle, mut scale) = scene.field.pose(id, scene.drift * 0.5, target, p);
        if id == 2 {
            angle += 0.28 * (p * TAU).sin() * (1. - p)
        }
        if id >= 20 {
            scale -= 0.99 * p
        }
        let object = col().size(size, size).child(icon(shape, size).color(green));
        art = art.child(
            scene
                .piece(object, id, (x, y), (w, h), ms)
                .opacity(if id >= 20 {
                    (scale * 1.7 - 0.03).clamp(0., 1.)
                } else {
                    1.
                })
                .rotate(angle)
                .scale(scale)
                .absolute(x - size * 0.5, y - size * 0.5),
        );
    }
    art = letters(art, w, h, scene, ms);
    // Fade the wave offsets to zero as the pieces settle, so the final
    // illustration is stable regardless of the point of activation.
    let wave = |period: f32| (TAU * scene.drift / period).sin() * (1. - p);
    let (a, b, c) = (wave(15.), wave(11.), wave(19.));
    let mut panel = col()
        .size(w, h)
        .clip_rounded(0.)
        .linear_gradient(
            0.85,
            [(0., ink(0.89, 0.065, 155.)), (1., ink(0.985, 0.018, 95.))],
        )
        .child(
            col()
                .size(w, h)
                .radial_gradient(
                    [0.04 + a * 0.045, b * 0.04],
                    w * (0.67 + b * 0.065),
                    [
                        (0., ink(0.32, 0.08, 158.)),
                        (0.2, ink(0.48, 0.12, 157.)),
                        (0.55, ink(0.77, 0.12, 156.).alpha(0.48)),
                        (1., green.alpha(0.)),
                    ],
                )
                .absolute(0., 0.),
        );
    for (center, radius, alpha) in [
        ([0.27 + b * 0.085, 0.18 - a * 0.06], 0.42, 0.16),
        ([0.98 - c * 0.075, 0.98 + b * 0.06], 0.61, 0.46),
    ] {
        let tint = ink(0.72, 0.128, 161.);
        panel = panel.child(
            col()
                .size(w, h)
                .radial_gradient(
                    center,
                    w * radius,
                    [(0., tint.alpha(alpha)), (1., tint.alpha(0.))],
                )
                .absolute(0., 0.),
        )
    }
    if p < 1. {
        for (ch, x, y, tilt) in [("O", 0.61, -0.07, 0.29), ("s", -0.045, 0.64, -0.32)] {
            panel = panel.child(
                text(ch)
                    .key(format!("backdrop-{ch}"))
                    .font(
                        TextStyle::new(unit * 0.58, 540.)
                            .family(rune::Family::Named("Fraunces"))
                            .italic(),
                    )
                    .color(green.alpha(0.065 * (1. - p)))
                    .rotate(tilt)
                    .a11y_hidden()
                    .absolute(w * x, h * y),
            );
        }
    }
    panel.child(art.absolute(0., 0.)).child(
        text("Shoppi")
            .font(TextStyle::new(26., 900.))
            .color(Color::WHITE)
            .absolute(w * 0.055, 24.),
    )
}

fn letters(mut art: El, w: f32, h: f32, scene: &Scene, ms: f32) -> El {
    const ROMAN: &str = "Organize your";
    const ITALIC: &str = "shop";
    let unit = w.min(h * 1.22);
    let font = |size| {
        TextStyle {
            size,
            ..theme::DISPLAY
        }
        .lh(size * 1.03)
        .tracking(-size * 0.035)
    };
    let base = (unit * 0.122).min(98.);
    let mut em = base;
    for _ in 0..2 {
        em *= (unit * 0.82 / rune::text::advance(ROMAN, font(em)).max(1.)).min(1.);
    }
    let style = font(em);
    let p = ease(ms, 0., GATHER_MS);
    let mix = ease(ms, GATHER_MS * 0.35, GATHER_MS * 0.9);
    let letters = ROMAN
        .char_indices()
        .filter(|(_, c)| *c != ' ')
        .map(|(j, c)| (j, c, false))
        .chain(ITALIC.char_indices().map(|(j, c)| (j, c, true)));
    for (i, (byte, ch, italic)) in letters.enumerate() {
        let (run, face, color) = if italic {
            (ITALIC, style.italic(), ink(0.48, 0.14, 155.))
        } else {
            (ROMAN, style, ink(0.2, 0.012, 155.))
        };
        let at = |j| rune::text::measure_byte_x_with(run, j, face, Default::default());
        let cursor = w * 0.5 - unit * 0.415 + at(byte);
        let advance = at(byte + ch.len_utf8()) - at(byte);
        let target = (
            cursor + advance / 2.,
            h * 0.5 + unit * 0.158 + if italic { em * 1.03 } else { 0. },
        );
        let id = i + 4;
        let (x, y, angle, scale) = scene.field.pose(id, scene.drift * 0.5, target, p);
        let hit = advance.max(28.);
        let mut group = col().size(hit, em * 1.03);
        let label = ch.to_string();
        if mix < 1. {
            let loose = TextStyle::new(base, 460.)
                .family(rune::Family::Named(*FLOATING))
                .lh(base * 1.03)
                .tracking(-base * 0.035);
            let loose = if italic { loose.italic() } else { loose };
            let width = rune::text::advance(&label, loose);
            group = group.child(
                text(label.clone())
                    .font(loose)
                    .color(color)
                    .a11y_hidden()
                    .opacity(1. - mix)
                    .scale(1. - 0.13 * mix)
                    .absolute((hit - width) * 0.5, (em - base) * 0.515),
            );
        }
        if mix > 0. {
            group = group.child(
                text(label)
                    .font(face)
                    .color(color)
                    .a11y_hidden()
                    .opacity(mix)
                    .scale(0.87 + 0.13 * mix)
                    .absolute((hit - advance) * 0.5, 0.),
            );
        }
        art = art.child(
            scene
                .piece(group, id, (x, y), (w, h), ms)
                .rotate(angle)
                .scale(scale)
                .absolute(x - hit / 2., y - em * 0.515),
        );
    }
    art
}
