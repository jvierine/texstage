use std::os::unix::fs::PermissionsExt;
// A self-contained export. Only numeric placement and base64 data cross into markup.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::io::{BufWriter, Cursor};

fn png(dir: &Path, c: &Content) -> Result<String> {
    let mut bytes = Cursor::new(Vec::new());
    raster(dir, c)?.write_to(&mut bytes, image::ImageFormat::Png)?;
    Ok(format!(
        "data:image/png;base64,{}",
        STANDARD.encode(bytes.into_inner())
    ))
}
fn movie(dir: &Path, path: &str, clip: video::Settings) -> Result<tempfile::NamedTempFile> {
    let file = tempfile::Builder::new().suffix(".mp4").tempfile()?;
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-nostdin",
        "-loglevel",
        "error",
        "-y",
        "-ss",
        &video::seconds(clip.start_ms),
        "-i",
    ])
    .arg(dir.join(path).canonicalize()?);
    if let Some(end) = clip.end_ms {
        cmd.args(["-t", &video::seconds(end - clip.start_ms)]);
    }
    let status = cmd
        .args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2,format=yuv420p",
            "-c:v",
            "libx264",
            "-crf",
            "18",
            "-preset",
            "fast",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
        ])
        .arg(file.path())
        .status()?;
    ensure!(
        status.success(),
        "FFmpeg could not encode {path} for the browser"
    );
    Ok(file)
}
pub fn export(dir: &Path, d: &Deck, out: &Path, separate: bool) -> Result<()> {
    ensure!(
        out.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("html")),
        "Choose an .html file"
    );
    let root = out.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o644))
        .tempfile_in(root)?;
    let mut html = BufWriter::new(&mut file);
    let (before, after) = include_str!("viewer.html")
        .split_once("<!--slides-->")
        .unwrap();
    html.write_all(before.as_bytes())?;
    for (n, slide) in d.slides.iter().enumerate() {
        let [r, g, b] = d.background(n);
        if [r, g, b] == [255; 3] {
            writeln!(html, "<section hidden>")?;
        } else {
            writeln!(
                html,
                r#"<section hidden style="background:#{r:02x}{g:02x}{b:02x}">"#
            )?;
        }
        for i in slide {
            if i.empty_text() {
                continue;
            }
            let style = format!(
                "left:{}%;top:{}%;width:{}%",
                i.x / 19.2,
                i.y / 10.8,
                i.width / 19.2
            );
            let poster = png(dir, &i.render_content())?;
            match &i.content {
                Content::Video(path) => {
                    let mp4 = movie(dir, path, i.playback)?;
                    let looping = if i.playback.looping { " loop" } else { "" };
                    write!(
                        html,
                        r#"<video style="{style}"{looping} playsinline preload="metadata" poster="{poster}" src=""#
                    )?;
                    if separate {
                        let mut asset = tempfile::Builder::new()
                            .prefix("texstage-")
                            .permissions(fs::Permissions::from_mode(0o644))
                            .suffix(".mp4")
                            .tempfile_in(root)?;
                        std::io::copy(&mut fs::File::open(mp4.path())?, &mut asset)?;
                        let (_, target) = asset.keep()?;
                        write!(html, "{}", target.file_name().unwrap().to_string_lossy())?;
                    } else {
                        write!(html, "data:video/mp4;base64,")?;
                        let mut encoder = base64::write::EncoderWriter::new(&mut html, &STANDARD);
                        std::io::copy(&mut fs::File::open(mp4.path())?, &mut encoder)?;
                        encoder.finish()?;
                    }
                    writeln!(html, "\"></video>")?;
                }
                Content::Wasm(path) => {
                    let code = STANDARD.encode(fs::read(dir.join(path))?);
                    writeln!(
                        html,
                        r#"<img style="{style}" src="{poster}" alt="Plot"><canvas hidden width="1920" height="1080" style="{style}" data-module="{code}"></canvas>"#
                    )?;
                }
                _ => writeln!(html, r#"<img style="{style}" src="{poster}" alt="">"#)?,
            }
        }
        writeln!(html, "</section>")?;
    }
    html.write_all(after.as_bytes())?;
    html.flush()?;
    drop(html);
    file.persist(out)?;
    Ok(())
}

#[test]
fn offline_export_embeds_wasm_and_poster() -> Result<()> {
    let dir = Path::new("examples/live");
    let mut deck = Deck::load(dir)?;
    for slide in &mut deck.slides {
        slide.retain(|i| matches!(i.content, Content::Wasm(_)))
    }
    let tmp = tempfile::tempdir()?;
    let target = tmp.path().join("index.html");
    export(dir, &deck, &target, false)?;
    let text = fs::read_to_string(target)?;
    assert_eq!(text.matches("<section hidden>").count(), 2);
    assert!(text.contains("data:image/png;base64,"));
    assert!(text.contains("data-module=\"AGFzb"));
    assert!(!text.contains("assets/"));
    assert!(!text.contains("fetch("));
    Ok(())
}

#[test]
fn background_survives_export_and_reset() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let mut deck = Deck::blank();
    assert_eq!(deck.background(0), [255; 3]);
    deck.set_background(0, [7, 21, 38]);
    crate::text::Template::Blank.insert(&mut deck, 1);
    deck.move_slide(0, 1);
    deck.save(dir, None)?;
    let mut deck = Deck::load(dir)?;
    assert_eq!(deck.background(0), [255; 3]);
    let png = dir.join("background.png");
    render(dir, &deck.slides[1], deck.background(1), &png)?;
    assert_eq!(
        image::open(png)?.into_rgba8().get_pixel(960, 540).0,
        [7, 21, 38, 255]
    );
    let html = dir.join("background.html");
    export(dir, &deck, &html, true)?;
    assert_eq!(
        fs::read_to_string(html)?
            .matches("background:#071526")
            .count(),
        1
    );
    deck.set_background(1, [255; 3]);
    assert!(!serde_json::to_string(&deck)?.contains("backgrounds"));
    Ok(())
}
