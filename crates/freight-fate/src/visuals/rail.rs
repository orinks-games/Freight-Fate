//! Read-only projection of the same tracks and live consists used by train audio.
//! Keep track coordinates in f64 until they are relative to the truck.
use super::{
    draw::{Painter, Rgba},
    road::{Geom, RoadFrame},
    scene_drive::FT_PER_MI,
    scenery::Prop,
    vehicles::{self, BoxPaint, Face},
};
use ff_core::sim::trains::{
    route::{DeviceKind, Warning},
    scene::Cover,
    schedule::{CLEAR_S, STOP_SHORT_FT},
    signal::CrossingSignal,
    sim::RailSim,
    train::{self, Consist, Track, LOCO_FT},
};

#[cfg(test)]
mod tests;

// Keep the dense detail local. The road camera sits 157 feet behind the cab.
const FAR: f32 = 1800.;
const NEAR: f32 = -150.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Point {
    s: f32,
    r: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Item {
    Bed {
        a: Point,
        b: Point,
        high: bool,
    },
    Car {
        a: Point,
        b: Point,
        h: f32,
        index: u32,
        kind: Consist,
    },
    Mast {
        s: f32,
        right: Option<f32>,
        warning: Warning,
        down: f32,
        flash: Option<bool>,
    },
    Stop(f32),
    Bridge(f32),
}
impl Item {
    // Paint after the band containing the nearest corner. Otherwise the next
    // strip of ground erases half a diagonal sleeper. Approach masts sit
    // in front of the car crossing their line of sight, even at a skew.
    pub(super) fn paint_at(&self) -> f32 {
        match *self {
            Self::Bed { a, b, .. } => a.s.min(b.s) - 5.,
            Self::Car { a, b, .. } => a.s.min(b.s) - 5.1,
            Self::Mast { s, .. } => s - 48.,
            Self::Bridge(s) => s - 20.,
            Self::Stop(s) => s - 1.,
        }
    }

    fn depth(&self) -> f32 {
        match *self {
            Self::Bed { a, b, .. } => (a.s + b.s) * 0.5,
            Self::Car { a, b, .. } => a.s.min(b.s) - 0.1,
            Self::Mast { s, .. } | Self::Stop(s) | Self::Bridge(s) => s,
        }
    }
}

fn point(track: Track, pos: f64, t: f64) -> Point {
    let (s, r) = track.point(t, pos);
    Point {
        s: s as f32,
        r: r as f32,
    }
}

fn visible(a: Point, b: Point) -> bool {
    a.s.min(b.s) <= FAR && a.s.max(b.s) >= NEAR && a.r.min(b.r) <= FAR && a.r.max(b.r) >= -FAR
}

pub(super) fn capture(sim: &RailSim, pos: f64) -> Vec<Item> {
    let mut items = Vec::new();
    let ahead = |mi: f64| ((mi - pos) * FT_PER_MI) as f32;
    let across = |at_mi, angle_deg, high| Track {
        at_mi,
        angle_deg: if angle_deg > 0. { angle_deg } else { 90. },
        right_ft: 0.,
        up_ft: if high { 23. } else { 0. },
        cover: Cover::Open,
        on_bridge: high,
    };
    for (i, c) in sim.rail.crossings.iter().enumerate() {
        let s = ahead(c.at_mi);
        if !(NEAR - 500. ..=FAR + 500.).contains(&s) {
            continue;
        }
        bed(
            &mut items,
            across(c.at_mi, c.angle_deg, false),
            pos,
            -500.,
            500.,
        );
        let state = sim.crossings.get(i).copied().unwrap_or_default();
        // No mechanical angle is exported. Lower for the seven seconds in
        // train-sound-manifest.json. Rise by the end of simulated clearing.
        let progress = |seconds: f64| (state.in_state_s / seconds).clamp(0., 1.) as f32;
        let down = match state.signal {
            CrossingSignal::Idle => 0.,
            CrossingSignal::Warning => progress(7.),
            CrossingSignal::Occupied => 1.,
            CrossingSignal::Clearing => 1. - progress(CLEAR_S),
        };
        let flash = (state.signal.active() && c.warning != Warning::Passive)
            .then_some(state.active_s % 1. < 0.5);
        let mast = |s, right, warning| Item::Mast {
            s,
            right,
            warning,
            down,
            flash,
        };
        // A bell is not a second gate. Prefer explicit hardware, then
        // a generic signal. Never upgrade a passive or lights-only record.
        let has_gate = c.devices.iter().any(|d| d.kind == DeviceKind::Gate);
        let mut placed = false;
        for d in &c.devices {
            if d.kind == DeviceKind::Bell {
                continue;
            }
            let warning = match (c.warning, d.kind) {
                (Warning::Gates, DeviceKind::Lights) => Warning::Lights,
                (Warning::Gates, DeviceKind::Signal) if has_gate => Warning::Lights,
                _ => c.warning,
            };
            placed |= warning == c.warning;
            items.push(mast(
                s + d.along_ft as f32,
                d.right_ft.map(|v| v as f32),
                warning,
            ));
        }
        if !placed {
            // At skew crossings keep the approach mast in front of the train.
            let angle = c.angle_deg.to_radians();
            let skew = if c.angle_deg > 0. {
                (angle.cos() / angle.sin().max(0.1)).clamp(-3., 0.) as f32
            } else {
                0.
            };
            items.push(mast(s - 14. + 12. * skew, None, c.warning));
        }
        if c.warning != Warning::Passive {
            items.push(Item::Stop(s - STOP_SHORT_FT as f32));
        }
    }
    for c in &sim.rail.separations {
        let s = ahead(c.at_mi);
        if !(NEAR - 500. ..=FAR + 500.).contains(&s) {
            continue;
        }
        if c.rail_over {
            bed(
                &mut items,
                across(c.at_mi, c.angle_deg, true),
                pos,
                -500.,
                500.,
            );
        } else {
            items.push(Item::Bridge(s));
        }
    }
    for b in &sim.rail.beside {
        if ahead(b.to_mi) < NEAR || ahead(b.from_mi) > FAR || b.offset_ft <= 0. {
            continue;
        }
        let track = Track {
            at_mi: b.from_mi,
            right_ft: if b.left { -b.offset_ft } else { b.offset_ft },
            angle_deg: 0.,
            ..across(b.from_mi, 90., false)
        };
        let origin = (pos - b.from_mi) * FT_PER_MI;
        bed(
            &mut items,
            track,
            pos,
            (origin + NEAR as f64).max(0.),
            (origin + FAR as f64).min((b.to_mi - b.from_mi) * FT_PER_MI),
        );
    }
    for t in &sim.trains {
        if t.scene_phase().is_none()
            || matches!(t.track.cover, Cover::Below | Cover::Tunnel)
            || t.distance_ft(pos) > 2700.
        {
            continue;
        }
        let row = train::row(t.consist);
        let mut behind = 0.;
        // Longest scheduled consist plus a guard against corrupt lengths.
        for index in 0..256 {
            if behind >= t.length_ft {
                break;
            }
            let start = t.head_s - t.dir * behind;
            behind = (behind
                + if index < row.locos {
                    LOCO_FT
                } else {
                    row.car_ft
                })
            .min(t.length_ft);
            let a = point(t.track, pos, start);
            let b = point(t.track, pos, t.head_s - t.dir * behind);
            if visible(a, b) {
                items.push(Item::Car {
                    a,
                    b,
                    h: t.track.up_ft as f32,
                    index,
                    kind: t.consist,
                });
            }
        }
    }
    items
}

fn bed(items: &mut Vec<Item>, track: Track, pos: f64, start: f64, end: f64) {
    let mut t = start;
    for _ in 0..100 {
        if t >= end {
            break;
        }
        let a = point(track, pos, t);
        t = ((t / 24.).floor() * 24. + 24.).min(end);
        let b = point(track, pos, t);
        if visible(a, b) {
            items.push(Item::Bed {
                a,
                b,
                high: track.on_bridge,
            });
        }
    }
}

// Camera lateral zero is the right lane stripe. Rail offsets use road centre.
fn centre(g: &Geom) -> f32 {
    (g.left_outer() + g.right_outer()) * 0.5
}

// Some median parallel offsets are smaller than the rendered road's
// half width. Keep the entire ten-foot body off the pavement in that
// case, with the same lateral correction for sleepers, cars and props.
fn track_origin(g: &Geom, a: Point, b: Point) -> f32 {
    let origin = centre(g);
    if a.r != b.r || a.r == 0. {
        return origin;
    }
    if a.r < 0. {
        origin.min(g.left_outer() - 6. - a.r)
    } else {
        origin.max(g.right_outer() + 6. - a.r)
    }
}

pub(super) fn intersects(items: &[Item], g: &Geom, prop: Prop) -> bool {
    items.iter().any(|item| {
        let Item::Bed { a, b, .. } = *item else {
            return false;
        };
        if (prop.s - a.s).abs() > 44. {
            return false;
        }
        let (x, y) = (prop.s - a.s, prop.u - track_origin(g, a, b) - a.r);
        let (ds, dr) = (b.s - a.s, b.r - a.r);
        let t = ((x * ds + y * dr) / (ds * ds + dr * dr).max(0.01)).clamp(0., 1.);
        (x - t * ds).hypot(y - t * dr) < 18.
    })
}

const STEEL: Rgba = Rgba::rgb(102, 112, 124);
const DARK: Rgba = Rgba::rgb(31, 36, 43);
const WHITE: Rgba = Rgba::rgb(247, 244, 223);
const RED: Rgba = Rgba::rgb(242, 44, 37);
const GOLD: Rgba = Rgba::rgb(255, 184, 50);

pub(super) fn draw(p: &mut Painter, f: &RoadFrame, item: &Item) {
    let g = &f.geom;
    let s = item.depth();
    let Some((_, _, k, z)) = f.cam.project(s, 0., 0.) else {
        return;
    };
    if f.light.fog_amount(z) > 0.99 {
        return;
    }
    let lit = |c| f.light.lit(c, z);
    match *item {
        Item::Stop(_) => {
            if let (Some(a), Some(b)) = (
                f.cam.project(s, g.left_edge(), 0.),
                f.cam.project(s, 0., 0.),
            ) {
                p.line((a.0, a.1), (b.0, b.1), (k * 0.55).max(1.), lit(WHITE));
            }
        }
        Item::Bridge(_) => {
            // The road deck hides a lower railway. Parapets only.
            for u in [g.left_outer(), g.right_outer()] {
                vehicles::draw_box(
                    p,
                    f,
                    s - 20.,
                    s + 20.,
                    u - 0.6,
                    u + 0.6,
                    0.,
                    3.,
                    BoxPaint::of(STEEL),
                );
            }
        }
        Item::Mast {
            right,
            warning,
            down,
            flash,
            ..
        } => {
            let left = right.is_some_and(|r| r < 0.);
            let u = if left {
                (centre(g) + right.unwrap_or_default()).min(g.left_outer() - 2.)
            } else {
                (centre(g) + right.unwrap_or_default()).max(g.right_outer() + 2.)
            };
            let Some((x, y, _, _)) = f.cam.project(s, u, 0.) else {
                return;
            };
            let at = |r: f32, h: f32| (x + r * k, y - h * k);
            p.line(at(0., 0.), at(0., 16.), (k * 0.58).max(1.), lit(STEEL));
            let reflective = |c: Rgba| lit(c).mix(f.light.lamp(c, z), 0.5);
            for d in [-1., 1.] {
                let a = at(-3., 14. - 1.9 * d);
                let b = at(3., 14. + 1.9 * d);
                p.line(a, b, k * 1.3, lit(DARK));
                p.line(a, b, k, reflective(WHITE));
            }
            if warning == Warning::Passive {
                return;
            }
            p.line(at(-1.6, 10.), at(1.6, 10.), k * 0.45, lit(DARK));
            for d in [-1., 1.] {
                let (x, y) = at(d * 1.45, 10.);
                p.circle(x, y, k * 1.32, lit(DARK));
                let on = flash == Some(d > 0.);
                if on {
                    p.glow(x, y, k * 3., f.light.lamp(RED, z));
                }
                p.circle(
                    x,
                    y,
                    k * 0.86,
                    if on {
                        f.light.lamp(RED, z)
                    } else {
                        lit(Rgba::rgb(68, 29, 32))
                    },
                );
                if on {
                    p.circle(x, y, k * 0.41, f.light.lamp(Rgba::rgb(255, 155, 106), z));
                }
            }
            if warning != Warning::Gates {
                return;
            }
            let (sin, cos) = ((1. - down) * std::f32::consts::FRAC_PI_2).sin_cos();
            let reach = ((g.left_edge() - u).abs() - 3.4).clamp(5., 48.);
            let dir = if left { 1. } else { -1. };
            let arm = |i: i32| {
                let r = i as f32 * reach / 12.;
                at(dir * (3.4 + r * cos), 4. + r * sin)
            };
            p.line(at(0., 4.), arm(0), k * 0.8, lit(STEEL));
            p.line(arm(0), arm(12), k * 1.4, lit(DARK));
            for i in 0..12 {
                p.line(
                    arm(i),
                    arm(i + 1),
                    k * 1.08,
                    reflective(if i % 2 == 0 { RED } else { WHITE }),
                );
            }
            let (x, y) = arm(0);
            p.rect(x - k, y - k, 2. * k, 2. * k, lit(STEEL));
        }
        Item::Bed { a, b, high } => {
            let h = if high { 23. } else { 0. };
            let ds = b.s - a.s;
            let dr = b.r - a.r;
            let len = ds.hypot(dr).max(0.01);
            let at = |t: f32, r: f32, height: f32| {
                f.cam
                    .project(
                        a.s + ds * t - dr * r / len,
                        track_origin(g, a, b) + a.r + dr * t + ds * r / len,
                        height,
                    )
                    .map(|v| (v.0, v.1))
            };
            let (Some(l), Some(r)) = (at(0., 0., h), at(1., 0., h)) else {
                return;
            };
            if l.0.max(r.0) < -12. * k || l.0.min(r.0) > f.cam.w + 12. * k {
                return;
            }
            if high {
                if let (Some(bl), Some(br)) = (at(0., 0., h - 5.), at(1., 0., h - 5.)) {
                    p.quad_flat([l, r, br, bl], lit(STEEL));
                    p.line(bl, br, k * 0.55, lit(DARK));
                }
                // One pier just outside each shoulder, regardless of skew.
                for u in [g.left_outer() - 10., g.right_outer() + 10.] {
                    let t = (u - centre(g) - a.r) / dr;
                    if (0. ..1.).contains(&t) {
                        if let (Some(top), Some(foot)) = (at(t, 0., h - 5.), at(t, 0., 0.)) {
                            p.line(top, foot, k * 5., lit(STEEL));
                        }
                    }
                }
            }
            if let (Some(a0), Some(a1), Some(b0), Some(b1)) =
                (at(0., -5., h), at(0., 5., h), at(1., -5., h), at(1., 5., h))
            {
                p.quad_flat([a0, a1, b1, b0], lit(Rgba::rgb(93, 84, 77)));
            }
            if z < 550. {
                for i in 0..8 {
                    let t = (i as f32 + 0.5) / 8.;
                    if let (Some(a), Some(b)) = (at(t, -4., h), at(t, 4., h)) {
                        p.line(a, b, k * 0.48, lit(Rgba::rgb(59, 45, 38)));
                    }
                }
            }
            for offset in [-2.35, 2.35] {
                if let (Some(a), Some(b)) = (at(0., offset, h), at(1., offset, h)) {
                    p.line(a, b, (k * 0.7).max(1.), lit(DARK));
                    p.line(a, b, (k * 0.24).max(0.6), lit(Rgba::rgb(200, 200, 193)));
                }
            }
        }
        Item::Car {
            a,
            b,
            h,
            index,
            kind,
        } => car(p, f, a, b, h, index, kind),
    }
}

#[allow(clippy::too_many_arguments)]
fn car(p: &mut Painter, f: &RoadFrame, a: Point, b: Point, h: f32, index: u32, kind: Consist) {
    let (ds, dr) = (b.s - a.s, b.r - a.r);
    let len = ds.hypot(dr);
    if len < 0.1 {
        return;
    }
    let Some((_, _, k, z)) = f.cam.project(a.s.min(b.s), 0., h) else {
        return;
    };
    let at = |v: Point, r: f32, height: f32| {
        f.cam
            .project(
                v.s - dr * r / len,
                track_origin(&f.geom, a, b) + v.r + ds * r / len,
                h + height,
            )
            .map(|v| (v.0, v.1))
    };
    let side = if dr * (a.s + 157.) - ds * (track_origin(&f.geom, a, b) + a.r - f.truck_u) > 0. {
        5.
    } else {
        -5.
    };
    let (Some(tl), Some(tr), Some(br), Some(bl), Some(fa), Some(fb)) = (
        at(a, side, 16.),
        at(b, side, 16.),
        at(b, side, 0.),
        at(a, side, 0.),
        at(a, -side, 16.),
        at(b, -side, 16.),
    ) else {
        return;
    };
    if tl.0.max(tr.0).max(fa.0).max(fb.0) < 0. || tl.0.min(tr.0).min(fa.0).min(fb.0) > f.cam.w {
        return;
    }
    let face = Face {
        pts: [tl, tr, br, bl],
        dist: z,
    };
    // Let the truck's low beams catch the broad side of a nearby car.
    let lit = |c: Rgba| {
        let beam = (1. - (z - 150.).max(0.) / 200.).max(0.) * f.light.night * 0.26;
        f.light
            .lit(c, z)
            .mix(f.light.lamp(c, z), beam * (1. - f.light.fog_amount(z)))
    };
    let loco = index < train::row(kind).locos;
    let passenger = kind == Consist::Passenger;
    let paint = if loco {
        Rgba::rgb(31, 83, 116)
    } else if passenger {
        Rgba::rgb(205, 212, 217)
    } else {
        [
            Rgba::rgb(169, 67, 45),
            Rgba::rgb(48, 112, 106),
            Rgba::rgb(197, 132, 54),
            Rgba::rgb(71, 99, 134),
        ][index as usize % 4]
    };
    p.quad_flat([tl, tr, fb, fa], lit(paint.shade(1.35)));
    face.quad(p, 0., 0.74, 1., 0.88, lit(DARK));
    face.quad(p, 0.012, 0., 0.988, 0.78, lit(paint));
    for start in [0.08, 0.74] {
        face.quad(p, start, 0.83, start + 0.18, 1., lit(DARK));
    }
    if z < 850. {
        if loco {
            face.quad(p, 0., 0.58, 1., 0.72, lit(GOLD));
            face.quad(p, 0., 0.04, 0.21, 0.58, lit(GOLD));
            face.quad(p, 0.04, 0.12, 0.175, 0.37, lit(DARK));
            face.quad(p, 0.26, 0.12, 0.91, 0.41, lit(DARK));
        }
        for i in 1..12 {
            let x = i as f32 / 12.;
            if passenger && !loco {
                face.quad(p, x, 0.19, x + 0.05, 0.43, lit(DARK));
            } else if !loco || x > 0.26 {
                face.quad(
                    p,
                    x,
                    0.06,
                    x + 0.012,
                    if loco { 0.53 } else { 0.76 },
                    lit(paint.shade(0.65)),
                );
            }
        }
        for start in [0.12, 0.22, 0.78, 0.88] {
            let (x, y) = face.at(start, 0.91);
            p.circle(x, y, k * 1.4, lit(DARK));
            p.circle(x, y, k * 0.68, lit(STEEL));
        }
    }
    let front = a.s <= b.s;
    let (v, l, r) = if front { (a, tl, fa) } else { (b, tr, fb) };
    if let (Some(lb), Some(rb)) = (at(v, side, 2.), at(v, -side, 2.)) {
        let end = Face {
            pts: [l, r, rb, lb],
            dist: z,
        };
        end.quad(p, 0., 0., 1., 1., lit(paint.shade(0.68)));
        if front && loco {
            end.quad(p, 0., 0.44, 1., 0.78, lit(GOLD));
            end.quad(p, 0.1, 0.1, 0.9, 0.35, lit(DARK));
        }
    }
    if index == 0 && front {
        let (x, y) = face.at(0.012, 0.46);
        p.circle(x, y, k * 0.87, f.light.lamp(WHITE, z));
    }
}
