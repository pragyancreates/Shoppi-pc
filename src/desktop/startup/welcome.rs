use super::{El, Page, Startup, Tx, col, text, theme};
use rune::{Color, Icon, TextStyle, icon, oklch_mapped as ink};
use std::{cell::Cell, f32::consts::TAU, path::PathBuf};

pub(super) enum Layout {
    Compact,
    Wide(f32, El),
}

pub(super) struct Scene {
    eligible: bool,
    dropped: [Option<(f32, f32)>; 20],
    held: Option<usize>,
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
            dropped: [None; 20],
            held: None,
            marker,
            drift: 0.,
            gathering: None,
            elapsed: if eligible { 0. } else { 1100. },
            last: None,
            running: Cell::new(false),
        }
    }

    pub fn change(&mut self, from: &Page, to: &Page, tx: &mut Tx) {
        self.running.set(false);
        self.held = None;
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
            self.elapsed = 1100.;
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
                self.elapsed = 1100.;
            }
            return false;
        }
        let now = tx.clock();
        if let Some(start) = self.gathering {
            self.elapsed = ((now - start) * 1000.) as f32;
            if self.elapsed >= 1099.9 {
                self.elapsed = 1100.;
                self.gathering = None;
                self.running.set(false);
            }
        } else if let Some(prev) = self.last.replace(now) {
            self.drift += (now - prev).min(0.05) as f32;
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
            .set(!reduced && focused && self.elapsed < 1100.);
        let ms = if reduced { 1100. } else { self.elapsed };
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
        item.cursor(if self.held == Some(id) {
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
            match drag.phase {
                rune::Phase::Down => {
                    scene.held = Some(id);
                    drag.data_xy = [x, y];
                }
                rune::Phase::Move => {}
                rune::Phase::Up => scene.held = None,
            }
            // Use window travel from the original grab, independent of redraws.
            // Store fractions so drops survive resizing and the final gathering.
            let margin = if id < 4 { 0.09 } else { 0.065 };
            scene.dropped[id] = Some((
                ((drag.data_xy[0] + drag.dx) / w).clamp(margin, 1. - margin),
                ((drag.data_xy[1] + drag.dy) / h).clamp(0.19, 0.87),
            ));
            tx.instant();
        })
    }

    fn pose(
        &self,
        index: usize,
        (w, h): (f32, f32),
        (x, y, angle): (f32, f32, f32),
        (tx, ty): (f32, f32),
        progress: f32,
    ) -> (f32, f32, f32) {
        let phase = index as f32;
        let a = phase * 2.4 + TAU * self.drift / (5. + (phase * 1.7) % 3.);
        let ox = x * w / 100. + (2. + phase % 4.) * a.cos();
        let oy = y * h / 100. + (4. + phase % 5.) * a.sin();
        let (ox, oy) = self.dropped[index].map_or((ox, oy), |(x, y)| (x * w, y * h));
        let left = 1. - progress;
        (
            tx + (ox - tx) * left,
            ty + (oy - ty) * left - 0.12 * h * progress * left,
            angle.to_radians() * left,
        )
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

fn artwork(width: f32, height: f32, scene: &Scene, ms: f32) -> El {
    let w = width.min(height * 1.22);
    let h = w * 0.81;
    let top = (height - h) / 2.;
    let left = (width - w) / 2.;
    let green = ink(0.37, 0.079, 163.);
    let drift = 0.045 * (TAU * scene.drift / 14.).sin() * (1. - ease(ms, 0., 800.));
    let mut art = col().size(w, h).role("img").label("Organize your shop");
    let size = w * 0.155;
    for (i, (shape, start, end, finish)) in [
        (&PARCEL, (22., 34., -12.), 15., 400.),
        (&VAN, (45., 69., 6.), 36., 760.),
        (&TAG, (74., 25., 15.), 57., 725.),
        (&PAPER, (86., 62., -9.), 74., 800.),
    ]
    .into_iter()
    .enumerate()
    {
        let p = if i == 1 {
            0.86 * ease(ms, 120., 460.) + 0.14 * ease(ms, 460., finish)
        } else {
            ease(ms, 120., finish)
        };
        let (mut x, y, mut angle) = scene.pose(i, (w, h), start, (w * end / 100., h * 0.49), p);
        let beat = (p * TAU).sin() * (1. - p);
        let mut object = col().size(size, size).child(icon(shape, size).color(green));
        match i {
            1 => {
                x -= w * 0.009 * (ease(ms, 470., 625.) - ease(ms, 625., 760.));
                if p > 0. && p < 1. {
                    for axle in [0.46, 0.87] {
                        object = object.child(
                            col()
                                .size(size * 0.018, size * 0.102)
                                .fill(green)
                                .rotate(p * TAU)
                                .absolute(size * (axle - 0.009), size * 0.589),
                        );
                    }
                }
            }
            2 => angle += beat * 0.42,
            3 => object = object.scale_xy(1., 1. - 0.35 * (p * TAU / 2.).sin()),
            _ => {}
        }
        art = art.child(
            scene
                .piece(object, i, (x, y), (w, h), ms)
                .rotate(angle)
                .absolute(x - size / 2., y - size / 2.),
        );
    }
    art = letters(art, w, h, scene, ms);
    col()
        .size(width, height)
        .clip_rounded(0.)
        .linear_gradient(
            0.85,
            [(0., ink(0.89, 0.065, 155.)), (1., ink(0.985, 0.018, 95.))],
        )
        .child(
            col()
                .size(width, height)
                .radial_gradient(
                    [0.04 + drift, 0.],
                    width * 0.67,
                    [
                        (0., ink(0.32, 0.08, 158.)),
                        (0.2, ink(0.48, 0.12, 157.)),
                        (0.55, ink(0.77, 0.12, 156.).alpha(0.48)),
                        (1., green.alpha(0.)),
                    ],
                )
                .absolute(0., 0.),
        )
        .child(art.absolute(left, top))
        .child(
            text("Shoppi")
                .font(TextStyle::new(26., 900.))
                .color(Color::WHITE)
                .absolute(width * 0.055, 24.),
        )
}

fn letters(mut art: El, w: f32, h: f32, scene: &Scene, ms: f32) -> El {
    const ROMAN: &str = "Organize your";
    const ITALIC: &str = "shop";
    // Same two runs and Fraunces styling as the original sign-in artwork.
    let font = |size| {
        TextStyle {
            size,
            ..theme::DISPLAY
        }
        .lh(size * 1.03)
        .tracking(-size * 0.035)
    };
    let origins = [
        (8., 45., -9.),
        (19., 57., 11.),
        (34., 23., -14.),
        (36., 44., 8.),
        (47., 30., -9.),
        (52., 50., 10.),
        (61., 23., -8.),
        (89., 30., 13.),
        (8., 77., 8.),
        (20., 85., -11.),
        (29., 65., 13.),
        (34., 82., -7.),
        (54., 83., -13.),
        (68., 69., 8.),
        (77., 81., -5.),
        (91., 85., 10.),
    ];
    let mut em = (w * 0.122).min(98.);
    for _ in 0..2 {
        em *= (w * 0.82 / rune::text::advance(ROMAN, font(em)).max(1.)).min(1.);
    }
    let style = font(em);
    let black = ink(0.2, 0.012, 155.);
    let letters = ROMAN
        .char_indices()
        .filter(|(_, c)| *c != ' ')
        .map(|(j, c)| (j, c, false))
        .chain(ITALIC.char_indices().map(|(j, c)| (j, c, true)));
    for (i, (byte, ch, italic)) in letters.enumerate() {
        let (run, face) = if italic {
            (ITALIC, style.italic())
        } else {
            (ROMAN, style)
        };
        let at = |index| rune::text::measure_byte_x_with(run, index, face, Default::default());
        let cursor = w * 0.085 + at(byte);
        let advance = at(byte + ch.len_utf8()) - at(byte);
        let delay = if italic {
            650. + (i - 12) as f32 * 32.
        } else if i >= 8 {
            410. + (i - 8) as f32 * 7.
        } else {
            250. + i as f32 * 21.
        };
        let p = ease(ms, delay, delay + if italic { 204. } else { 219. });
        let (mut x, mut y, a) = scene.pose(
            i + 4,
            (w, h),
            origins[i],
            (
                cursor + advance / 2.,
                h * 0.695 + if italic { em * 1.03 } else { 0. },
            ),
            p,
        );
        // Give “your” a lower path across the baseline while “Organize”
        // descends. The runs meet only as the final word starts to land.
        if i == 0 {
            // Sweep the O around the parcel's left side before it reaches the baseline.
            x = (x - w * 0.13 * p * (1. - p)).max(em * 0.46);
            y += h * 0.33 * p * (1. - p);
        }
        if italic {
            y += h * 0.27 * p * (1. - p);
        }
        if (8..12).contains(&i) {
            y += h * 0.49 * p * (1. - p);
        }
        let letter = text((if ch == 'i' { 'ı' } else { ch }).to_string())
            .font(face)
            .color(if italic { ink(0.48, 0.14, 155.) } else { black })
            .a11y_hidden();
        let hit = advance.max(28.);
        let mut group = col()
            .size(hit, em * 1.03)
            .child(letter.absolute((hit - advance) / 2., 0.));
        if i == 5 {
            let drop = ease(ms, 950., 1030.);
            let bounce = ease(ms, 1030., 1060.) - ease(ms, 1060., 1100.);
            let dy = em * (0.34 + 0.2 * (1. - drop) + 0.045 * bounce);
            let radius = em * 0.067;
            group = group.child(
                col()
                    .size(radius * 2., radius * 2.)
                    .radius(radius)
                    .fill(black)
                    .a11y_hidden()
                    .absolute(hit / 2. - radius, em * 0.515 - radius - dy),
            );
        }
        let scale = 0.79 + 0.21 * p;
        art = art.child(
            scene
                .piece(group, i + 4, (x, y), (w, h), ms)
                .rotate(a)
                .scale(scale)
                .absolute(x - hit / 2., y - em * 0.515),
        );
    }
    art
}
