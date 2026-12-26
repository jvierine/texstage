use super::*;
use std::time::Instant;
use wasmi::{
    Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
};
pub struct Plot {
    store: Store<StoreLimits>,
    memory: Memory,
    frame: TypedFunc<(f32, f32, f32, i32), i32>,
    count: TypedFunc<(), i32>,
    pub start: Instant,
}
impl Plot {
    pub fn load(path: &Path) -> Result<Self> {
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        let engine = Engine::new(&cfg);
        let limits = StoreLimitsBuilder::new()
            .memory_size(32 << 20)
            .memories(1)
            .table_elements(4096)
            .build();
        let mut store = Store::new(&engine, limits);
        store.limiter(|s| s);
        store.set_fuel(5_000_000)?;
        ensure!(path.metadata()?.len() <= 8 << 20, "Wasm module too large");
        let module = Module::new(&engine, &fs::read(path)?[..])?;
        let guest = Linker::new(&engine)
            .instantiate(&mut store, &module)?
            .start(&mut store)?;
        Ok(Self {
            memory: guest
                .get_memory(&store, "memory")
                .context("Missing memory")?,
            frame: guest.get_typed_func(&store, "frame")?,
            count: guest.get_typed_func(&store, "count")?,
            store,
            start: Instant::now(),
        })
    }
    pub fn lines(&mut self, t: f32, x: f32, y: f32, pressed: bool) -> Result<Vec<[f32; 8]>> {
        self.store.set_fuel(5_000_000)?;
        let ptr = self
            .frame
            .call(&mut self.store, (t, x, y, pressed as i32))? as u32 as usize;
        let n = self.count.call(&mut self.store, ())? as usize;
        ensure!(n <= 16384, "Too many segments");
        let mut data = vec![0; n * 32];
        self.memory
            .read(&self.store, ptr, &mut data)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        data.as_chunks::<32>()
            .0
            .iter()
            .map(|raw| {
                let mut line = [0.; 8];
                for (v, b) in line.iter_mut().zip(raw.as_chunks::<4>().0) {
                    *v = f32::from_le_bytes(*b)
                }
                ensure!(
                    line.iter().all(|v| v.is_finite() && v.abs() < 100000.)
                        && (0.0..=100.).contains(&line[4]),
                    "Invalid segment"
                );
                Ok(line)
            })
            .collect()
    }
    pub fn poster(&mut self) -> Result<RgbaImage> {
        use tiny_skia::*;
        let mut canvas = Pixmap::new(960, 540).unwrap();
        for [x, y, u, v, w, r, g, b] in self.lines(0., 0.5, 0.5, false)? {
            let mut paint = Paint::default();
            paint.set_color_rgba8(r as _, g as _, b as _, 255);
            let mut path = PathBuilder::new();
            path.move_to(x, y);
            path.line_to(u, v);
            if let Some(p) = path.finish() {
                canvas.stroke_path(
                    &p,
                    &paint,
                    &Stroke {
                        width: w,
                        line_cap: LineCap::Round,
                        ..Default::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        Ok(image::load_from_memory(&canvas.encode_png()?)?.into_rgba8())
    }
}
#[test]
fn wave_reacts_to_time_and_pointer() -> Result<()> {
    let mut p = Plot::load(Path::new("examples/live/assets/wave.wasm"))?;
    let a = p.lines(0., 0.5, 0.5, false)?;
    assert!(a.len() > 100);
    assert_ne!(a, p.lines(1., 0.5, 0.5, false)?);
    assert_ne!(a, p.lines(0., 0.2, 0.9, true)?);
    Ok(())
}
