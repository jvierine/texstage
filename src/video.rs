use super::*;
use eframe::{
    egui,
    glow::{HasContext, Texture},
};
use std::ffi::{CString, c_char, c_void};
unsafe extern "C" {
    fn player_open(
        path: *const c_char,
        texture: u32,
        w: i32,
        h: i32,
        start: *const c_char,
        end: *const c_char,
        looping: i32,
    ) -> *mut c_void;
    fn player_close(p: *mut c_void);
    fn player_pause(p: *mut c_void, pause: i32);
    fn player_restart(p: *mut c_void, start: *const c_char);
    fn player_draw(p: *mut c_void, position: *mut f64, ended: *mut i32) -> i32;
}
struct Player(*mut c_void);
impl Drop for Player {
    fn drop(&mut self) {
        unsafe { player_close(self.0) }
    }
}
pub struct Slot {
    texture: Texture,
    pub id: egui::TextureId,
    player: Option<Player>,
    pub item: Option<u64>,
    ready: bool,
    pub paused: bool,
    pub position: f64,
    ended: i32,
    clip: Settings,
}
impl Slot {
    pub fn new(frame: &mut eframe::Frame) -> Result<Self> {
        let texture =
            unsafe { frame.gl().unwrap().create_texture() }.map_err(anyhow::Error::msg)?;
        let id = frame.register_native_glow_texture(texture);
        Ok(Self {
            texture,
            id,
            player: None,
            item: None,
            ready: false,
            paused: false,
            position: 0.,
            ended: 0,
            clip: Settings::default(),
        })
    }
    pub fn start(
        &mut self,
        item: u64,
        path: &Path,
        w: usize,
        h: usize,
        clip: Settings,
    ) -> Result<()> {
        self.stop();
        let path = CString::new(path.canonicalize()?.as_os_str().as_encoded_bytes())?;
        self.clip = clip;
        self.position = clip.start_ms as f64 / 1000.;
        self.ended = 0;
        let start = CString::new(seconds(clip.start_ms))?;
        let end = clip
            .end_ms
            .map(|ms| CString::new(seconds(ms)))
            .transpose()?;
        let p = unsafe {
            player_open(
                path.as_ptr(),
                self.texture.0.get(),
                w as _,
                h as _,
                start.as_ptr(),
                end.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                clip.looping as i32,
            )
        };
        ensure!(!p.is_null(), "Could not initialize libmpv");
        self.player = Some(Player(p));
        self.item = Some(item);
        self.ready = false;
        self.paused = false;
        Ok(())
    }
    pub fn toggle(&mut self) {
        if let Some(p) = &self.player {
            if self.ended != 0 {
                let start = CString::new(seconds(self.clip.start_ms)).unwrap();
                unsafe { player_restart(p.0, start.as_ptr()) }
                self.ended = 0;
                self.paused = false;
                return;
            }
            self.paused = !self.paused;
            unsafe { player_pause(p.0, self.paused as i32) }
        }
    }
    pub fn draw(&mut self) -> Result<bool> {
        if let Some(p) = &self.player {
            let result = unsafe { player_draw(p.0, &mut self.position, &mut self.ended) };
            if self.ended != 0 {
                self.paused = true;
                if self.clip.looping {
                    self.toggle();
                }
            }
            ensure!(result >= 0, "Video playback failed");
            self.ready |= result == 1;
            return Ok(self.ready);
        }
        Ok(false)
    }
    pub fn stop(&mut self) {
        self.player = None;
        self.item = None;
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub poster_ms: u64,
    pub start_ms: u64,
    pub end_ms: Option<u64>,
    pub looping: bool,
}
impl Settings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
pub fn seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

pub struct Timeline {
    fps: f64,
    frames: u64,
}
impl Timeline {
    pub fn probe(path: &Path) -> Result<Self> {
        let out = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=duration,avg_frame_rate,nb_frames:format=duration",
                "-of",
                "json",
            ])
            .arg(path)
            .output()?;
        let info: serde_json::Value = serde_json::from_slice(&out.stdout)?;
        let stream = &info["streams"][0];
        let (num, den) = stream["avg_frame_rate"]
            .as_str()
            .and_then(|s| s.split_once('/'))
            .context("No frame rate")?;
        let fps = num.parse::<f64>()? / den.parse::<f64>()?;
        ensure!(
            fps.is_finite() && fps > 0. && fps <= 1000.,
            "Unsupported frame rate"
        );
        let frames = stream["nb_frames"]
            .as_str()
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| {
                let duration = stream["duration"]
                    .as_str()
                    .or_else(|| info["format"]["duration"].as_str())
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(0.);
                (duration * fps).round() as u64
            });
        ensure!(frames > 0, "No video duration");
        Ok(Self { fps, frames })
    }
    fn ms(&self, frame: u64) -> u64 {
        (frame as f64 * 1000. / self.fps).floor() as u64
    }
    fn frame(&self, ms: u64) -> u64 {
        (ms as f64 * self.fps / 1000.).round() as u64
    }
    pub fn controls(&self, ui: &mut egui::Ui, clip: &mut Settings, position: Option<f64>) {
        ui.spacing_mut().button_padding = egui::vec2(5., 4.);
        ui.spacing_mut().item_spacing = egui::vec2(5., 6.);
        let last = self.frames - 1;
        let current = position.map(|s| ((s * self.fps).round() as u64).min(last));
        let mut poster = self.frame(clip.poster_ms).min(last);
        let mut first = self.frame(clip.start_ms).min(last);
        let mut final_frame = clip.end_ms.map_or(last, |ms| {
            self.frame(ms).saturating_sub(1).clamp(first, last)
        });
        ui.small(format!(
            "{} frames   ·   {:.3} fps   ·   {:.2} s",
            self.frames,
            self.fps,
            self.frames as f64 / self.fps
        ));
        if let Some(f) = current {
            ui.label(format!(
                "Playhead   {}   ·   {:.3} s",
                f + 1,
                f as f64 / self.fps
            ));
        } else {
            ui.label("Stopped");
        }
        let row = |ui: &mut egui::Ui, title: &str, f: &mut u64, low: u64, high: u64| {
            let old = *f;
            ui.push_id(title, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(title);
                    ui.small(format!("{:.3} s", *f as f64 / self.fps));
                    if ui
                        .add_enabled(current.is_some(), egui::Button::new("Set here").small())
                        .on_hover_text("Use the current playback frame")
                        .clicked()
                    {
                        *f = current.unwrap().clamp(low, high);
                    }
                });
                let mut n = *f + 1;
                ui.spacing_mut().slider_width = ui.available_width();
                ui.add(egui::Slider::new(&mut n, low + 1..=high + 1).show_value(false));
                ui.horizontal(|ui| {
                    ui.small("Frame");
                    ui.add(
                        egui::DragValue::new(&mut n)
                            .range(low + 1..=high + 1)
                            .speed(0.2),
                    )
                    .on_hover_text("Frame number (starts at 1)");
                    if ui.small_button("−").clicked() {
                        n = n.saturating_sub(1).max(low + 1)
                    }
                    if ui.small_button("+").clicked() {
                        n = (n + 1).min(high + 1)
                    }
                    *f = n - 1;
                });
            });
            old != *f
        };
        ui.add_space(6.);
        if row(ui, "Poster", &mut poster, 0, last) {
            clip.poster_ms = self.ms(poster)
        }
        if row(ui, "First", &mut first, 0, final_frame) {
            clip.start_ms = self.ms(first)
        }
        if row(ui, "Last", &mut final_frame, first, last) {
            clip.end_ms = (final_frame < last).then(|| self.ms(final_frame + 1))
        }
        ui.add_space(6.);
        ui.horizontal(|ui| {
            ui.checkbox(&mut clip.looping, "Loop");
            ui.label(format!(
                "{:.2} s",
                (final_frame - first + 1) as f64 / self.fps
            ));
            if ui.small_button("Reset all").clicked() {
                *clip = Settings::default()
            }
        });
    }
}

// Decode a bounded, low-resolution strip off the UI thread. Only one movie
// is retained. The normal poster renderer supplies full resolution on release.
pub struct Strip {
    pub path: String,
    stride: u64,
    frames: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
    size: [usize; 2],
    texture: Option<(usize, egui::TextureHandle)>,
}

impl Strip {
    pub fn new(dir: &Path, path: &str, source: [usize; 2], timeline: &Timeline) -> Self {
        let stride = timeline.frames.div_ceil(1200).max(1);
        let max_pixels = 200. * 1024. * 1024. / (3. * timeline.frames.div_ceil(stride) as f64);
        let scale = (max_pixels / (source[0] * source[1]) as f64)
            .sqrt()
            .min(480. / source[0].max(source[1]) as f64)
            .min(1.);
        let size = source.map(|n| ((n as f64 * scale).floor() as usize).max(1));
        let frames = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let weak = std::sync::Arc::downgrade(&frames);
        let src = dir.join(path);
        std::thread::spawn(move || {
            use std::{io::Read, process::Stdio};
            let [w, h] = size;
            let filter = format!("select='not(mod(n,{stride}))',scale={w}:{h}:flags=area");
            let Ok(mut child) = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-threads", "4", "-i"])
                .arg(src)
                .args([
                    "-map",
                    "0:v:0",
                    "-vf",
                    &filter,
                    "-fps_mode",
                    "passthrough",
                    "-threads",
                    "2",
                    "-pix_fmt",
                    "rgb24",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .stdout(Stdio::piped())
                .spawn()
            else {
                return;
            };
            let mut pipe = child.stdout.take().unwrap();
            let bytes = w * h * 3;
            for _ in 0..1200.min(200 * 1024 * 1024 / bytes) {
                let mut data = vec![0; bytes];
                if pipe.read_exact(&mut data).is_err() {
                    break;
                }
                let Some(frames) = weak.upgrade() else { break };
                frames.lock().unwrap().push(data);
            }
            let _ = child.kill();
            let _ = child.wait();
        });
        Self {
            path: path.to_owned(),
            stride,
            frames,
            size,
            texture: None,
        }
    }

    pub fn preview(
        &mut self,
        ctx: &egui::Context,
        t: &Timeline,
        ms: u64,
    ) -> Option<egui::TextureId> {
        let index = ((t.frame(ms) + self.stride / 2) / self.stride)
            .min((t.frames - 1) / self.stride) as usize;
        if let Some((i, tex)) = &self.texture
            && *i == index
        {
            return Some(tex.id());
        }
        let frames = self.frames.lock().unwrap();
        let pixels = frames.get(index)?;
        let image = egui::ColorImage::from_rgb(self.size, pixels);
        drop(frames);
        if let Some((i, tex)) = &mut self.texture {
            tex.set(image, egui::TextureOptions::LINEAR);
            *i = index;
        } else {
            self.texture = Some((
                index,
                ctx.load_texture("scrub", image, egui::TextureOptions::LINEAR),
            ));
        }
        self.texture.as_ref().map(|(_, tex)| tex.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeline_fits_inspector() {
        let ctx = egui::Context::default();
        let t = Timeline {
            fps: 12.,
            frames: 1019,
        };
        let mut settings = Settings::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(210.);
                    ui.style_mut()
                        .text_styles
                        .insert(egui::TextStyle::Body, egui::FontId::proportional(15.));
                    t.controls(ui, &mut settings, Some(61.5));
                    assert!(ui.min_rect().width() <= 211., "{:?}", ui.min_rect());
                });
            });
        });
        assert!(settings.is_default());
        for f in 0..1019 {
            assert_eq!(t.frame(t.ms(f)), f);
        }
    }
    #[test]
    fn old_decks_and_separate_clips() -> Result<()> {
        let mut d = Deck::blank();
        d.add(
            0,
            Content::Video("assets/test.mp4".into()),
            Placement::default(),
        );
        d.add(
            0,
            Content::Video("assets/test.mp4".into()),
            Placement::default(),
        );
        let json = serde_json::to_string(&d)?;
        assert!(!json.contains("playback"));
        let mut d: Deck = serde_json::from_str(&json)?;
        d.slides[0][1].playback = Settings {
            poster_ms: 200,
            start_ms: 1000,
            end_ms: Some(2000),
            looping: true,
        };
        d.validate()?;
        assert_ne!(
            d.slides[0][0].render_content(),
            d.slides[0][1].render_content()
        );
        assert_eq!(
            serde_json::from_str::<Deck>(&serde_json::to_string(&d)?)?,
            d
        );
        d.slides[0][1].playback.end_ms = Some(1000);
        assert!(d.validate().is_err());
        Ok(())
    }
    #[test]
    fn poster_and_trimmed_html() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("original.mp4");
        ensure!(
            Command::new("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=red:s=64x64:r=12:d=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=blue:s=64x64:r=12:d=1",
                    "-filter_complex",
                    "concat=n=2:v=1:a=0",
                    "-c:v",
                    "libx264"
                ])
                .arg(&path)
                .status()?
                .success(),
            "fixture"
        );
        let original = fs::read(&path)?;
        let timeline = Timeline::probe(&path)?;
        assert_eq!(timeline.frames, 24);
        let strip = Strip::new(tmp.path(), "original.mp4", [64, 64], &timeline);
        for _ in 0..200 {
            if strip.frames.lock().unwrap().len() == 24 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let frames = strip.frames.lock().unwrap();
        assert_eq!(frames.len(), 24);
        assert!(frames[11][0] > 220 && frames[12][2] > 220);
        drop(frames);
        let mut d = Deck::blank();
        d.add(
            0,
            Content::Video("original.mp4".into()),
            Placement::default(),
        );
        let item = &mut d.slides[0][0];
        let poster = |i: &Item| {
            raster(tmp.path(), &i.render_content())
                .unwrap()
                .get_pixel(1, 1)
                .0
        };
        assert!(poster(item)[0] > 220);
        item.playback = Settings {
            poster_ms: timeline.ms(23),
            start_ms: timeline.ms(2),
            end_ms: Some(timeline.ms(8)),
            looping: true,
        };
        assert!(poster(item)[2] > 220);
        let html = tmp.path().join("test.html");
        web::export(tmp.path(), &d, &html, true)?;
        assert!(fs::read_to_string(html)?.contains(" loop playsinline"));
        let clip = fs::read_dir(tmp.path())?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("texstage-"))
            .unwrap();
        assert_eq!(Timeline::probe(&clip.path())?.frames, 6);
        assert_eq!(original, fs::read(path)?);
        Ok(())
    }
}
