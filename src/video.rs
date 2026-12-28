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
                ui.horizontal(|ui| {
                    ui.spacing_mut().slider_width = 98.;
                    let mut n = *f + 1;
                    ui.add(egui::Slider::new(&mut n, low + 1..=high + 1).show_value(false));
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
