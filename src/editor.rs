use super::*;
use anyhow::Context;
use eframe::egui::{self as eg, *};
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc,
    time::{Duration, Instant},
};
const INK: Color32 = Color32::from_rgb(26, 43, 67);
const TEAL: Color32 = Color32::from_rgb(12, 124, 116);
const MUTED: Color32 = Color32::from_rgb(99, 115, 138);
const LINE: Color32 = Color32::from_rgb(222, 229, 235);
const PAPER: Color32 = Color32::WHITE;
const BG: Color32 = Color32::from_rgb(241, 245, 248);
fn label(s: &str) -> RichText {
    RichText::new(s).size(12.).color(MUTED)
}
fn button(ui: &mut Ui, s: &str, primary: bool) -> bool {
    let color = if primary { PAPER } else { INK };
    ui.add(
        Button::new(RichText::new(s).color(color).size(15.))
            .fill(if primary { TEAL } else { BG })
            .stroke(Stroke::NONE)
            .corner_radius(7)
            .min_size(vec2(0., 34.)),
    )
    .clicked()
}
// egui subtracts predicted_dt from timed repaint requests.
fn animate(ctx: &eg::Context) {
    let delay = ctx.input(|i| i.predicted_dt + 1. / 60.);
    ctx.request_repaint_after(Duration::from_secs_f32(delay));
}

enum FileJob {
    Import(Option<PathBuf>, Placement, usize, usize, Option<u64>),
    Export(Deck),
    Copy(Deck),
}
enum FileResult {
    Imported(Content, Placement, usize, usize, Option<u64>),
    Exported(Deck),
    Copied,
    Cancelled,
}
impl FileJob {
    fn run(self, dir: &Path) -> Result<FileResult> {
        match self {
            Self::Import(file, p, n, count, anchor) => {
                if let Some(path) = file.or_else(|| rfd::FileDialog::new().pick_file()) {
                    return Ok(FileResult::Imported(
                        import(dir, &path, 1)?,
                        p,
                        n,
                        count,
                        anchor,
                    ));
                }
            }
            Self::Export(deck) => {
                if let Some(file) = rfd::FileDialog::new()
                    .set_file_name("index.html")
                    .add_filter("HTML", &["html"])
                    .save_file()
                {
                    web::export(dir, &deck, &file, false)?;
                    return Ok(FileResult::Exported(deck));
                }
            }
            Self::Copy(deck) => {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    deck.copy_to(dir, &folder)?;
                    return Ok(FileResult::Copied);
                }
            }
        }
        Ok(FileResult::Cancelled)
    }
}
// A file manager can stay alive after the editor closes. Keep its diagnostics
// in the journal instead of attaching it to TeXStage's terminal.
fn show_folder(path: &Path) -> Result<()> {
    let mut command = Command::new("systemd-cat");
    command.args(["-t", "texstage-files", "--", "xdg-open"]);
    let mut child = match command.arg(path).stdin(std::process::Stdio::null()).spawn() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Command::new("xdg-open")
            .arg(path)
            .stdin(std::process::Stdio::null())
            .spawn()?,
        result => result?,
    };
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
pub fn open(dir: PathBuf, deck: Deck, n: usize, present: bool) -> Result<()> {
    let opts = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        // A hidden Wayland surface may not receive another frame callback.
        // Do not hold the event loop inside eglSwapBuffers while it waits.
        vsync: std::env::var_os("WAYLAND_DISPLAY").is_none(),
        viewport: ViewportBuilder::default()
            .with_app_id("texstage")
            .with_inner_size([1320., 810.])
            .with_min_inner_size([820., 510.])
            .with_fullscreen(present),
        ..Default::default()
    };
    eframe::run_native(
        "TeXStage",
        opts,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            ctx.set_visuals(Visuals::light());
            ctx.style_mut(|s| {
                s.visuals.override_text_color = Some(INK);
                s.visuals.panel_fill = PAPER;
                s.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
                s.visuals.selection.bg_fill = Color32::from_rgb(177, 228, 221);
                s.visuals.selection.stroke = Stroke::new(1.0_f32, TEAL);
                s.spacing.button_padding = vec2(13., 6.);
                s.spacing.item_spacing = vec2(9., 9.);
                s.text_styles
                    .insert(TextStyle::Body, FontId::proportional(15.));
            });
            let (jobs, rx) = mpsc::channel::<Content>();
            let (tx, results) = mpsc::channel();
            let queue = std::sync::Arc::new(std::sync::Mutex::new(rx));
            for _ in 0..3 {
                let queue = queue.clone();
                let ctx = ctx.clone();
                let tx = tx.clone();
                let root = dir.clone();
                std::thread::spawn(move || {
                    loop {
                        let job = queue.lock().unwrap().recv();
                        let Ok(c) = job else { break };
                        let result = raster(&root, &c)
                            .map(|im| {
                                let size = [im.width() as usize, im.height() as usize];
                                let image = ColorImage::from_rgba_unmultiplied(size, &im);
                                let hit = if matches!(
                                    c,
                                    Content::Latex(_) | Content::Image(_) | Content::Pdf { .. }
                                ) {
                                    alpha_bounds(&im)
                                } else {
                                    Rect::EVERYTHING
                                };
                                let handle = ctx.load_texture(
                                    "slide",
                                    image,
                                    TextureOptions::LINEAR
                                        .with_mipmap_mode(Some(TextureFilter::Linear)),
                                );
                                PreviewImage { handle, hit }
                            })
                            .map_err(|e| e.to_string());
                        if tx.send((c, result)).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                });
            }
            Ok(Box::new(Editor::new(dir, deck, n, present, jobs, results)?))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
#[derive(Clone)]
struct PreviewImage {
    handle: TextureHandle,
    hit: Rect,
}
impl std::ops::Deref for PreviewImage {
    type Target = TextureHandle;
    fn deref(&self) -> &TextureHandle {
        &self.handle
    }
}
fn alpha_bounds(im: &RgbaImage) -> Rect {
    let (w, h) = im.dimensions();
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for (x, y, p) in im.enumerate_pixels() {
        if p[3] > 12 {
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
    }
    if right == 0 {
        return Rect::EVERYTHING;
    }
    Rect::from_min_max(
        pos2(left as f32 / w as f32, top as f32 / h as f32),
        pos2(right as f32 / w as f32, bottom as f32 / h as f32),
    )
}
fn hit_rect(rect: Rect, hit: Rect) -> Rect {
    if !hit.is_finite() {
        return rect;
    }
    Rect::from_min_max(
        rect.min + rect.size() * hit.min.to_vec2(),
        rect.min + rect.size() * hit.max.to_vec2(),
    )
}
type Preview = std::result::Result<PreviewImage, String>;
struct Editor {
    agent: agent::Panel,
    dir: PathBuf,
    deck: Deck,
    saved: Deck,
    n: usize,
    present: bool,
    sel: Option<u64>,
    drag: Option<guides::Drag>,
    snap: bool,
    show_notes: bool,
    follow_slide: bool,
    rail_focus: bool,
    last_good: HashMap<u64, PreviewImage>,
    conflict: bool,
    cache: HashMap<Content, Option<Preview>>,
    jobs: mpsc::Sender<Content>,
    results: mpsc::Receiver<(Content, Preview)>,
    slots: Vec<video::Slot>,
    timelines: HashMap<String, Result<video::Timeline>>,
    strip: Option<video::Strip>,
    plots: HashMap<u64, Result<plot::Plot>>,
    undo: Vec<Deck>,
    redo: Vec<Deck>,
    message: String,
    file_job: Option<std::thread::JoinHandle<Result<FileResult>>>,
    files: std::collections::VecDeque<FileJob>,
    exported: bool,
    last_poll: Instant,
    typing: Option<Instant>,
    focus: bool,
    inline: Option<u64>,
    history: bool,
}
fn bounds(canvas: Rect, item: &Item, size: Vec2) -> Rect {
    let z = canvas.width() / 1920.;
    Rect::from_min_size(
        canvas.min + vec2(item.x, item.y) * z,
        size * (item.width * z / size.x),
    )
}
fn paint(p: &Painter, r: Rect, t: TextureId) {
    p.image(t, r, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), PAPER);
}
impl Editor {
    fn new(
        dir: PathBuf,
        deck: Deck,
        n: usize,
        present: bool,
        jobs: mpsc::Sender<Content>,
        results: mpsc::Receiver<(Content, Preview)>,
    ) -> Result<Self> {
        Ok(Self {
            agent: agent::Panel::for_deck(&dir, &deck)?,
            dir,
            saved: deck.clone(),
            deck,
            n,
            present,
            sel: None,
            drag: None,
            snap: true,
            show_notes: false,
            follow_slide: true,
            rail_focus: false,
            cache: HashMap::new(),
            last_good: HashMap::new(),
            conflict: false,
            jobs,
            results,
            slots: vec![],
            timelines: HashMap::new(),
            strip: None,
            plots: HashMap::new(),
            undo: vec![],
            redo: vec![],
            message: String::new(),
            file_job: None,
            files: Default::default(),
            exported: false,
            last_poll: Instant::now(),
            typing: None,
            focus: false,
            inline: None,
            history: false,
        })
    }

    fn tex(&self, c: &Content) -> Option<&PreviewImage> {
        self.cache.get(c)?.as_ref()?.as_ref().ok()
    }
    fn stop(&mut self) {
        self.plots.clear();
        for v in &mut self.slots {
            v.stop()
        }
    }
    fn go(&mut self, n: usize) {
        self.stop();
        self.n = n.min(self.deck.slides.len() - 1);
        self.follow_slide = true;
        self.sel = None;
        self.inline = None;
        self.focus = false;
    }
    fn playback(&mut self, id: u64, frame: &mut eframe::Frame) -> Result<()> {
        if let Some(s) = self.slots.iter_mut().find(|s| s.item == Some(id)) {
            s.toggle();
            return Ok(());
        }
        let item = self.deck.slides[self.n]
            .iter()
            .find(|i| i.id == id)
            .context("Missing item")?;
        let Content::Video(path) = &item.content else {
            return Ok(());
        };
        let [w, h] = self
            .tex(&item.render_content())
            .context("Wait for video preview")?
            .size();
        if self.slots.iter().all(|s| s.item.is_some()) {
            self.slots.push(video::Slot::new(frame)?)
        }
        self.slots
            .iter_mut()
            .find(|s| s.item.is_none())
            .unwrap()
            .start(id, &self.dir.join(path), w, h, item.playback)
    }
    fn add(&mut self, c: Content, p: Placement) {
        self.focus = matches!(c, Content::Latex(_) | Content::Text(_));
        let inline = matches!(c, Content::Text(_));
        self.sel = Some(self.deck.add(self.n, c, p));
        self.inline = self.sel.filter(|_| inline);
    }
    fn media(&mut self, file: Option<PathBuf>, p: Placement) {
        let anchor = self.deck.slides[self.n].first().map(|i| i.id);
        self.files.push_back(FileJob::Import(
            file,
            p,
            self.n,
            self.deck.slides.len(),
            anchor,
        ));
    }
    fn busy(&self) -> bool {
        self.file_job.is_some() || !self.files.is_empty()
    }
    fn poll_files(&mut self, ctx: &eg::Context) {
        if self.file_job.as_ref().is_some_and(|h| h.is_finished())
            && self.drag.is_none()
            && self.typing.is_none()
            && !ctx.input(|i| i.pointer.any_down())
        {
            match self.file_job.take().unwrap().join() {
                Ok(Ok(FileResult::Imported(content, p, n, count, anchor))) => {
                    let target = match anchor {
                        Some(id) => self
                            .deck
                            .slides
                            .iter()
                            .position(|s| s.iter().any(|i| i.id == id)),
                        None => (count == self.deck.slides.len()).then_some(n),
                    };
                    if let Some(index) = target.filter(|_| !self.conflict) {
                        if index == self.n && !self.present {
                            self.add(content, p);
                        } else {
                            self.deck.add(index, content, p);
                        }
                        self.save();
                    } else {
                        self.message = "Import target changed. Place the file again.".into();
                    }
                }
                Ok(Ok(FileResult::Exported(deck))) => self.exported = self.deck == deck,
                Ok(Ok(FileResult::Copied)) => {
                    self.message = "Copy saved. Reload disk to continue.".into()
                }
                Ok(Ok(FileResult::Cancelled)) => (),
                Ok(Err(e)) => self.message = e.to_string(),
                Err(_) => self.message = "File operation interrupted".into(),
            }
        }
        if self.file_job.is_none()
            && let Some(job) = self.files.pop_front()
        {
            let dir = self.dir.clone();
            self.file_job = Some(std::thread::spawn(move || job.run(&dir)));
        }
    }
    fn remove(&mut self) {
        if let Some(id) = self.sel.take() {
            self.plots.remove(&id);
            self.deck.slides[self.n].retain(|i| i.id != id);
            for v in &mut self.slots {
                if v.item == Some(id) {
                    v.stop()
                }
            }
        }
    }
    fn restore(&mut self, redo: bool) {
        if self.conflict {
            return;
        }
        self.save();
        if self.conflict {
            return;
        }
        let change = if redo {
            self.redo.pop()
        } else {
            self.undo.pop()
        };
        if let Some(deck) = change {
            let previous = std::mem::replace(&mut self.deck, deck);
            if redo {
                self.undo.push(previous);
            } else {
                self.redo.push(previous);
            }
            self.history = true;
            self.go(self.n);
            self.save();
            self.agent.clear_result();
        }
    }
    fn agent_ready(&self, ctx: &eg::Context) -> bool {
        !self.conflict
            && self.deck == self.saved
            && self.typing.is_none()
            && self.drag.is_none()
            && !ctx.input(|i| i.pointer.any_down())
    }
    fn apply_agent(&mut self, deck: Deck) {
        self.deck = deck;
        self.go(self.n);
        self.save();
    }
    fn save(&mut self) {
        if self.conflict || self.deck == self.saved {
            return;
        }
        match self.deck.save(&self.dir, Some(&self.saved)) {
            Ok(()) => {
                if !self.history {
                    self.undo.push(self.saved.clone());
                    if self.undo.len() > 80 {
                        self.undo.remove(0);
                    }
                    self.redo.clear();
                }
                self.history = false;
                self.exported = false;
                self.saved = self.deck.clone();
                self.message.clear();
            }
            Err(e) => {
                self.message = e.to_string();
                self.conflict = true
            }
        }
    }
    fn poll(&mut self) {
        if self.last_poll.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_poll = Instant::now();
        if !self.present
            && self.deck == self.saved
            && let Ok(d) = Deck::load(&self.dir)
            && d != self.saved
        {
            self.deck = d.clone();
            self.saved = d;
            self.undo.clear();
            self.redo.clear();
            self.go(self.n);
        }
    }
    fn prepare(&mut self) {
        while let Ok((c, r)) = self.results.try_recv() {
            if let Some(t) = self.cache.get_mut(&c) {
                *t = Some(r)
            }
        }
        let mut live = HashSet::new();
        for slide in std::iter::once(&self.deck.slides[self.n]).chain(self.deck.slides.iter()) {
            for i in slide {
                if i.empty_text() {
                    continue;
                }
                let c = &i.render_content();
                live.insert(c.clone());
                if !self.cache.contains_key(c) && self.typing.is_none() {
                    self.cache.insert(c.clone(), None);
                    let _ = self.jobs.send(c.clone());
                }
            }
        }
        self.cache.retain(|c, _| live.contains(c));
        if !self.present {
            let videos = &self.deck.slides[self.n];
            let target = videos
                .iter()
                .filter(|i| matches!(i.content, Content::Video(_)))
                .max_by_key(|i| Some(i.id) == self.sel);
            if let Some(item) = target
                && let Content::Video(path) = &item.content
            {
                if self.strip.as_ref().is_none_or(|s| s.path != *path)
                    && let Some(size) = self.tex(&item.render_content()).map(|t| t.size())
                    && let Ok(t) = self
                        .timelines
                        .entry(path.clone())
                        .or_insert_with(|| video::Timeline::probe(&self.dir.join(path)))
                {
                    self.strip = Some(video::Strip::new(&self.dir, path, size, t));
                }
            } else {
                self.strip = None;
            }
        }
        let ids: HashSet<_> = self.deck.slides.iter().flatten().map(|i| i.id).collect();
        self.last_good.retain(|id, _| ids.contains(id));
    }
    fn file_menu(&mut self, ui: &mut Ui) {
        let (toggle, _) = eg::containers::menu::MenuButton::from_button(
            Button::new("")
                .min_size(vec2(34., 34.))
                .fill(BG)
                .stroke(Stroke::NONE)
                .corner_radius(7),
        )
        .ui(ui, |ui| {
            ui.set_max_width(300.);
            ui.set_min_width(206.);
            let path = self.dir.canonicalize().unwrap_or_else(|_| self.dir.clone());
            ui.label(label(&path.join("deck.json").display().to_string()).weak());
            if ui.button("Show in file manager").clicked() {
                if let Err(e) = show_folder(&path) {
                    self.message = e.to_string();
                }
                ui.close();
            }
            ui.separator();
            if ui
                .add_enabled(!self.busy(), Button::new("Export HTML…"))
                .clicked()
            {
                ui.close();
                self.exported = false;
                self.files.push_back(FileJob::Export(self.deck.clone()));
            }
            ui.separator();
            ui.checkbox(&mut self.snap, "Alignment guides")
                .on_hover_text("Hold Alt while dragging to bypass snapping");
        });
        let center = toggle.rect.center();
        for y in [-5., 0., 5.] {
            ui.painter().hline(
                center.x - 8.0..=center.x + 8.,
                center.y + y,
                Stroke::new(1.7_f32, INK),
            );
        }
        toggle.on_hover_text("File and view options");
    }
    fn header(&mut self, ctx: &eg::Context) {
        TopBottomPanel::top("top")
            .exact_height(66.)
            .frame(
                Frame::new()
                    .fill(PAPER)
                    .inner_margin(Margin::symmetric(22, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    self.file_menu(ui);
                    let (logo, _) = ui.allocate_exact_size(vec2(32., 32.), Sense::hover());
                    ui.painter().rect_filled(logo, 8, TEAL);
                    ui.painter().text(
                        logo.center(),
                        Align2::CENTER_CENTER,
                        "Σ",
                        FontId::proportional(24.),
                        PAPER,
                    );
                    if ui.available_width() > 875. {
                        ui.label(RichText::new("TeXStage").strong().size(21.));
                    }
                    if ui.available_width() > 950. {
                        ui.add_space(15.);
                        ui.label(label(" / "));
                        ui.label(
                            RichText::new(
                                self.dir
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .chars()
                                    .take(22)
                                    .collect::<String>(),
                            )
                            .size(15.),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, "▶   Present", true) {
                            self.present = true;
                            self.message.clear();
                            self.stop();
                            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
                        }
                        ui.add_space(9.);
                        if button(ui, "Agent", false) {
                            self.agent.open = !self.agent.open;
                        }
                        if button(ui, "Notes", self.show_notes) {
                            self.show_notes = !self.show_notes;
                        }
                        let element = Button::new(RichText::new("Add element   ▾").size(15.))
                            .corner_radius(7)
                            .fill(BG)
                            .stroke(Stroke::NONE)
                            .min_size(vec2(0., 34.));
                        eg::containers::menu::MenuButton::from_button(element).ui(ui, |ui| {
                            ui.set_min_width(166.);
                            if ui.button("LaTeX").clicked() {
                                self.add(
                                    Content::Latex(r"$\displaystyle E=mc^2$".into()),
                                    Placement {
                                        width: Some(450.),
                                        ..Default::default()
                                    },
                                );
                                ui.close();
                            }
                            for (name, style) in
                                [("Text", BoxStyle::Body), ("Bullets", BoxStyle::Bullets)]
                            {
                                if ui.button(name).clicked() {
                                    self.add(
                                        Content::Text(TextBox::new(style, String::new())),
                                        Placement {
                                            x: Some(480.),
                                            y: Some(454.),
                                            width: Some(960.),
                                        },
                                    );
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui
                                .add_enabled(!self.busy(), Button::new("Place…"))
                                .on_hover_text("Image, video, PDF or plot")
                                .clicked()
                            {
                                self.media(None, Placement::default());
                                ui.close();
                            }
                        });
                        let add = Button::new(RichText::new("+ Slide      ").size(15.))
                            .corner_radius(7)
                            .fill(BG)
                            .stroke(Stroke::NONE)
                            .min_size(vec2(0., 34.));
                        let (menu, _) =
                            eg::containers::menu::MenuButton::from_button(add).ui(ui, |ui| {
                                self.layout_menu(ui);
                            });
                        let at = menu.rect.right_center() - vec2(16., 0.);
                        ui.painter().add(Shape::convex_polygon(
                            vec![at + vec2(-4., -2.), at + vec2(4., -2.), at + vec2(0., 3.)],
                            INK,
                            Stroke::NONE,
                        ));
                    });
                });
            });
    }
    fn layout_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(228.);
        for layout in crate::text::Template::ALL {
            let (r, resp) = ui.allocate_exact_size(vec2(228., 36.), Sense::click());
            let p = ui.painter();
            if resp.hovered() {
                p.rect_filled(r, 5, BG);
            }
            let mini = Rect::from_center_size(r.left_center() + vec2(35., 0.), vec2(52., 29.25));
            p.rect_filled(mini, 2, PAPER);
            p.rect_stroke(mini, 2, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
            let mut sample = Deck::blank();
            layout.insert(&mut sample, 0);
            for field in &sample.slides[0] {
                let at = mini.min + vec2(field.x, field.y) * (52. / 1920.);
                let title = matches!(&field.content,Content::Text(t) if t.style==BoxStyle::Title);
                let w = field.width * 0.026;
                let count = if title || field.y > 500. { 1 } else { 3 };
                for row in 0..count {
                    p.rect_filled(
                        Rect::from_min_size(
                            at + vec2(0., row as f32 * 3.),
                            vec2(w, if title { 2. } else { 1.4 }),
                        ),
                        0,
                        if title { INK } else { MUTED },
                    );
                }
            }
            p.text(
                r.left_center() + vec2(75., 0.),
                Align2::LEFT_CENTER,
                layout.label(),
                FontId::proportional(15.),
                INK,
            );
            if resp.clicked() {
                layout.insert(&mut self.deck, self.n + 1);
                self.go(self.n + 1);
                ui.close();
            }
        }
    }
    fn notes_panel(&mut self, ctx: &eg::Context) {
        if !self.show_notes {
            return;
        }
        TopBottomPanel::bottom("speaker-notes")
            .resizable(true)
            .default_height(135.)
            .min_height(76.)
            .max_height(ctx.available_rect().height().max(180.) * 0.45)
            .frame(Frame::new().fill(PAPER).inner_margin(10))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(format!("Speaker notes   ·   Slide {}", self.n + 1));
                    ui.label(label("Hidden in presentation and HTML export"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            self.show_notes = false;
                        }
                    });
                });
                let mut note = self.deck.notes.get(self.n).cloned().unwrap_or_default();
                ScrollArea::vertical()
                    .id_salt(("notes-scroll", self.n))
                    .show(ui, |ui| {
                        let response = ui.add(
                            TextEdit::multiline(&mut note)
                                .id_salt(("speaker-notes", self.n))
                                .desired_width(f32::INFINITY)
                                .desired_rows(4)
                                .hint_text("Add speaker notes…"),
                        );
                        if response.changed() {
                            self.deck.set_note(self.n, note);
                            self.typing = Some(Instant::now());
                        }
                    });
            });
    }
    fn rail(&mut self, ctx: &eg::Context) {
        SidePanel::left("slides")
            .resizable(false)
            .exact_width(188.)
            .frame(Frame::new().fill(PAPER).inner_margin(18))
            .show(ctx, |ui| {
                if let Some(pos) = ctx.input(|i| {
                    i.pointer
                        .any_pressed()
                        .then(|| i.pointer.interact_pos())
                        .flatten()
                }) {
                    self.rail_focus = ui.max_rect().contains(pos);
                }
                if self.rail_focus && self.sel.is_none() && !ctx.wants_keyboard_input() {
                    let delta = ctx.input(|i| {
                        i.key_pressed(Key::ArrowDown) as isize
                            - i.key_pressed(Key::ArrowUp) as isize
                    });
                    let next = self
                        .n
                        .saturating_add_signed(delta)
                        .min(self.deck.slides.len() - 1);
                    if next != self.n {
                        self.go(next);
                    }
                }
                ui.label(label(&format!("SLIDES     {}", self.deck.slides.len())));
                ui.add_space(7.);
                ScrollArea::vertical().show(ui, |ui| {
                    let mut boxes = vec![];
                    for n in 0..self.deck.slides.len() {
                        let (r, _) = ui.allocate_exact_size(vec2(150., 84.375), Sense::hover());
                        let response = ui
                            .interact(r, Id::new(("slide-thumb", n)), Sense::click_and_drag())
                            .on_hover_cursor(CursorIcon::Grab);
                        if self.follow_slide && n == self.n {
                            ui.scroll_to_rect(r.expand(4.), None);
                            self.follow_slide = false;
                        }
                        if response.dragged() {
                            ctx.set_cursor_icon(CursorIcon::Grabbing);
                        }
                        boxes.push(r);
                        if response.clicked() {
                            ctx.memory_mut(|m| m.stop_text_input());
                            self.go(n)
                        }
                        let mut removed = false;
                        response.context_menu(|ui| {
                            if ui.button("Duplicate slide").clicked() {
                                let mut copy = self.deck.slides[n].clone();
                                for item in &mut copy {
                                    item.id = self.deck.next_id;
                                    self.deck.next_id += 1;
                                }
                                self.deck.slides.insert(n + 1, copy);
                                if !self.deck.backgrounds.is_empty() {
                                    self.deck.backgrounds.insert(n + 1, self.deck.background(n));
                                }
                                if !self.deck.notes.is_empty() {
                                    self.deck.notes.insert(n + 1, self.deck.notes[n].clone());
                                }
                                self.go(n + 1);
                                ui.close();
                            }
                            if ui.add_enabled(n > 0, Button::new("Move up")).clicked() {
                                self.deck.move_slide(n, n - 1);
                                self.go(n - 1);
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    n + 1 < self.deck.slides.len(),
                                    Button::new("Move down"),
                                )
                                .clicked()
                            {
                                self.deck.move_slide(n, n + 1);
                                self.go(n + 1);
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    self.deck.slides.len() > 1,
                                    Button::new("Remove slide"),
                                )
                                .clicked()
                            {
                                self.deck.slides.remove(n);
                                if !self.deck.backgrounds.is_empty() {
                                    self.deck.backgrounds.remove(n);
                                }
                                if !self.deck.notes.is_empty() {
                                    self.deck.notes.remove(n);
                                }
                                self.go(n);
                                removed = true;
                                ui.close();
                            }
                        });
                        if removed {
                            break;
                        }
                        let [red, green, blue] = self.deck.background(n);
                        ui.painter()
                            .rect_filled(r, 4, Color32::from_rgb(red, green, blue));
                        let p = ui.painter_at(r);
                        for i in &self.deck.slides[n] {
                            if let Some(t) = self.tex(&i.render_content()) {
                                paint(&p, bounds(r, i, t.size_vec2()), t.id())
                            } else if let Some(t) = self.last_good.get(&i.id) {
                                let mut tid = t.id();
                                if self.sel == Some(i.id)
                                    && let Content::Video(path) = &i.content
                                    && let Some(strip) =
                                        self.strip.as_mut().filter(|s| &s.path == path)
                                    && let Some(Ok(timeline)) = self.timelines.get(path)
                                    && let Some(preview) =
                                        strip.preview(ui.ctx(), timeline, i.playback.poster_ms)
                                {
                                    tid = preview;
                                }
                                paint(&p, bounds(r, i, t.size_vec2()), tid)
                            }
                        }
                        let active = n == self.n;
                        ui.painter().rect_stroke(
                            r,
                            4,
                            if active {
                                Stroke::new(2.0_f32, TEAL)
                            } else {
                                Stroke::new(1.0_f32, LINE)
                            },
                            StrokeKind::Inside,
                        );
                        ui.label(
                            RichText::new(format!("{:02}", n + 1))
                                .size(12.)
                                .color(if active { TEAL } else { MUTED }),
                        );
                        ui.add_space(6.);
                    }
                    let active = ctx.dragged_id().or_else(|| ctx.drag_stopped_id());
                    if let Some(from) =
                        (0..boxes.len()).find(|&n| active == Some(Id::new(("slide-thumb", n))))
                        && let Some(pos) =
                            ctx.input(|i| i.pointer.interact_pos().or(i.pointer.latest_pos()))
                        && ui.clip_rect().expand(6.).contains(pos)
                    {
                        let clip = ui.clip_rect();
                        let slot = boxes.partition_point(|r| r.center().y < pos.y);
                        let y = boxes
                            .get(slot)
                            .map_or_else(|| boxes.last().unwrap().bottom() + 4., |r| r.top() - 4.)
                            .clamp(clip.top() + 2., clip.bottom() - 2.);
                        let x = boxes[0].left();
                        ui.painter().line_segment(
                            [pos2(x, y), pos2(x + 150., y)],
                            Stroke::new(3.0_f32, TEAL),
                        );
                        ui.painter()
                            .rect_filled(boxes[from], 4, Color32::from_black_alpha(55));
                        if ctx.drag_stopped_id() == active {
                            let to = slot - usize::from(slot > from);
                            if from != to {
                                self.deck.move_slide(from, to);
                            }
                            self.go(to);
                        } else {
                            let speed = (clip.top() + 30. - pos.y).max(0.)
                                - (pos.y - clip.bottom() + 30.).max(0.);
                            if speed != 0. {
                                ui.scroll_with_delta(vec2(0., speed * 0.5));
                                ctx.request_repaint();
                            }
                        }
                    }
                });
            });
    }
    fn panel(&mut self, ctx: &eg::Context, frame: &mut eframe::Frame) {
        SidePanel::right("properties")
            .exact_width(264.)
            .resizable(false)
            .frame(Frame::new().fill(PAPER).inner_margin(19))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Slide properties").size(18.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(label(&format!("{:02}", self.n + 1)));
                    });
                });
                ui.push_id(("slide-background", self.n), |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Background");
                        let mut color = self.deck.background(self.n);
                        if ui
                            .color_edit_button_srgb(&mut color)
                            .on_hover_text("Change this slide’s background")
                            .changed()
                        {
                            self.deck.set_background(self.n, color);
                        }
                        if ui
                            .small_button("Reset")
                            .on_hover_text("Reset this slide to white")
                            .clicked()
                        {
                            self.deck.set_background(self.n, [255; 3]);
                        }
                    });
                });
                ui.separator();
                let Some(id) = self.sel else { return };
                let Some(item) = self.deck.slides[self.n].iter_mut().find(|i| i.id == id) else {
                    return;
                };
                let title = match item.content {
                    Content::Text(_) => "Text",
                    Content::Latex(_) => "LaTeX",
                    Content::Video(_) => "Video",
                    Content::Poster(_, _) => unreachable!(),
                    Content::Pdf { .. } => "PDF",
                    Content::Wasm(_) => "Interactive plot",
                    _ => "Image",
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).size(20.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("×").clicked() {
                            self.sel = None;
                            self.inline = None;
                        }
                    });
                });
                let mut play = false;
                let mut remove = false;
                ScrollArea::vertical()
                    .id_salt(("property-scroll", id))
                    .show(ui, |ui| {
                        ui.add_space(10.);
                        let key = item.render_content();
                        match &mut item.content {
                            Content::Text(t) => {
                                let prev = t.style;
                                ui.label(label("Style"));
                                ComboBox::from_id_salt("box-style")
                                    .selected_text(t.style.label())
                                    .width(206.)
                                    .show_ui(ui, |ui| {
                                        for choice in [
                                            BoxStyle::Title,
                                            BoxStyle::Body,
                                            BoxStyle::Bullets,
                                            BoxStyle::Block,
                                            BoxStyle::Example,
                                            BoxStyle::Alert,
                                        ] {
                                            ui.selectable_value(
                                                &mut t.style,
                                                choice,
                                                choice.label(),
                                            );
                                        }
                                    });
                                if prev != t.style && t.size == prev.size() {
                                    t.size = t.style.size()
                                }
                                ui.horizontal(|ui| {
                                    ui.label("Size");
                                    ui.add(
                                        DragValue::new(&mut t.size).range(16..=144).suffix(" px"),
                                    );
                                });
                                if t.style.block() {
                                    ui.label(label("Heading"));
                                    if ui
                                        .add(
                                            TextEdit::singleline(&mut t.heading)
                                                .hint_text(t.style.label())
                                                .desired_width(204.),
                                        )
                                        .changed()
                                    {
                                        self.typing = Some(Instant::now())
                                    }
                                }
                                if button(ui, "Edit on slide", false) {
                                    self.inline = Some(id);
                                    self.focus = true
                                }
                                ui.label(label(if t.style == BoxStyle::Bullets {
                                    "One bullet per line. Use $…$ for math."
                                } else {
                                    "Double-click to edit. Use $…$ for math."
                                }));
                                if let Some(Some(Err(e))) = self.cache.get(&key) {
                                    ui.colored_label(Color32::DARK_RED, e);
                                }
                            }
                            Content::Latex(s) => {
                                ui.label(label("SOURCE"));
                                let text = ui.add(
                                    TextEdit::multiline(s)
                                        .code_editor()
                                        .desired_rows(7)
                                        .desired_width(204.)
                                        .margin(9),
                                );
                                if self.focus {
                                    text.request_focus();
                                    self.focus = false
                                }
                                if let Some(Some(Err(e))) = self.cache.get(&item.render_content()) {
                                    ui.colored_label(Color32::DARK_RED, e);
                                }
                                if text.changed() {
                                    self.typing = Some(Instant::now());
                                }
                            }
                            Content::Pdf { path, page, pages } => {
                                ui.label(path.as_str());
                                ui.horizontal(|ui| {
                                    ui.label("Page");
                                    if ui.add_enabled(*page > 1, Button::new("‹")).clicked() {
                                        *page -= 1
                                    }
                                    ui.add(DragValue::new(page).range(1..=*pages));
                                    ui.label(format!("of {pages}"));
                                    if ui.add_enabled(*page < *pages, Button::new("›")).clicked()
                                    {
                                        *page += 1
                                    }
                                });
                            }
                            Content::Image(path) | Content::Wasm(path) => {
                                ui.label(path.as_str());
                            }
                            Content::Poster(_, _) => unreachable!(),
                            Content::Video(path) => {
                                ui.label(path.as_str());
                                let slot = self.slots.iter_mut().find(|s| s.item == Some(id));
                                let position = slot.as_ref().map(|s| s.position);
                                let playing = slot.as_ref().is_some_and(|s| !s.paused);
                                let mut stop = false;
                                ui.horizontal(|ui| {
                                    play = button(ui, if playing { "Pause" } else { "Play" }, true);
                                    stop = ui
                                        .add_enabled(position.is_some(), Button::new("Stop"))
                                        .clicked();
                                });
                                let old = item.playback;
                                match self.timelines.entry(path.clone()).or_insert_with(|| {
                                    video::Timeline::probe(&self.dir.join(&*path))
                                }) {
                                    Ok(t) => t.controls(ui, &mut item.playback, position),
                                    Err(e) => {
                                        ui.colored_label(Color32::DARK_RED, e.to_string());
                                    }
                                }
                                if let Some(slot) = slot
                                    && (stop || old != item.playback)
                                {
                                    slot.stop();
                                }
                                if old.poster_ms != item.playback.poster_ms {
                                    self.typing = Some(Instant::now());
                                }
                                if let Some(Some(Err(e))) = self.cache.get(&key) {
                                    ui.colored_label(Color32::DARK_RED, e);
                                }
                            }
                        }
                        ui.add_space(12.);
                        ui.separator();
                        ui.add_space(8.);
                        ui.label(label("Placement"));
                        Grid::new("position")
                            .spacing(vec2(18., 12.))
                            .show(ui, |ui| {
                                for (key, v) in [
                                    ("X", &mut item.x),
                                    ("Y", &mut item.y),
                                    ("Width", &mut item.width),
                                ] {
                                    ui.label(key);
                                    let mut drag = DragValue::new(v).speed(1.).suffix(" px");
                                    if key == "Width" {
                                        drag = drag.range(1.0..=7680.)
                                    }
                                    ui.add_sized([132., 28.], drag);
                                    ui.end_row();
                                }
                            });
                        ui.add_space(15.);
                        remove = button(ui, "Remove", false);
                    });
                if remove {
                    self.remove()
                } else if play && let Err(e) = self.playback(id, frame) {
                    self.message = e.to_string()
                }
            });
    }
    fn slide_bounds(&self, item: &Item) -> Rect {
        let size = self
            .tex(&item.render_content())
            .or_else(|| self.last_good.get(&item.id))
            .map_or(vec2(5., 1.), |t| t.size_vec2());
        let mut rect = bounds(guides::slide(), item, size);
        if let Content::Text(t) = &item.content
            && item.empty_text()
        {
            rect.set_height(t.size as f32 * 1.4);
        }
        rect
    }
    fn drag_object(&mut self, ctx: &eg::Context, z: f32) -> guides::Guides {
        let active = ctx.dragged_id().or_else(|| ctx.drag_stopped_id());
        let items = &self.deck.slides[self.n];
        let target = items.iter().enumerate().find(|(_, i)| {
            active == Some(Id::new(("item", i.id))) || active == Some(Id::new(("resize", i.id)))
        });
        let Some((idx, item)) = target else {
            self.drag = None;
            return guides::Guides::default();
        };
        let resize = active == Some(Id::new(("resize", item.id)));
        let text = matches!(item.content, Content::Text(_));
        let (pos, press, alt) = ctx.input(|i| {
            (
                i.pointer.latest_pos(),
                i.pointer.press_origin(),
                i.modifiers.alt,
            )
        });
        let Some(pos) = pos else {
            return guides::Guides::default();
        };
        if self.drag.as_ref().is_none_or(|d| d.id != item.id) {
            self.drag = Some(guides::Drag {
                id: item.id,
                start: self.slide_bounds(item),
                origin: press.unwrap_or(pos),
            });
        }
        let raw = self.drag.as_ref().unwrap().candidate(pos, z, resize, text);
        let (rect, lines) = if self.snap && !alt {
            let others: Vec<_> = items
                .iter()
                .filter(|i| i.id != item.id)
                .map(|i| self.slide_bounds(i))
                .collect();
            guides::align(raw, &others, 5. / z, resize, text)
        } else {
            (raw, guides::Guides::default())
        };
        let item = &mut self.deck.slides[self.n][idx];
        item.x = rect.left();
        item.y = rect.top();
        item.width = rect.width().min(7680.);
        if resize && text {
            self.typing = Some(Instant::now());
        }
        if ctx.dragged_id().is_none() {
            self.drag = None;
            self.sel = Some(item.id);
            ctx.request_repaint();
            return guides::Guides::default();
        }
        lines
    }
    fn canvas(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let area = ui.max_rect().shrink(if self.present { 0. } else { 40. });
        let z = (area.width() / 1920.).min(area.height() / 1080.);
        let r = Rect::from_center_size(area.center(), vec2(1920., 1080.) * z);
        let [red, green, blue] = self.deck.background(self.n);
        let background = Color32::from_rgb(red, green, blue);
        if !self.present {
            for i in 1..=7 {
                ui.painter().rect_filled(
                    r.expand(i as f32).translate(vec2(0., 3.)),
                    4,
                    Color32::from_black_alpha(2),
                );
            }
            let bg = ui.interact(r, Id::new("paper"), Sense::click());
            if bg.double_clicked()
                && let Some(point) = bg.interact_pointer_pos()
            {
                let pos = (point - r.min) / z;
                self.add(
                    Content::Text(TextBox::new(BoxStyle::Body, String::new())),
                    Placement {
                        x: Some(pos.x.min(1640.)),
                        y: Some(pos.y.min(980.)),
                        width: Some((1820. - pos.x).clamp(180., 900.)),
                    },
                );
            } else if bg.clicked() {
                self.sel = None
            }
            if self.deck.slides[self.n].is_empty() {
                ui.painter().rect_filled(r, 1, background);
                let dark = background.intensity() < 0.5;
                ui.painter().text(
                    r.center() - vec2(0., 20.),
                    Align2::CENTER_CENTER,
                    "Drop a PDF, image or video here",
                    FontId::proportional(22.),
                    if dark { PAPER } else { INK },
                );
                ui.painter().text(
                    r.center() + vec2(0., 17.),
                    Align2::CENTER_CENTER,
                    "Double-click to add text, or choose LaTeX for equations",
                    FontId::proportional(15.),
                    if dark { LINE } else { MUTED },
                );
            }
            let (files, at) = ui.input(|i| (i.raw.dropped_files.clone(), i.pointer.latest_pos()));
            for file in files {
                if let Some(path) = file.path {
                    let a = (at.unwrap_or(r.center()) - r.min) / z;
                    self.media(
                        Some(path),
                        Placement {
                            x: Some((a.x - 350.).clamp(0., 1220.)),
                            y: Some((a.y - 197.).clamp(0., 680.)),
                            width: None,
                        },
                    );
                }
            }
        }
        let p = ui.painter_at(r);
        if self.present || !self.deck.slides[self.n].is_empty() {
            p.rect_filled(r, 0, background);
        }
        if self.present {
            let pending = self
                .deck
                .slides
                .iter()
                .flatten()
                .find(|i| !i.empty_text() && self.tex(&i.render_content()).is_none());
            if let Some(item) = pending {
                let msg = match self.cache.get(&item.render_content()) {
                    Some(Some(Err(e))) => format!("Item {} · {}   (Esc to edit)", item.id, e),
                    _ => "Preparing slides…".into(),
                };
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    msg,
                    FontId::proportional(18.),
                    MUTED,
                );
                return;
            }
        }
        let guides = if self.present {
            guides::Guides::default()
        } else {
            self.drag_object(ui.ctx(), z)
        };
        let mut play = vec![];
        for item in &mut self.deck.slides[self.n] {
            let id = item.id;
            let empty = item.empty_text();
            if self.present && empty {
                continue;
            }
            let preview = self
                .cache
                .get(&item.render_content())
                .and_then(|t| t.as_ref());
            let tex = preview.and_then(|a| a.as_ref().ok());
            if matches!(
                item.content,
                Content::Latex(_) | Content::Text(_) | Content::Video(_)
            ) && let Some(t) = tex
            {
                self.last_good.insert(id, t.clone());
            }
            let tex = tex.or_else(|| self.last_good.get(&id));
            let size = tex.map_or(vec2(5., 1.), |t| t.size_vec2());
            let mut rect = bounds(r, item, size);
            if let Content::Text(t) = &mut item.content {
                if !self.present && self.inline == Some(id) && self.sel == Some(id) {
                    let font = (t.size as f32 * z).max(12.);
                    let mut edit_rect = rect;
                    edit_rect.set_height(rect.height().max(font * 1.75));
                    let bullets = t.style == BoxStyle::Bullets;
                    let mut margin = Margin::same(4);
                    if bullets {
                        margin.left = font as i8 + 4;
                    }
                    let mut edit_ui =
                        ui.new_child(UiBuilder::new().max_rect(edit_rect).id_salt(("box", id)));
                    let output = TextEdit::multiline(&mut t.body)
                        .id_salt(("inline", id))
                        .font(FontId::proportional(font))
                        .desired_width((rect.width() - margin.sum().x).max(32.))
                        .desired_rows(1)
                        .hint_text(if t.style == BoxStyle::Bullets {
                            "One bullet per line"
                        } else {
                            "Type here"
                        })
                        .margin(margin)
                        .show(&mut edit_ui);
                    if bullets {
                        let mut start = true;
                        for row in &output.galley.rows {
                            if start {
                                let point = output.galley_pos + row.rect().left_center().to_vec2()
                                    - vec2(font * 0.55, 0.);
                                let d = font * 0.2;
                                ui.painter().add(Shape::convex_polygon(
                                    vec![
                                        point + vec2(-d, -d),
                                        point + vec2(-d, d),
                                        point + vec2(d, 0.),
                                    ],
                                    Color32::from_rgb(37, 70, 145),
                                    Stroke::NONE,
                                ));
                            }
                            start = row.ends_with_newline;
                        }
                    }
                    let resp = output.response;
                    if self.focus {
                        resp.request_focus();
                        self.focus = false;
                    } else if resp.lost_focus() || !resp.has_focus() {
                        self.inline = None;
                    }
                    if resp.changed() {
                        self.typing = Some(Instant::now());
                    }
                    ui.painter().rect_stroke(
                        resp.rect,
                        2,
                        Stroke::new(1.0_f32, TEAL),
                        StrokeKind::Outside,
                    );
                    continue;
                }
                if !self.present && empty {
                    rect.set_height(t.size as f32 * z * 1.4);
                    p.text(
                        rect.left_center(),
                        Align2::LEFT_CENTER,
                        match t.style {
                            BoxStyle::Title => "Double-click to add a title",
                            BoxStyle::Bullets => "Double-click to add bullets",
                            BoxStyle::Body if t.heading.is_empty() => "Double-click to add text",
                            _ if !t.heading.is_empty() => t.heading.as_str(),
                            _ => t.style.label(),
                        },
                        FontId::proportional(t.size as f32 * z),
                        MUTED,
                    );
                }
            }
            if empty {
                p.rect_stroke(rect, 2, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
            } else if let Some(t) = tex {
                let mut tid = t.id();
                if !self.present
                    && self.sel == Some(id)
                    && preview.is_none_or(|p| p.is_err())
                    && let Content::Video(path) = &item.content
                    && let Some(strip) = self.strip.as_mut().filter(|s| &s.path == path)
                    && let Some(Ok(timeline)) = self.timelines.get(path)
                    && let Some(id) = strip.preview(ui.ctx(), timeline, item.playback.poster_ms)
                {
                    tid = id;
                }
                if let Some(slot) = self.slots.iter_mut().find(|s| s.item == Some(id)) {
                    match slot.draw() {
                        Ok(true) => tid = slot.id,
                        Ok(false) => (),
                        Err(e) => {
                            slot.stop();
                            self.message = e.to_string();
                        }
                    }
                } else if self.present
                    && matches!(item.content, Content::Video(_))
                    && self.message.is_empty()
                {
                    play.push(id)
                }
                if let Content::Wasm(path) = &item.content {
                    let plot = self
                        .plots
                        .entry(id)
                        .or_insert_with(|| plot::Plot::load(&self.dir.join(path)));
                    let pointer = ui
                        .input(|i| i.pointer.hover_pos())
                        .filter(|pt| self.present && rect.contains(*pt))
                        .unwrap_or(rect.center());
                    let uv = (pointer - rect.min) / rect.size();
                    let pressed = self.present && ui.input(|i| i.pointer.primary_down());
                    let layer = p.with_clip_rect(rect.intersect(r));
                    match plot.as_mut() {
                        Ok(m) => {
                            match m.lines(m.start.elapsed().as_secs_f32(), uv.x, uv.y, pressed) {
                                Ok(lines) => {
                                    for [x, y, u, v, w, r, g, b] in lines {
                                        let scale = rect.width() / 960.;
                                        layer.line_segment(
                                            [
                                                rect.min + vec2(x, y) * scale,
                                                rect.min + vec2(u, v) * scale,
                                            ],
                                            Stroke::new(
                                                w * scale,
                                                Color32::from_rgb(r as _, g as _, b as _),
                                            ),
                                        );
                                    }
                                    animate(ui.ctx());
                                }
                                Err(e) => {
                                    self.message = e.to_string();
                                    *plot = Err(e);
                                }
                            }
                        }
                        Err(_) => paint(&p, rect, tid),
                    }
                } else {
                    paint(&p, rect, tid);
                }
            } else if !self.present {
                let msg = match preview {
                    Some(Err(e)) => e.as_str(),
                    _ => "Rendering…",
                };
                p.rect_filled(rect, 4, BG);
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    msg,
                    FontId::proportional(14.),
                    MUTED,
                );
            }
            if self.present {
                continue;
            }
            let clickable = tex.map_or(rect, |t| hit_rect(rect, t.hit));
            let response = ui
                .interact(
                    clickable.intersect(r),
                    Id::new(("item", id)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Grab);
            if response.clicked() {
                self.sel = Some(id)
            }
            if response.double_clicked() {
                if matches!(item.content, Content::Video(_)) {
                    play.push(id)
                } else {
                    if matches!(item.content, Content::Text(_)) {
                        self.inline = Some(id);
                    }
                    self.focus = true
                }
            }
            if self.sel == Some(id) || response.dragged() {
                ui.painter().rect_stroke(
                    rect.expand(4.),
                    2,
                    Stroke::new(1.5_f32, TEAL),
                    StrokeKind::Outside,
                );
                let is_text = matches!(item.content, Content::Text(_));
                let grip = if is_text {
                    rect.right_center() + vec2(4., 0.)
                } else {
                    rect.max + vec2(4., 4.)
                };
                let h = Rect::from_center_size(
                    grip,
                    if is_text {
                        vec2(8., 18.)
                    } else {
                        Vec2::splat(11.)
                    },
                );
                ui.painter().rect_filled(h, 3, TEAL);
                ui.interact(h.expand(4.), Id::new(("resize", id)), Sense::drag())
                    .on_hover_cursor(if is_text {
                        CursorIcon::ResizeHorizontal
                    } else {
                        CursorIcon::ResizeNwSe
                    });
            } else if response.hovered() {
                p.rect_stroke(
                    rect.expand(3.),
                    2,
                    Stroke::new(1.0_f32, TEAL),
                    StrokeKind::Outside,
                );
            }
        }
        guides.paint(&p, r, z);
        for id in play {
            if let Err(e) = self.playback(id, frame) {
                self.message = e.to_string()
            }
        }
    }
}
impl eframe::App for Editor {
    fn update(&mut self, ctx: &eg::Context, frame: &mut eframe::Frame) {
        if self
            .typing
            .is_some_and(|t| t.elapsed() > Duration::from_millis(380))
        {
            self.typing = None;
        }
        self.poll_files(ctx);
        self.poll();
        if !self.present {
            let can_undo = !ctx.wants_keyboard_input() || self.agent.prompt_has_focus(ctx);
            // Use modifiers at key-down, even if Ctrl was released before this frame.
            let shortcut = can_undo
                .then(|| {
                    ctx.input_mut(|i| {
                        [true, false].into_iter().find(|&redo| {
                            let mut modifiers = eg::Modifiers::COMMAND;
                            modifiers.shift = redo;
                            i.consume_key(modifiers, Key::Z)
                        })
                    })
                })
                .flatten();
            if let Some(redo) = shortcut {
                self.restore(redo);
            } else if let Some(next) = self.agent.advance(&self.deck, self.agent_ready(ctx)) {
                self.apply_agent(next);
            }
        }
        self.prepare();
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.present {
                self.present = false;
                self.stop();
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false))
            }
            self.sel = None;
            self.inline = None;
        }
        if !ctx.wants_keyboard_input() {
            if !self.present
                && self.sel.is_some()
                && ctx.input(|i| {
                    i.key_pressed(Key::ArrowLeft)
                        || i.key_pressed(Key::ArrowRight)
                        || i.key_pressed(Key::ArrowUp)
                        || i.key_pressed(Key::ArrowDown)
                })
            {
                let delta = ctx.input(|i| {
                    vec2(
                        (i.key_pressed(Key::ArrowRight) as i8 - i.key_pressed(Key::ArrowLeft) as i8)
                            as f32,
                        (i.key_pressed(Key::ArrowDown) as i8 - i.key_pressed(Key::ArrowUp) as i8)
                            as f32,
                    ) * if i.modifiers.shift { 10. } else { 1. }
                });
                if let Some(item) = self.deck.slides[self.n]
                    .iter_mut()
                    .find(|i| Some(i.id) == self.sel)
                {
                    item.x += delta.x;
                    item.y += delta.y;
                }
            } else {
                if ctx.input(|i| i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::PageDown))
                    && self.n + 1 < self.deck.slides.len()
                {
                    self.go(self.n + 1)
                }
                if ctx.input(|i| i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::PageUp))
                    && self.n > 0
                {
                    self.go(self.n - 1)
                }
            }
            if self.present {
                if ctx.input(|i| i.key_pressed(Key::Space)) {
                    for s in &mut self.slots {
                        s.toggle()
                    }
                }
            } else {
                if ctx.input(|i| i.key_pressed(Key::Delete)) {
                    self.remove()
                }
            }
        }
        if !self.present {
            self.header(ctx);
            TopBottomPanel::bottom("status")
                .exact_height(34.)
                .frame(
                    Frame::new()
                        .fill(PAPER)
                        .inner_margin(Margin::symmetric(20, 0)),
                )
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        if ui
                            .add_enabled(
                                !self.conflict && !self.undo.is_empty(),
                                Button::new("Undo").frame(false),
                            )
                            .on_hover_text("Ctrl+Z")
                            .clicked()
                        {
                            self.restore(false);
                        }
                        if ui
                            .add_enabled(
                                !self.conflict && !self.redo.is_empty(),
                                Button::new("Redo").frame(false),
                            )
                            .on_hover_text("Ctrl+Shift+Z")
                            .clicked()
                        {
                            self.restore(true);
                        }
                        ui.label(label(&format!(
                            "Slide {} of {}      /      1920 × 1080",
                            self.n + 1,
                            self.deck.slides.len()
                        )));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if self.conflict {
                                if ui.button("Reload disk").clicked()
                                    && let Ok(d) = Deck::load(&self.dir)
                                {
                                    self.saved = d.clone();
                                    self.deck = d;
                                    self.go(self.n);
                                    self.history = false;
                                    self.undo.clear();
                                    self.redo.clear();
                                    self.conflict = false;
                                    self.message.clear();
                                }
                                if ui
                                    .add_enabled(!self.busy(), Button::new("Save copy"))
                                    .clicked()
                                {
                                    self.files.push_back(FileJob::Copy(self.deck.clone()));
                                }
                                ui.colored_label(Color32::DARK_RED, &self.message);
                            } else if !self.message.is_empty() {
                                if ui.small_button("×").clicked() {
                                    self.message.clear()
                                }
                                ui.colored_label(Color32::DARK_RED, &self.message);
                            } else {
                                ui.label(label(if self.busy() {
                                    "Working on files…"
                                } else if self.exported {
                                    "HTML exported"
                                } else if self.saved == self.deck {
                                    "Saved"
                                } else {
                                    "Editing"
                                }));
                            }
                        });
                    });
                });
            if let Some(next) =
                self.agent
                    .show(ctx, &self.deck, self.n, self.sel, self.agent_ready(ctx))
            {
                self.apply_agent(next);
            }
            self.rail(ctx);
            self.panel(ctx, frame);
            self.notes_panel(ctx);
        }
        CentralPanel::default()
            .frame(Frame::new().fill(if self.present { Color32::BLACK } else { BG }))
            .show(ctx, |ui| self.canvas(ui, frame));
        if ctx.input(|i| i.viewport().close_requested())
            || (!ctx.input(|i| i.pointer.any_down()) && self.typing.is_none())
        {
            self.save()
        }
        if (self.conflict || self.busy()) && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        if self.slots.iter().any(|s| s.item.is_some() && !s.paused) {
            animate(ctx)
        } else {
            ctx.request_repaint_after(Duration::from_millis(120))
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.stop()
    }
}

#[test]
fn title_overlay_leaves_video_selectable() -> Result<()> {
    let img = typeset(
        r"\begin{tikzpicture}[x=1pt,y=1pt]
\path[use as bounding box] (0,0) rectangle (958,538);
\fill[black] (539,0) rectangle (958,538);
\end{tikzpicture}",
    )?;
    let overlay = hit_rect(guides::slide(), alpha_bounds(&img));
    assert!(!overlay.contains(pos2(540., 540.)));
    assert!(overlay.contains(pos2(1550., 540.)));
    assert!((overlay.left() - 1080.).abs() < 4.);
    Ok(())
}

#[test]
fn drag_thumbnail_and_follow_selection() -> Result<()> {
    let mut deck = Deck::blank();
    for n in 0..10 {
        if n > 0 {
            deck.slides.push(vec![])
        }
        deck.add(n, Content::Latex(format!("{n}")), Placement::default());
    }
    deck.set_note(0, "first".into());
    deck.set_background(0, [9, 10, 11]);
    deck.set_background(1, [20, 21, 22]);
    let mut editor = Editor::new(
        PathBuf::new(),
        deck,
        0,
        false,
        mpsc::channel().0,
        mpsc::channel().1,
    )?;
    let ctx = eg::Context::default();
    let tick = |ed: &mut Editor, events| {
        let input = eg::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.))),
            events,
            focused: true,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            ed.rail(ctx);
        });
    };
    let mouse = |pos, pressed| eg::Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    let top = pos2(65., 80.);
    let third = pos2(65., 375.);
    tick(&mut editor, vec![]);
    tick(
        &mut editor,
        vec![eg::Event::PointerMoved(top), mouse(top, true)],
    );
    tick(&mut editor, vec![eg::Event::PointerMoved(third)]);
    tick(&mut editor, vec![mouse(third, false)]);
    assert!(editor.rail_focus);
    assert_eq!(editor.n, 2);
    assert_eq!(editor.deck.notes[2], "first");
    assert_eq!(editor.deck.background(2), [9, 10, 11]);
    assert_eq!(editor.deck.background(0), [20, 21, 22]);
    assert_eq!(editor.deck.background(1), [255; 3]);
    assert_eq!(editor.deck.slides[2][0].id, 1);
    tick(
        &mut editor,
        vec![eg::Event::PointerMoved(top), mouse(top, true)],
    );
    tick(&mut editor, vec![mouse(top, false)]);
    assert_eq!(editor.n, 0);
    let key = |key, pressed| eg::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    for _ in 0..9 {
        tick(
            &mut editor,
            vec![key(Key::ArrowDown, true), key(Key::ArrowDown, false)],
        );
    }
    assert_eq!(editor.n, 9);
    for _ in 0..40 {
        tick(&mut editor, vec![]);
    }
    assert!(
        ctx.read_response(Id::new(("slide-thumb", 9usize)))
            .unwrap()
            .rect
            .bottom()
            <= 800.
    );
    tick(
        &mut editor,
        vec![key(Key::ArrowUp, true), key(Key::ArrowUp, false)],
    );
    assert_eq!(editor.n, 8);

    Ok(())
}
