// All geometry is in slide pixels. The capture radius is fixed in screen points.
use eframe::egui::{Color32, Painter, Rect, Stroke, Vec2, pos2, vec2};
#[derive(Default, Debug)]
pub struct Guides {
    pub x: Option<f32>,
    pub y: Option<f32>,
}
impl Guides {
    pub fn paint(&self, p: &Painter, canvas: Rect, zoom: f32) {
        let line = Stroke::new(1.0_f32, Color32::from_rgb(208, 65, 138));
        if let Some(x) = self.x {
            p.vline(canvas.left() + zoom * x, canvas.y_range(), line);
        }
        if let Some(y) = self.y {
            p.hline(canvas.x_range(), canvas.top() + zoom * y, line);
        }
    }
}
fn nearest(anchors: &[f32], targets: &[f32], radius: f32) -> Option<(f32, f32)> {
    anchors
        .iter()
        .flat_map(|a| targets.iter().map(move |t| (t - a, *t)))
        .filter(|(d, _)| d.abs() <= radius)
        .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
}
pub fn align(
    mut r: Rect,
    others: &[Rect],
    radius: f32,
    resize: bool,
    text: bool,
) -> (Rect, Guides) {
    let mut xs = vec![0., 100., 960., 1820., 1920.];
    let mut ys = vec![0., 100., 540., 980., 1080.];
    for other in others {
        xs.extend([other.left(), other.center().x, other.right()]);
        ys.extend([other.top(), other.center().y, other.bottom()]);
    }
    let x = if resize {
        nearest(&[r.right()], &xs, radius)
    } else {
        nearest(&[r.left(), r.center().x, r.right()], &xs, radius)
    };
    let y = if resize {
        nearest(&[r.bottom()], &ys, radius)
    } else {
        nearest(&[r.top(), r.center().y, r.bottom()], &ys, radius)
    };
    let mut guides = Guides {
        x: x.map(|pair| pair.1),
        y: y.map(|pair| pair.1),
    };
    if !resize {
        return (
            r.translate(vec2(x.map_or(0., |p| p.0), y.map_or(0., |p| p.0))),
            guides,
        );
    }
    // Aspect-locked media has one degree of freedom. Pick the closer size.
    let ratio = r.height() / r.width();
    let dx = x.map_or(f32::INFINITY, |p| p.0);
    let dy = y.map_or(f32::INFINITY, |p| p.0 / ratio);
    let delta = if !text && dy.abs() < dx.abs() { dy } else { dx };
    if delta.abs() <= radius && r.width() + delta >= if text { 110. } else { 10. } {
        r.max.x += delta;
        if !text {
            r.max.y += delta * ratio
        }
    }
    guides.x = guides.x.filter(|v| (v - r.right()).abs() < 0.01);
    guides.y = guides.y.filter(|v| !text && (v - r.bottom()).abs() < 0.01);
    (r, guides)
}

pub struct Drag {
    pub id: u64,
    pub start: Rect,
    pub origin: eframe::egui::Pos2,
}
impl Drag {
    pub fn candidate(&self, pointer: eframe::egui::Pos2, z: f32, resize: bool, text: bool) -> Rect {
        let d = (pointer - self.origin) / z;
        if !resize {
            return self.start.translate(d);
        }
        let width = (self.start.width() + d.x).clamp(if text { 110. } else { 10. }, 7680.);
        let height = if text {
            self.start.height()
        } else {
            width / self.start.aspect_ratio()
        };
        Rect::from_min_size(self.start.min, Vec2::new(width, height))
    }
}
pub fn slide() -> Rect {
    Rect::from_min_max(pos2(0., 0.), pos2(1920., 1080.))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_to_center_and_neighbor() {
        let r = Rect::from_min_size(pos2(863., 282.), vec2(200., 100.));
        let peer = Rect::from_min_size(pos2(400., 180.), vec2(100., 100.));
        let (m, g) = align(r, &[peer], 5., false, false);
        assert_eq!((m.center().x, m.top()), (960., 280.));
        assert_eq!(g.y, Some(280.));
    }
    #[test]
    fn resizing_keeps_aspect_and_snaps_to_bottom() {
        let r = Rect::from_min_size(pos2(200., 200.), vec2(678., 339.));
        let (m, g) = align(r, &[], 5., true, false);
        assert_eq!(m.size(), vec2(680., 340.));
        assert_eq!(g.y, Some(540.));
        assert_eq!(align(r, &[], 5., true, true).0, r);
    }
    #[test]
    fn drag_can_leave_a_guide() {
        let d = Drag {
            id: 1,
            start: Rect::from_min_size(pos2(100., 100.), vec2(200., 200.)),
            origin: pos2(0., 0.),
        };
        for (delta, expected) in [(4., 100.), (6., 112.)] {
            let r = d.candidate(pos2(delta, 0.), 0.5, false, false);
            assert_eq!(align(r, &[], 10., false, false).0.left(), expected);
        }
    }
}
