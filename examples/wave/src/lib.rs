// Rustplotlib lines to TeXStage's portable line list. Coordinates use a 960 × 540 viewport.
use rustplotlib::Line;
use std::cell::RefCell;
thread_local! {static LINES:RefCell<Vec<[f32;8]>>=const {RefCell::new(Vec::new())};}
fn draw(out: &mut Vec<[f32; 8]>, line: Line) {
    let rgb = u32::from_str_radix(&line.color[1..], 16).unwrap();
    for pair in line.points.windows(2) {
        let [[x, y], [u, v]] = [pair[0], pair[1]];
        out.push([
            x as f32,
            y as f32,
            u as f32,
            v as f32,
            line.width_pt as f32,
            (rgb >> 16) as f32,
            ((rgb >> 8) & 255) as f32,
            (rgb & 255) as f32,
        ]);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn frame(seconds: f32, x: f32, y: f32, pressed: i32) -> *const [f32; 8] {
    LINES.with_borrow_mut(|out| {
        out.clear();
        let freq = 2. + 9. * x as f64;
        let a = 225. - 175. * y as f64;
        let phase = seconds as f64 * 2.;
        let line = |pts, color: &str, w| {
            let mut l = Line::new(pts, color.to_owned());
            l.width_pt = w;
            l
        };
        for n in 1..12 {
            let x = n as f64 * 80.;
            draw(out, line(vec![[x, 30.], [x, 510.]], "#e2ecef", 1.5));
        }
        draw(out, line(vec![[0., 270.], [960., 270.]], "#aabcca", 2.));
        for k in 0..4 {
            let points = (0..=320)
                .map(|i| {
                    let z = i as f64 / 160. - 1.;
                    let wave = (freq * z * std::f64::consts::PI - phase + k as f64 * 0.48).sin();
                    [480. + 480. * z, 270. - a * wave * (-3. * z * z).exp()]
                })
                .collect();
            draw(
                out,
                line(
                    points,
                    [
                        "#c0e8e2",
                        "#73cbbf",
                        "#259d94",
                        if pressed != 0 { "#ea8046" } else { "#183752" },
                    ][k],
                    4.,
                ),
            );
        }
        out.as_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn count() -> i32 {
    LINES.with_borrow(|v| v.len() as i32)
}
