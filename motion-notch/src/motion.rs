use eframe::egui::*;
#[derive(Default)]
pub struct Spring {
    pub x: f32,
    v: f32,
}
impl Spring {
    pub fn step(&mut self, target: f32, dt: f32, k: f32, d: f32, reduced: bool) -> bool {
        if reduced {
            self.x = target;
            self.v = 0.;
            return false;
        }
        let mut t = dt.clamp(0., 0.08);
        while t > 0. {
            let h = t.min(1. / 480.);
            self.v += ((target - self.x) * k - self.v * d) * h;
            self.x += self.v * h;
            t -= h;
        }
        if (self.x - target).abs() < 0.001 && self.v.abs() < 0.01 {
            self.x = target;
            self.v = 0.;
            false
        } else {
            true
        }
    }
}
/// Clockwise contour. The top arcs are concave on attached styles.
pub fn contour(r: Rect, radius: f32, attached: bool) -> Vec<Pos2> {
    let a = radius.min(r.height() / 2.).min(r.width() / 4.);
    let b = if attached { a.min(12.) } else { a };
    let (l, t, h, y) = (r.left(), r.top(), r.right(), r.bottom());
    let mut p = vec![];
    let mut arc = |x: f32, y: f32, rad: f32, start: f32, dir: f32| {
        for i in 0..=16 {
            let angle = (start + dir * i as f32 / 16.) * std::f32::consts::FRAC_PI_2;
            p.push(pos2(x + rad * angle.cos(), y + rad * angle.sin()));
        }
    };
    if attached {
        arc(h + b, t + b, b, 3., -1.)
    } else {
        arc(h - b, t + b, b, 3., 1.)
    }
    arc(h - a, y - a, a, 0., 1.);
    arc(l + a, y - a, a, 1., 1.);
    if attached {
        arc(l - b, t + b, b, 0., -1.)
    } else {
        arc(l + b, t + b, b, 2., 1.)
    }
    p
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge() {
        let p = contour(
            Rect::from_min_size(pos2(20., 0.), vec2(180., 32.)),
            16.,
            true,
        );
        assert_eq!(pos2(p[0].x.round(), p[0].y.round()), pos2(212., 0.));
        assert!(p.iter().all(|v| v.y >= -0.001 && v.y <= 32.001));
    }
    #[test]
    fn refresh_and_interrupt() {
        for hz in [60, 120, 144, 165, 240] {
            let mut a = Spring::default();
            for _ in 0..hz / 2 {
                a.step(1., 1. / hz as f32, 320., 29., false);
            }
            assert!((a.x - 1.).abs() < 0.01);
            for _ in 0..hz {
                a.step(0., 1. / hz as f32, 320., 29., false);
            }
            assert_eq!(a.x, 0.);
        }
    }
}
