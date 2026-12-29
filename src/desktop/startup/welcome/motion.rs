//! Coordinates are fractions of the artwork panel. Integrate in seconds and
//! use logical points for separation so wide and tall panels stay usable.
use std::cell::Cell;

const COUNT: usize = 24;
// Four main objects, 16 letters in reading order, four secondary objects.
// Center x/y, rotation in degrees and scale relative to the gathered size.
const START: [(f32, f32, f32, f32); COUNT] = [
    (0.16, 0.53, -13.0, 1.17),
    (0.56, 0.61, 5.0, 1.15),
    (0.84, 0.19, 12.0, 1.26),
    (0.86, 0.59, -12.0, 1.06),
    (0.16, 0.32, -11.0, 1.83),
    (0.34, 0.21, 12.0, 0.99),
    (0.48, 0.3, -13.0, 1.38),
    (0.37, 0.46, 8.0, 1.02),
    (0.64, 0.16, -8.0, 0.95),
    (0.56, 0.47, 9.0, 0.91),
    (0.74, 0.36, 10.0, 1.47),
    (0.91, 0.45, -14.0, 0.95),
    (0.12, 0.71, 8.0, 1.22),
    (0.23, 0.84, -11.0, 0.92),
    (0.33, 0.65, 10.0, 1.03),
    (0.42, 0.77, -7.0, 0.8),
    (0.57, 0.81, -11.0, 1.63),
    (0.73, 0.72, 10.0, 1.3),
    (0.77, 0.86, -9.0, 0.93),
    (0.9, 0.79, 12.0, 1.14),
    (0.44, 0.1, 12.0, 0.77),
    (0.32, 0.35, -12.0, 0.76),
    (0.69, 0.51, 12.0, 0.78),
    (0.41, 0.91, -10.0, 0.68),
];

#[derive(Clone, Copy)]
struct Body {
    pos: [f32; 2],
    velocity: [f32; 2],
    direction: [f32; 2],
    returning: Option<([f32; 2], f32)>,
    press: f32,
    spring: f32,
    tilt: f32,
    spin: f32,
    moved: bool,
}

impl Body {
    fn radius(i: usize, unit: f32) -> f32 {
        let factor = if (4..20).contains(&i) { 0.046 } else { 0.074 };
        (unit * factor * START[i].3).clamp(16., unit * 0.115)
    }

    fn steer(&mut self, i: usize, others: &[Body; COUNT], size: [f32; 2], time: f32) -> [f32; 2] {
        let unit = size[0].min(size[1]);
        let radius = Self::radius(i, unit);
        let phase = i as f32;
        let angle = 2.4 * phase
            + 0.61
            + 0.38 * (time * (0.23 + (i % 4) as f32 * 0.041) + phase * 2.41).sin();
        let speed = 0.5 * unit * (0.036 + (i * 13 % 11) as f32 * 0.0026);
        let mut flow = if i == 10 {
            [-1., 0.18 * (time * 0.51).sin()]
        } else {
            [angle.cos(), angle.sin()]
        };
        for k in 0..2 {
            let pad = (radius + unit * 0.052) / size[k];
            let lower = if k == 1 { pad.max(0.135) } else { pad };
            let heading = flow[k] * self.direction[k];
            if (self.pos[k] < lower && heading < 0.) || (self.pos[k] > 1. - pad && heading > 0.) {
                self.direction[k] *= -1.;
            }
            flow[k] *= speed * self.direction[k];
        }
        for (j, other) in others.iter().enumerate() {
            if i == j {
                continue;
            }
            let x = (self.pos[0] - other.pos[0]) * size[0];
            let y = (self.pos[1] - other.pos[1]) * size[1];
            let space = radius + Self::radius(j, unit) + unit * 0.025;
            if x.abs() > space || y.abs() > space {
                continue;
            }
            let distance = x.hypot(y).max(0.01);
            let force = (space - distance).max(0.) * 3.8 / distance;
            let side = if (i + j) % 2 == 0 { -0.49 } else { 0.49 };
            flow[0] += (x - side * y) * force;
            flow[1] += (y + side * x) * force;
        }
        if self.pos[0] < 0.27 && self.pos[1] < 0.15 {
            flow[1] += speed * 1.8
        }
        [flow[0] / size[0], flow[1] / size[1]]
    }

    fn step(&mut self, dt: f32, held: bool, flow: Option<[f32; 2]>, margin: [f32; 2]) {
        let down = held && !self.moved;
        let goal = if down {
            0.78
        } else if held {
            1.055
        } else {
            1.
        };
        let damping = if down { 30. } else { 24. };
        self.spring += (530. * (goal - self.press) - damping * self.spring) * dt;
        self.press += self.spring * dt;
        self.spin += (-72. * self.tilt - 12. * self.spin) * dt;
        self.tilt += self.spin * dt;
        if held {
            return;
        }
        // A single impact replaces free flight with a critically damped
        // return on both axes. No opposite-wall bounce, even at a corner.
        if let Some((target, age)) = self.returning {
            for k in 0..2 {
                self.velocity[k] +=
                    ((target[k] - self.pos[k]) * 8.5 * 8.5 - 17. * self.velocity[k]) * dt;
                self.pos[k] += self.velocity[k] * dt;
            }
            self.returning = if age + dt >= 1.05 {
                self.velocity = [0.; 2];
                None
            } else {
                Some((target, age + dt))
            };
            return;
        }
        let mut hit = [false; 2];
        for k in 0..2 {
            let x = self.pos[k];
            let lower = if k == 1 {
                margin[k].max(0.1)
            } else {
                margin[k]
            };
            let delta = x.clamp(lower, 1. - margin[k]) - x;
            let before = self.velocity[k];
            let drag = if flow.is_some() { 3.7 } else { 1.55 };
            self.velocity[k] += (46. * delta + drag * (flow.map_or(0., |f| f[k]) - before)) * dt;
            self.pos[k] += self.velocity[k] * dt;
            let wall = if k == 0 { 0.19 } else { 0.20 };
            hit[k] = self.pos[k] < -wall
                || self.pos[k] > 1. + wall
                || (delta * before < 0. && delta * self.velocity[k] >= 0.);
        }
        if hit[0] || hit[1] {
            let mut target = [0.; 2];
            for k in 0..2 {
                if hit[k] {
                    target[k] = if self.pos[k] < 0.5 { 0.27 } else { 0.73 };
                    self.velocity[k] = (target[k] - self.pos[k]).signum()
                        * (self.velocity[k].abs() * 0.39).min(1.8);
                } else {
                    target[k] = (self.pos[k] + 0.09 * self.velocity[k]).clamp(0.18, 0.82);
                    self.velocity[k] = (self.velocity[k] * 0.25).clamp(-0.6, 0.6);
                }
            }
            self.returning = Some((target, 0.));
            self.spin *= 0.35;
        }
    }
}

pub(super) struct Field {
    bodies: [Body; COUNT],
    pub size: Cell<[f32; 2]>,
    pub pointer: [f32; 2],
    pub held: Option<usize>,
}
impl Field {
    pub fn new() -> Self {
        Self {
            bodies: START.map(|(x, y, _, _)| Body {
                pos: [x, y],
                velocity: [0.; 2],
                direction: [1.; 2],
                returning: None,
                press: 1.,
                spring: 0.,
                tilt: 0.,
                spin: 0.,
                moved: false,
            }),
            size: Cell::new([660., 800.]),
            pointer: [0.; 2],
            held: None,
        }
    }
    pub fn advance(&mut self, time: f32, seconds: f32) {
        let size = self.size.get();
        let unit = size[0].min(size[1]);
        let previous = self.bodies;
        let steps = (seconds * 120.).ceil().max(1.) as usize;
        for (i, b) in self.bodies.iter_mut().enumerate() {
            let held = self.held == Some(i);
            let speed = (b.velocity[0] * size[0]).hypot(b.velocity[1] * size[1]);
            let flow = (!held && b.returning.is_none() && speed < unit * 0.32)
                .then(|| b.steer(i, &previous, size, time));
            let edge = Body::radius(i, unit) + 6.;
            for _ in 0..steps {
                b.step(
                    seconds / steps as f32,
                    held,
                    flow,
                    [edge / size[0], edge / size[1]],
                )
            }
        }
    }
    pub fn grab(&mut self, id: usize) {
        self.held = Some(id);
        let b = &mut self.bodies[id];
        b.returning = None;
        b.velocity = [0.; 2];
        b.moved = false;
        b.spin = 0.;
        b.tilt = 0.;
        b.spring = -3.2;
    }
    pub fn move_to(&mut self, id: usize, pos: [f32; 2], distance: f32) {
        let b = &mut self.bodies[id];
        b.pos = pos.map(|v| v.clamp(-0.16, 1.16));
        b.moved |= distance > 5.;
    }
    pub fn release(&mut self, id: usize, velocity: [f32; 2]) {
        self.held = None;
        let b = &mut self.bodies[id];
        if b.moved {
            let [w, h] = self.size.get();
            let [vx, vy] = velocity;
            let gain = (4.8 * w.max(h) / vx.hypot(vy).max(1.)).min(1.12);
            b.velocity = [vx * gain / w, vy * gain / h];
            b.spin = (vx * 0.1 - vy * 0.035).clamp(-240., 240.);
            b.spring = 1.7;
        } else {
            b.press = b.press.min(0.83);
            b.spring = 0.75;
            b.spin = 55.;
        }
    }
    pub fn pose(
        &self,
        i: usize,
        time: f32,
        target: (f32, f32),
        progress: f32,
    ) -> (f32, f32, f32, f32) {
        let [w, h] = self.size.get();
        let b = self.bodies[i];
        let (_, _, angle, scale) = START[i];
        let t = time * (0.86 + (i % 5) as f32 * 0.09) + i as f32 * 2.45;
        let drift = if self.held == Some(i) || b.returning.is_some() {
            0.
        } else {
            0.55
        };
        let x = b.pos[0] * w + drift * (w * 0.006 * t.cos() + self.pointer[0] * scale * 6.);
        let y = b.pos[1] * h + drift * (h * 0.007 * t.sin() + self.pointer[1] * scale * 7.);
        let left = 1. - progress;
        (
            target.0 + (x - target.0) * left,
            target.1 + (y - target.1) * left - h * 0.039 * (progress * std::f32::consts::PI).sin(),
            (angle + b.tilt + drift * t.sin() * 1.7).to_radians() * left,
            1. + (scale * b.press - 1.) * left,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Field;

    #[test]
    fn throws_pass_the_edge_once_then_stay_on_the_near_side() {
        for fps in [30, 60, 120] {
            for (axis, sign) in [(0, -1.), (0, 1.), (1, -1.), (1, 1.)] {
                let mut field = Field::new();
                let mut position = [0.5; 2];
                position[axis] += sign * 0.39;
                let mut velocity = [0.; 2];
                velocity[axis] = sign * 4000.;
                field.grab(4);
                field.move_to(4, position, 200.);
                field.release(4, velocity);
                let mut crossings = 0;
                let mut outside = false;
                let extent = field.size.get()[axis];
                for frame in 1..=fps * 2 {
                    let now = frame as f32 / fps as f32;
                    field.advance(now * 0.5, 1. / fps as f32);
                    let (x, y, _, _) = field.pose(4, now * 0.5, (0., 0.), 0.);
                    let distance = ([x, y][axis] / extent - 0.5) * sign;
                    assert!(distance > 0., "crossed to opposite side at {now}");
                    if distance > 0.5 && !outside {
                        crossings += 1
                    }
                    outside = distance > 0.5;
                }
                assert_eq!(crossings, 1);
                assert!(!outside);
            }
        }
    }

    #[test]
    fn press_compresses_and_release_restores_the_scale() {
        let mut field = Field::new();
        let size = |field: &Field| field.pose(4, 0., (0., 0.), 0.).3;
        let original = size(&field);
        field.grab(4);
        field.advance(0., 0.1);
        assert!(size(&field) < original * 0.9);
        field.release(4, [0., 0.]);
        for _ in 0..60 {
            field.advance(0., 1. / 60.);
        }
        assert!((size(&field) - original).abs() < 0.001);
    }
}
