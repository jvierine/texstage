mod agent;
mod codex;
mod guides;
mod text;
use text::{Style as BoxStyle, TextBox};
mod editor;
mod plot;
mod video;
mod web;
use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Parser)]
#[command(
    version,
    about = "Open a deck directory or edit it headlessly. Only open trusted LaTeX."
)]
struct Args {
    #[arg(default_value = "Untitled")]
    deck: PathBuf,
    #[command(subcommand)]
    action: Option<Action>,
    #[arg(long, default_value_t = 1, global = true)]
    slide: usize,
}
#[derive(Subcommand)]
enum Action {
    Mcp,
    ReadRequest {
        id: u64,
    },
    Propose,
    Chats,
    New,
    Demo,
    Show,
    AddSlide {
        #[arg(long, value_enum, default_value = "blank")]
        layout: text::Template,
    },
    Text {
        source: String,
        #[arg(long, value_enum, default_value = "body")]
        style: BoxStyle,
        #[arg(long)]
        heading: Option<String>,
        #[arg(long)]
        size: Option<u16>,
        #[command(flatten)]
        position: Placement,
    },
    Latex {
        source: String,
        #[command(flatten)]
        position: Placement,
    },
    Import {
        file: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[command(flatten)]
        position: Placement,
    },
    Move {
        id: u64,
        #[command(flatten)]
        position: Placement,
    },
    Edit {
        id: u64,
        source: String,
    },
    Delete {
        id: u64,
    },
    Render {
        output: PathBuf,
    },
    Html {
        output: PathBuf,
        #[arg(long)]
        separate_videos: bool,
    },
    Present,
}
#[derive(clap::Args, Default)]
struct Placement {
    #[arg(long)]
    x: Option<f32>,
    #[arg(long)]
    y: Option<f32>,
    #[arg(long)]
    width: Option<f32>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Deck {
    next_id: u64,
    slides: Vec<Vec<Item>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    notes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    backgrounds: Vec<[u8; 3]>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
struct Item {
    id: u64,
    x: f32,
    y: f32,
    width: f32,
    content: Content,
    #[serde(default, skip_serializing_if = "video::Settings::is_default")]
    playback: video::Settings,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug, Hash, Eq)]
#[serde(rename_all = "snake_case")]
enum Content {
    Text(TextBox),
    Latex(String),
    Pdf {
        path: String,
        page: u32,
        pages: u32,
    },
    Image(String),
    Video(String),
    #[serde(skip)]
    Poster(String, u64),
    Wasm(String),
}
impl Item {
    fn place(&mut self, p: Placement) {
        self.x = p.x.unwrap_or(self.x);
        self.y = p.y.unwrap_or(self.y);
        self.width = p.width.unwrap_or(self.width);
    }
}
impl Deck {
    fn blank() -> Self {
        Self {
            next_id: 1,
            slides: vec![vec![]],
            notes: vec![],
            backgrounds: vec![],
        }
    }
    fn background(&self, n: usize) -> [u8; 3] {
        self.backgrounds.get(n).copied().unwrap_or([255; 3])
    }
    fn set_background(&mut self, n: usize, color: [u8; 3]) {
        self.backgrounds.resize(self.slides.len(), [255; 3]);
        self.backgrounds[n] = color;
        if self.backgrounds.iter().all(|c| *c == [255; 3]) {
            self.backgrounds.clear();
        }
    }
    fn move_slide(&mut self, from: usize, to: usize) {
        let slide = self.slides.remove(from);
        self.slides.insert(to, slide);
        if !self.backgrounds.is_empty() {
            let bg = self.backgrounds.remove(from);
            self.backgrounds.insert(to, bg);
        }
        if !self.notes.is_empty() {
            let note = self.notes.remove(from);
            self.notes.insert(to, note);
        }
    }
    fn set_note(&mut self, n: usize, note: String) {
        self.notes.resize(self.slides.len(), String::new());
        self.notes[n] = note;
        if self.notes.iter().all(String::is_empty) {
            self.notes.clear();
        }
    }
    fn add(&mut self, n: usize, content: Content, p: Placement) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let title = matches!(&content,Content::Text(t) if t.style==BoxStyle::Title);
        let mut item = Item {
            id,
            x: if title { 100. } else { 160. },
            y: if title { 52. } else { 160. },
            width: if title { 1720. } else { 700. },
            content,
            playback: Default::default(),
        };
        item.place(p);
        self.slides[n].push(item);
        id
    }
    fn copy_to(&self, from: &Path, to: &Path) -> Result<()> {
        ensure!(
            !to.join("deck.json").try_exists()?,
            "Choose a folder without a deck"
        );
        let mut copy = self.clone();
        for item in copy.slides.iter_mut().flatten() {
            if let Content::Pdf { path, page, .. } = &item.content {
                item.content = import(to, &from.join(path), *page)?;
            } else if let Content::Video(s) | Content::Image(s) | Content::Wasm(s) = &item.content {
                item.content = import(to, &from.join(s), 1)?;
            }
        }
        copy.save(to, None)
    }
    fn load(dir: &Path) -> Result<Self> {
        let deck: Self = serde_json::from_slice(&fs::read(dir.join("deck.json"))?)?;
        deck.validate()?;
        Ok(deck)
    }
    fn validate(&self) -> Result<()> {
        ensure!(!self.slides.is_empty(), "No slides");
        ensure!(
            self.notes.is_empty() || self.notes.len() == self.slides.len(),
            "Slide notes are out of sync"
        );
        ensure!(
            self.backgrounds.is_empty() || self.backgrounds.len() == self.slides.len(),
            "Slide backgrounds are out of sync"
        );
        let mut ids = std::collections::HashSet::new();
        for i in self.slides.iter().flatten() {
            ensure!(
                i.playback.is_default()
                    || (matches!(i.content, Content::Video(_))
                        && i.playback
                            .end_ms
                            .is_none_or(|end| end > i.playback.start_ms)),
                "Invalid video trim for item {}",
                i.id
            );
            ensure!(
                ids.insert(i.id) && i.id < self.next_id,
                "Invalid ID {}",
                i.id
            );
            ensure!(
                (1.0..=7680.).contains(&i.width) && i.x.is_finite() && i.y.is_finite(),
                "Invalid placement"
            );
        }
        Ok(())
    }
    fn save(&self, dir: &Path, previous: Option<&Deck>) -> Result<()> {
        self.validate()?;
        fs::create_dir_all(dir)?;
        let lock = fs::File::open(dir)?;
        lock.lock()?;
        let path = dir.join("deck.json");
        if let Some(prev) = previous {
            ensure!(
                &Self::load(dir)? == prev,
                "Deck changed on disk. Reload before saving."
            )
        } else {
            ensure!(!path.try_exists()?, "Deck already exists")
        }
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut tmp, self)?;
        writeln!(tmp)?;
        tmp.persist(path)?;
        Ok(())
    }
}
fn import(dir: &Path, file: &Path, page: u32) -> Result<Content> {
    let file = file.canonicalize()?;
    ensure!(file.is_file(), "Expected a media file");
    let ext = file
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let pages = if ext == "pdf" {
        let out = Command::new("pdfinfo")
            .env("LC_ALL", "C")
            .arg(&file)
            .output()
            .context("Install Poppler for PDF placement")?;
        let n = String::from_utf8_lossy(&out.stdout)
            .lines()
            .find_map(|s| s.strip_prefix("Pages:")?.trim().parse::<u32>().ok())
            .context("Cannot read PDF. Check whether it is encrypted.")?;
        ensure!(
            (1..=n).contains(&page),
            "Choose a PDF page between 1 and {n}"
        );
        Some(n)
    } else {
        ensure!(page == 1, "Page selection is for PDFs");
        None
    };
    let still = ext == "svg" || image::image_dimensions(&file).is_ok();
    let wasm = file.extension().is_some_and(|e| e == "wasm");
    if wasm {
        plot::Plot::load(&file)?.poster()?;
    } else if !still && pages.is_none() {
        let probe = Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width",
                "-of",
                "csv=p=0",
            ])
            .arg(&file)
            .output()?;
        ensure!(
            probe.status.success() && !probe.stdout.is_empty(),
            "Unsupported image or video format"
        );
    }
    let assets = dir.join("assets");
    fs::create_dir_all(&assets)?;
    let name = file
        .file_name()
        .unwrap()
        .to_str()
        .context("Expected UTF-8 filename")?;
    let mut target = name.to_owned();
    for n in 1.. {
        let p = assets.join(&target);
        if !p.try_exists()? {
            let mut tmp = tempfile::NamedTempFile::new_in(&assets)?;
            std::io::copy(&mut fs::File::open(&file)?, &mut tmp)?;
            tmp.persist_noclobber(p)?;
            break;
        }
        if p.canonicalize()? == file {
            break;
        }
        target = format!("{n}-{name}");
    }
    let path = format!("assets/{target}");
    Ok(if let Some(pages) = pages {
        Content::Pdf { path, page, pages }
    } else if wasm {
        Content::Wasm(path)
    } else if still {
        Content::Image(path)
    } else {
        Content::Video(path)
    })
}
fn typeset(source: &str) -> Result<RgbaImage> {
    let temp = tempfile::tempdir()?;
    let extra = if source.contains("tikzpicture") {
        r"\usepackage{tikz}"
    } else {
        ""
    };
    let doc = format!(
        r"\documentclass[border=1pt]{{standalone}}
\usepackage{{amsmath,amssymb,xcolor,fix-cm}}
{extra}
\begin{{document}}
\color[HTML]{{192942}}{source}%
\end{{document}}"
    );
    fs::write(temp.path().join("item.tex"), doc)?;
    let result = Command::new("timeout")
        .current_dir(temp.path())
        .env("openin_any", "p")
        .env("openout_any", "p")
        .args([
            "18",
            "pdflatex",
            "-no-shell-escape",
            "-interaction=nonstopmode",
            "-halt-on-error",
            "item.tex",
        ])
        .output()?;
    if !result.status.success() {
        let log = String::from_utf8_lossy(&result.stdout);
        bail!(
            "{}",
            log.lines()
                .find(|s| s.starts_with('!'))
                .unwrap_or("LaTeX failed or timed out")
        )
    }
    ensure!(
        Command::new("pdftocairo")
            .current_dir(temp.path())
            .args([
                "-png",
                "-transp",
                "-singlefile",
                "-scale-to",
                "2400",
                "item.pdf",
                "item"
            ])
            .output()?
            .status
            .success(),
        "PDF rendering failed"
    );
    Ok(image::open(temp.path().join("item.png"))?.into_rgba8())
}
fn raster(dir: &Path, c: &Content) -> Result<RgbaImage> {
    match c {
        Content::Wasm(s) => plot::Plot::load(&dir.join(s))?.poster(),
        Content::Text(_) => unreachable!("resolve text width with render_content"),
        Content::Latex(s) => typeset(s),
        Content::Pdf { path, page, .. } => {
            let page = page.to_string();
            let out = Command::new("pdftocairo")
                .args([
                    "-png",
                    "-transp",
                    "-singlefile",
                    "-scale-to",
                    "3200",
                    "-f",
                    &page,
                    "-l",
                    &page,
                ])
                .arg(dir.join(path).canonicalize()?)
                .arg("-")
                .output()?;
            ensure!(out.status.success(), "Unable to render PDF page {page}");
            Ok(image::load_from_memory(&out.stdout)?.into_rgba8())
        }
        Content::Image(s) if s.to_ascii_lowercase().ends_with(".svg") => {
            let out = Command::new("rsvg-convert")
                .args(["-a", "-w", "3200", "-h", "3200"])
                .arg(dir.join(s).canonicalize()?)
                .output()
                .context("Install librsvg for SVG placement")?;
            ensure!(out.status.success(), "Unable to render SVG");
            Ok(image::load_from_memory(&out.stdout)?.into_rgba8())
        }
        Content::Image(s) => Ok(image::open(dir.join(s))?.into_rgba8()),
        Content::Video(s) | Content::Poster(s, _) => {
            let ms = if let Content::Poster(_, ms) = c {
                *ms
            } else {
                0
            };
            let out = Command::new("ffmpeg")
                .args(["-v", "error", "-ss", &video::seconds(ms), "-i"])
                .arg(dir.join(s).canonicalize()?)
                .args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "-"])
                .output()?;
            ensure!(out.status.success(), "Video preview failed");
            Ok(image::load_from_memory(&out.stdout)?.into_rgba8())
        }
    }
}
fn render(dir: &Path, items: &[Item], [r, g, b]: [u8; 3], out: &Path) -> Result<()> {
    let mut frame = RgbaImage::from_pixel(1920, 1080, image::Rgba([r, g, b, 255]));
    for item in items {
        if item.empty_text() {
            continue;
        }
        let im = raster(dir, &item.render_content())?;
        let h = (item.width * im.height() as f32 / im.width() as f32).round() as u32;
        ensure!(h <= 16384, "Item {} too tall", item.id);
        let scaled = image::imageops::resize(
            &im,
            item.width.round() as u32,
            h.max(1),
            image::imageops::FilterType::Lanczos3,
        );
        image::imageops::overlay(
            &mut frame,
            &scaled,
            item.x.round() as i64,
            item.y.round() as i64,
        );
    }
    frame.save(out)?;
    Ok(())
}
fn main() -> Result<()> {
    let Args {
        deck: dir,
        slide,
        action,
    } = Args::parse();
    if let Some(Action::ReadRequest { id }) = action {
        return agent::read_request(&dir, id);
    }
    if matches!(action, Some(Action::Propose)) {
        return agent::propose(&dir);
    }
    if matches!(action, Some(Action::Chats)) {
        for t in codex::list()? {
            println!("{}  {}", t.id, t.label());
        }
        return Ok(());
    }
    if matches!(action, Some(Action::Mcp)) {
        return agent::serve(&dir);
    }
    let n = slide.checked_sub(1).context("Slide numbers start at 1")?;
    if matches!(action, Some(Action::New | Action::Demo))
        || action.is_none() && !dir.join("deck.json").try_exists()?
    {
        let d = if matches!(action, Some(Action::Demo)) {
            serde_json::from_str(include_str!("../examples/fourier/deck.json"))?
        } else {
            Deck::blank()
        };
        d.save(&dir, None)?;
        if action.is_some() {
            return Ok(());
        }
    }
    let mut d = Deck::load(&dir)?;
    let old = d.clone();
    ensure!(n < d.slides.len(), "Slide not found");
    let id = match action {
        None | Some(Action::Present) => return editor::open(dir, d, n, action.is_some()),
        Some(Action::Html {
            output,
            separate_videos,
        }) => return web::export(&dir, &d, &output, separate_videos),
        Some(Action::Show) => {
            println!("{}", serde_json::to_string_pretty(&d)?);
            return Ok(());
        }
        Some(Action::Render { output }) => {
            return render(&dir, &d.slides[n], d.background(n), &output);
        }
        Some(Action::AddSlide { layout }) => {
            let idx = d.slides.len();
            layout.insert(&mut d, idx);
            d.slides.len() as u64
        }
        Some(Action::Text {
            source,
            style,
            heading,
            size,
            position,
        }) => {
            let mut t = TextBox::new(style, source);
            t.heading = heading.unwrap_or_default();
            t.size = size.unwrap_or(t.size);
            ensure!((16..=144).contains(&t.size), "Text size must be 16–144");
            d.add(n, Content::Text(t), position)
        }
        Some(Action::Latex { source, position }) => d.add(n, Content::Latex(source), position),
        Some(Action::Import {
            file,
            position,
            page,
        }) => d.add(n, import(&dir, &file, page)?, position),
        Some(a @ (Action::Move { id, .. } | Action::Delete { id } | Action::Edit { id, .. })) => {
            let items = &mut d.slides[n];
            let idx = items
                .iter()
                .position(|i| i.id == id)
                .context("No such item on slide")?;
            match a {
                Action::Move { position, .. } => items[idx].place(position),
                Action::Edit { source, .. } => match &mut items[idx].content {
                    Content::Text(t) => t.body = source,
                    Content::Latex(s) => *s = source,
                    _ => bail!("Expected text or LaTeX"),
                },
                _ => {
                    items.remove(idx);
                }
            }
            id
        }
        _ => unreachable!(),
    };
    d.save(&dir, Some(&old))?;
    println!("{id}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_writer_cannot_overwrite_agent_edit() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path();
        let d = Deck::blank();
        d.save(dir, None)?;
        let mut edited = d.clone();
        edited.add(0, Content::Latex("Text".into()), Placement::default());
        edited.save(dir, Some(&d))?;
        assert!(d.save(dir, Some(&d)).is_err());
        assert!(d.save(dir, None).is_err());
        assert_eq!(Deck::load(dir)?, edited);
        Ok(())
    }
    #[test]
    fn reject_invalid_decks() {
        let mut d = Deck::blank();
        let id = d.add(0, Content::Latex("a".into()), Placement::default());
        d.add(0, Content::Latex("b".into()), Placement::default());
        assert!(d.validate().is_ok());
        d.slides[0][1].id = id;
        assert!(d.validate().is_err());
        d.slides[0].pop();
        d.slides[0][0].width = -1.;
        assert!(d.validate().is_err());
        d.slides.clear();
        assert!(d.validate().is_err())
    }
    #[test]
    fn preserves_placement_across_partial_edits() {
        let mut d = Deck::blank();
        d.add(0, Content::Latex("x".into()), Placement::default());
        let i = &mut d.slides[0][0];
        i.place(Placement {
            x: Some(12.),
            ..Default::default()
        });
        assert_eq!((i.x, i.y, i.width), (12., 160., 700.));
    }
    #[test]
    fn duplicate_filenames_do_not_replace_media() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("figure.png");
        let mut d = Deck::blank();
        for v in [40, 180] {
            RgbaImage::from_pixel(4, 4, image::Rgba([v, v, v, 255])).save(&file)?;
            let c = import(tmp.path(), &file, 1)?;
            d.add(0, c, Placement::default());
        }
        let second = tmp.path().join("copy");
        d.copy_to(tmp.path(), &second)?;
        let opened = Deck::load(&second)?;
        for (item, v) in opened.slides[0].iter().zip([40, 180]) {
            assert_eq!(raster(&second, &item.content)?.get_pixel(0, 0)[0], v);
        }
        Ok(())
    }
}
