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

- Click **+ LaTeX** for prose or math. Use a minipage for wrapping paragraphs. Select an object to edit its source or numeric placement. Double-click LaTeX to focus the source.
- Drag media from a file manager or choose **Media**. Drag objects to move them. Drag the lower right handle to resize proportionally. Double-click video to play or pause.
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
texstage Talk --slide 2 latex 'Discussion'
texstage Talk present
~~~

Slide numbers start at 1. Coordinates are top-left pixels on a 1920 × 1080 canvas. Insertion prints the object ID. Use `edit ID SOURCE` to replace LaTeX and `delete ID` to remove an object. PNG previews use the first video frame. The GUI renders transparent high-resolution textures from PDF. All slides are prepared in memory, so very large decks may use considerable GPU memory.

Early prototype. Run `cargo test` for deck storage and editing tests.
