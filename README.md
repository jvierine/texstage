# TeXStage

A native Linux slide editor for scientific talks. Typeset LaTeX and TikZ, place images and videos on a 16∶9 canvas, and present with OpenGL and libmpv. The same deck is editable from a terminal or by an agent.

![TeXStage editing a Fourier transform slide](docs/editor.png)

## Run

Build with stable Rust, a C compiler, pkg-config, GTK 3, EGL, OpenGL and libmpv development files. Install FFmpeg (including ffprobe), pdfLaTeX with standalone, amsmath, amssymb and xcolor, PGF/TikZ for the example, GNU timeout and Poppler's pdftocairo and pdfinfo, plus rsvg-convert from librsvg for SVG images.

~~~sh
cargo install --path . --locked
texstage MyTalk demo
texstage MyTalk
~~~

Open a new folder with `texstage AnotherTalk` to start blank. Decks are directories with a readable deck.json and an assets folder. Imported media is copied without transcoding. Only open trusted decks and sources. TeX shell escape is disabled but this is not a security sandbox.

## Edit and present

- Choose **+ Slide** to insert a title slide, section, text, bullets, two columns, comparison, theorem and proof, figure and caption, or blank frame. Double-click a placeholder to fill it. Empty placeholders stay out of the presentation.
- Open **Add element** for LaTeX, text, bullets or media. Click **Text** or **Bullets**, then type on the slide. Press Enter for a new bullet. Inline math uses dollar signs. Click away to see the typeset result, then select the box and drag its right handle to wrap text at a different width. Change the size or switch between body, frame title, bullets, block, example and alert in the inspector.
- Double-click empty space to add text. Arrow keys nudge a selected object by one pixel, or ten with Shift. Use **LaTeX** for raw TeX and TikZ.
- Drag media from a file manager or choose **Place…**. Drag objects to move them. For media and raw LaTeX, drag the lower right handle to resize proportionally. Double-click video to play or pause.
- Select a video to edit **Poster**, **First** and **Last** in the inspector. Each slider spans the inspector, with frame entry and single-frame steps below. Drag **Poster** for a live preview on the slide and thumbnail. TeXStage prepares reduced-resolution frames in the background and renders the exact full-resolution poster after scrubbing. Clips over 1,200 frames use sampled previews. Pause playback and click **Set here** to capture the displayed frame. Both trim endpoints are included. **Loop** repeats just that range. **Stop** returns to the poster. **Reset all** restores the first frame, full duration and single playback. Changes apply to that item alone and leave the source file intact. Frame numbers assume constant frame rate and use the average rate for variable-rate footage.
- Click the **Background** swatch in **Slide properties** on the right to set only the current slide’s color. **Reset** restores white. Opaque slide elements cover the background. Colors are saved with the deck and included in PNG and HTML exports.
- Click a thumbnail and use Up or Down to navigate. Drag it to the insertion line to reorder slides. Hold the pointer near the top or bottom edge to scroll during a drag.
- **Notes** toggles a resizable speaker notes editor below the canvas. Notes save with the deck and follow slide moves and duplication. Presentation mode, HTML and agent requests exclude them.
- Right-click a slide thumbnail to duplicate, move or remove it. Delete removes a selected item. Ctrl+Z and Ctrl+Shift+Z undo and redo outside text fields.
- Changes save automatically. The editor reloads external edits when clean. If writes conflict, save a copy or reload from disk.
- **Present** starts at the current slide. Use arrow keys or Page Up and Page Down to navigate, Space for video pause and Esc to return. Videos start on slide entry. Playback depends on local codecs and hardware.

## Placement and alignment

Drop a PDF, SVG, PNG, JPEG, TIFF, BMP, GIF, WebP, video or plot onto the canvas. Select a PDF to choose a page in the inspector. PDFs and SVGs are kept as original files and rendered as transparent textures up to 3200 pixels on the long side. Use self-contained SVGs. Animated image formats are treated as still images.

Pink guides appear when moving and resizing. They align objects to the canvas edges, centers, 100-pixel margins and other objects. Hold Alt for free placement. **☰ → Alignment guides** toggles snapping for the session. The menu also shows the saved deck path and can open its folder.

## Ask an agent

Open **Agent**, type a request and press **Ctrl+Enter** or click **Send**. Enter alone adds a new line. Every request includes the entire deck. The current slide number and selected object ID provide context for phrases like “this slide”. The agent can edit any slide, add slides or reorder the deck. The request includes text, LaTeX and media paths but excludes the media bytes. Only send material you intend to share with the chosen agent.

- Choose your existing conversation from the recent Codex chats. **Refresh** updates the list. A matching `CODEX_THREAD_ID` preselects the conversation when launching from Codex. The list is local history and can include closed chats.
- Send uses `codex queue --thread` to deliver a short handoff. It never creates or resumes a separate model session. Codex needs the TeXStage binary on PATH and access to the editor's local temporary directory. Keep the editor open. **Queued** means the CLI accepted the handoff. **Read** appears when the agent retrieves the request, and **Proposal ready** means the editor has the reply. If the queue is idle, **Copy request** lets you paste the same handoff into your running chat. Cancel invalidates the handoff locally. It cannot retract a queued message.
- For a separate MCP client, use **Copy MCP command**. Configure the copied executable and arguments as a stdio MCP server in your agent for this editor session. Ask the agent to call `get_request` with `wait_seconds` up to 25 and repeat when idle. Sending queues a request. The agent has to read it. Use `propose` to return a summary and optionally the complete replacement deck. Use ID 0 for new objects. Reuse existing media exactly as supplied. For a new local video or raster image, supply an absolute path in the content field, for example `{"video":"/home/me/movie.mp4"}`. TeXStage checks the source and imports it into the deck on acceptance. Repeated uses in one proposal share one copy. Enable **Review first** to inspect source paths before accepting.
- Keep typing while a request runs. TeXStage queues prompts in submission order, retaining their slide, selection and destination. The next request reads the latest deck after the previous one completes. Expand the queue to remove a waiting prompt. Keep the editor open until the queue finishes.
- Valid edits apply automatically, including when the agent panel is collapsed. Presentation mode defers edits. If the deck changed while the agent was working, TeXStage leaves your changes intact. Discard the conflicting response and resubmit if needed. Enable **Review first** to approve proposals before applying them.
- Each accepted edit is a single undo step. **Ctrl+Z** undoes and **Ctrl+Shift+Z** redoes from the canvas or an empty prompt. When typing a draft, use the **Undo** and **Redo** buttons in the status bar to change the deck independently of the text field.

## Headless workflow

~~~sh
texstage Talk new
texstage Talk latex 'Frequency response' --x 120 --y 90 --width 800
texstage Talk latex '$H(f)=1/(1+i f)$' --x 130 --y 390 --width 580
texstage Talk import figure.pdf --page 2 --x 120 --y 650 --width 480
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

Slide numbers start at 1. Coordinates are top-left pixels on a 1920 × 1080 canvas. Insertion prints the object ID. Use `edit ID SOURCE` to replace text or LaTeX and `delete ID` to remove an object. PNG previews and slide thumbnails use the selected poster. HTML exports encode the trimmed range and preserve looping. The GUI renders transparent high-resolution textures from PDF. All slides are prepared in memory, so very large decks may use considerable GPU memory.

Early prototype. Run `cargo test` for deck storage and editing tests.

## Present from USB or the web

Choose **☰ → Export HTML** or run one of these commands.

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
