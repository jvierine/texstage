# TeXStage

A native Linux slide editor for scientific talks. Typeset LaTeX and TikZ, place images and videos on a 16∶9 canvas, and present with OpenGL and libmpv. The same deck is editable from a terminal or by an agent.

![TeXStage editing a Fourier transform slide](docs/editor.png)

## Run

Build with stable Rust, a C compiler, pkg-config, GTK 3, EGL, OpenGL and libmpv development files. Install FFmpeg (including ffprobe), pdfLaTeX with standalone, amsmath, amssymb and xcolor, PGF/TikZ for the example, GNU timeout and Poppler's pdftocairo.

~~~sh
cargo install --path . --locked
texstage MyTalk demo
texstage MyTalk
~~~

Open a new folder with `texstage AnotherTalk` to start blank. Decks are directories with a readable deck.json and an assets folder. Imported media is copied without transcoding. Only open trusted decks and sources. TeX shell escape is disabled but this is not a security sandbox.

## Edit and present

- Choose **+ Slide** to insert a title slide, section, text, bullets, two columns, comparison, theorem and proof, figure and caption, or blank frame. Double-click a placeholder to fill it. Empty placeholders stay out of the presentation.
- Click **Text** or **Bullets**, then type on the slide. Press Enter for a new bullet. Inline math uses dollar signs. Click away to see the typeset result, then select the box and drag its right handle to wrap text at a different width. Change the size or switch between body, frame title, bullets, block, example and alert in the inspector.
- Double-click empty space to add text. Arrow keys nudge a selected object by one pixel, or ten with Shift. Use **LaTeX** for raw TeX and TikZ.
- Drag media from a file manager or choose **Media**. Drag objects to move them. For media and raw LaTeX, drag the lower right handle to resize proportionally. Double-click video to play or pause.
- Right-click a slide thumbnail to duplicate, move or remove it. Delete removes a selected item. Ctrl+Z and Ctrl+Shift+Z undo and redo outside text fields.
- Changes save automatically. The editor reloads external edits when clean. If writes conflict, save a copy or reload from disk.
- **Present** starts at the current slide. Use arrow keys or Page Up and Page Down to navigate, Space for video pause and Esc to return. Videos start on slide entry. Playback depends on local codecs and hardware.

## Headless workflow

~~~sh
texstage Talk new
texstage Talk latex 'Frequency response' --x 120 --y 90 --width 800
texstage Talk latex '$H(f)=1/(1+i f)$' --x 130 --y 390 --width 580
texstage Talk import experiment.mp4 --x 840 --y 320 --width 920
texstage Talk show
texstage Talk move 2 --y 420
texstage Talk render preview.png
texstage Talk add-slide
texstage Talk --slide 2 text 'Discussion' --style title
texstage Talk --slide 2 text $'First result\nSecond result' --style bullets --x 100 --y 240 --width 1500
texstage Talk add-slide --layout columns
texstage Talk present
~~~

Slide numbers start at 1. Coordinates are top-left pixels on a 1920 × 1080 canvas. Insertion prints the object ID. Use `edit ID SOURCE` to replace text or LaTeX and `delete ID` to remove an object. PNG previews use the first video frame. The GUI renders transparent high-resolution textures from PDF. All slides are prepared in memory, so very large decks may use considerable GPU memory.

Early prototype. Run `cargo test` for deck storage and editing tests.

## Present from USB or the web

Choose **Export HTML** or run one of these commands.

~~~sh
texstage examples/live html talk.html
texstage MyTalk html index.html --separate-videos
~~~

The first produces a single offline file. Copy it onto a USB stick and open it in a browser, or upload it as index.html to a static web server. No TeX installation, server process or network connection is required by the viewer. [Download the two-slide demo](https://raw.githubusercontent.com/jvierine/texstage/main/docs/index.html) and open the downloaded HTML locally.

The second option puts browser-ready MP4 files beside the HTML for large talks. Upload or copy the entire output set together. Use a fresh directory per export. FFmpeg needs libx264 and AAC support. Browser exports encode video copies as H.264 with optional AAC audio. Single-file mode adds base64 overhead and is subject to browser memory and data URL limits.

- Arrow keys, Page Up/Down, Space and clicks navigate. Home and End jump to the first or last slide. F toggles fullscreen. K toggles video playback. If autoplay is blocked, use the video controls.
- Append #2 to a hosted URL to start on slide two.
- The browser viewer includes a small inline JavaScript runtime. Allow inline scripts, WebAssembly and data URLs on the hosting site. Interactive plots use WebGL2 and fall back to a still image when unavailable. LaTeX and images travel as PNGs.

## Interactive Rust plots

~~~sh
texstage examples/live --slide 2 present
~~~

Move the pointer over the wave packet. Horizontal position controls frequency, vertical position controls amplitude, and pressing highlights the front curve. Drag the included wave.wasm into another deck like a video. The native editor animates it and enables pointer interaction during presentation.

The [Rust guest](examples/wave/src/lib.rs) uses [rustplotlib](https://github.com/jvierine/rustplotlib) lines. Rebuild it with these commands.

~~~sh
rustup target add wasm32-unknown-unknown
cargo build --locked --manifest-path examples/wave/Cargo.toml --release --target wasm32-unknown-unknown
cp examples/wave/target/wasm32-unknown-unknown/release/wave.wasm examples/live/assets/
~~~

The initial plot interface accepts standalone Wasm modules with no imports. Export memory, frame(seconds: f32, x: f32, y: f32, pressed: i32) returning an aligned byte offset, and count() returning the number of segments. Input coordinates range from zero to one starting at the top left. Each segment contains eight little-endian f32 values representing x1, y1, x2, y2, width, red, green and blue in a 960 × 540 viewport with 0–255 colors. The native host uses wasmi with a 32 MiB memory limit and a per-frame fuel budget. Both hosts limit a frame to 16,384 segments. Existing wasm-bindgen applications need an adapter or a dedicated guest build. Use trusted modules only.
