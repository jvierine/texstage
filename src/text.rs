use super::*;
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Title,
    Body,
    Bullets,
    Block,
    Example,
    Alert,
}
impl Style {
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Frame title",
            Self::Body => "Body",
            Self::Bullets => "Bullets",
            Self::Block => "Block",
            Self::Example => "Example",
            Self::Alert => "Alert",
        }
    }
    pub fn block(self) -> bool {
        matches!(self, Self::Block | Self::Alert | Self::Example)
    }
    pub fn size(self) -> u16 {
        if self == Self::Title { 76 } else { 48 }
    }
}
#[derive(Clone, Debug, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextBox {
    pub body: String,
    pub style: Style,
    pub size: u16,
    #[serde(default)]
    pub heading: String,
}
impl TextBox {
    pub fn new(style: Style, body: String) -> Self {
        Self {
            style,
            size: style.size(),
            heading: String::new(),
            body,
        }
    }
    pub fn latex(&self, width: f32) -> String {
        let width = (width / 4. - 2.).max(20.);
        let size = self.size as f32 / 4.;
        let leading = size * 1.28;
        let mut body=self.body.lines().map(|s|{
 let line=escape(s);
 if self.style==Style::Bullets{format!(r"\hangindent=1.25em\noindent\makebox[1.25em][l]{{\color[HTML]{{254691}}$\blacktriangleright$}}{line}\strut\par\smallskip")}else{format!(r"\strut {line}\par")}
 }).collect::<Vec<_>>().join("\n");
        if body.is_empty() {
            body = r"\strut".into()
        }
        let inner = match self.style {
            Style::Title => {
                format!(r"\color[HTML]{{213E80}}{body}\vspace{{3pt}}\hrule height .65pt")
            }
            Style::Body | Style::Bullets => body,
            _ => {
                let (accent, fill) = match self.style {
                    Style::Example => ("116652", "EBF6F2"),
                    Style::Alert => ("A13035", "FBEEEE"),
                    _ => ("294985", "EFF3FB"),
                };
                let heading = if self.heading.is_empty() {
                    self.style.label().into()
                } else {
                    escape(&self.heading)
                };
                format!(
                    r"\setlength{{\fboxsep}}{{.44em}}\colorbox[HTML]{{{accent}}}{{\parbox{{\dimexpr\linewidth-2\fboxsep\relax}}{{\color{{white}}\sffamily\strut {heading}}}}}\par\nointerlineskip
\colorbox[HTML]{{{fill}}}{{\parbox{{\dimexpr\linewidth-2\fboxsep\relax}}{{\raggedright {body}}}}}"
                )
            }
        };
        format!(
            r"\begin{{minipage}}{{{width}pt}}\raggedright\sffamily\fontsize{{{size}}}{{{leading}}}\selectfont {inner}\end{{minipage}}"
        )
    }
}
// Text is literal except for paired inline math delimiters.
fn escape(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(math) = rest.strip_prefix('$')
            && let Some((formula, tail)) = math.split_once('$')
            && !formula.is_empty()
        {
            out.push('$');
            out.push_str(formula);
            out.push('$');
            rest = tail;
            continue;
        }
        let c = rest.chars().next().unwrap();
        rest = &rest[c.len_utf8()..];
        match c {
            '\\' => out.push_str(r"\textbackslash{}"),
            '^' => out.push_str(r"\textasciicircum{}"),
            '~' => out.push_str(r"\textasciitilde{}"),
            '$' | '%' | '&' | '_' | '#' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}
impl Item {
    pub fn render_content(&self) -> Content {
        match &self.content {
            Content::Text(t) => Content::Latex(t.latex(self.width)),
            Content::Video(path) if self.playback.poster_ms != 0 => {
                Content::Poster(path.clone(), self.playback.poster_ms)
            }
            c => c.clone(),
        }
    }
}

// Templates insert ordinary objects. Empty fields belong to the editor only.
#[derive(Clone, Copy, Debug, clap::ValueEnum, PartialEq, Eq)]
pub enum Template {
    Title,
    Section,
    Text,
    Bullets,
    Columns,
    Comparison,
    Theorem,
    Figure,
    Blank,
}
impl Template {
    pub const ALL: [Self; 9] = [
        Self::Title,
        Self::Section,
        Self::Text,
        Self::Bullets,
        Self::Columns,
        Self::Comparison,
        Self::Theorem,
        Self::Figure,
        Self::Blank,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title slide",
            Self::Section => "Section",
            Self::Text => "Title and text",
            Self::Bullets => "Title and bullets",
            Self::Columns => "Two columns",
            Self::Comparison => "Comparison",
            Self::Theorem => "Theorem and proof",
            Self::Figure => "Figure and caption",
            Self::Blank => "Blank",
        }
    }
    pub fn insert(self, deck: &mut Deck, n: usize) {
        use Style::*;
        deck.slides.insert(n, vec![]);
        if !deck.backgrounds.is_empty() {
            deck.backgrounds.insert(n, [255; 3]);
        }
        if !deck.notes.is_empty() {
            deck.notes.insert(n, String::new());
        }
        let mut field = |style, x, y, width, size, heading: &str| {
            let mut t = TextBox::new(style, String::new());
            t.size = size;
            t.heading = heading.to_owned();
            deck.add(
                n,
                Content::Text(t),
                Placement {
                    x: Some(x),
                    y: Some(y),
                    width: Some(width),
                },
            );
        };
        match self {
            Self::Blank => return,
            Self::Title => {
                field(Title, 148., 300., 1624., 98, "");
                field(Body, 148., 535., 1624., 54, "");
                field(Body, 148., 720., 1624., 42, "");
                return;
            }
            Self::Section => {
                field(Title, 148., 438., 1624., 100, "");
                return;
            }
            _ => field(Title, 100., 53., 1720., 76, ""),
        }
        match self {
            Self::Bullets => field(Bullets, 100., 250., 1720., 52, ""),
            Self::Text => field(Body, 100., 250., 1720., 52, ""),
            Self::Columns => {
                field(Body, 100., 245., 815., 48, "");
                field(Body, 1005., 245., 815., 48, "");
            }
            Self::Comparison => {
                field(Block, 100., 245., 825., 46, "");
                field(Example, 995., 245., 825., 46, "");
            }
            Self::Theorem => {
                field(Block, 100., 235., 1720., 48, "Theorem");
                field(Body, 100., 650., 1720., 48, "Proof");
            }
            Self::Figure => field(Body, 100., 940., 1720., 40, "Caption"),
            _ => unreachable!(),
        }
    }
}
impl Item {
    pub fn empty_text(&self) -> bool {
        matches!(&self.content,Content::Text(t) if t.body.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_template_is_editable_and_empty_until_filled() -> Result<()> {
        let mut d = Deck::blank();
        for layout in Template::ALL {
            layout.insert(&mut d, 0);
            assert_eq!(d.slides[0].is_empty(), layout == Template::Blank);
            assert!(d.slides[0].iter().all(Item::empty_text));
            d.validate()?;
        }
        Ok(())
    }
    #[test]
    fn text_retains_math_but_escapes_special_chars() {
        assert_eq!(escape("50% & $x_1$"), r"50\% \& $x_1$");
    }
    #[test]
    fn narrowing_text_causes_reflow() -> Result<()> {
        let t = TextBox::new(
            Style::Body,
            "One two three four five six seven eight nine ten.".into(),
        );
        let a = typeset(&t.latex(1300.))?;
        let b = typeset(&t.latex(480.))?;
        assert!(b.height() as f32 / b.width() as f32 > 3. * a.height() as f32 / a.width() as f32);
        Ok(())
    }
    #[test]
    fn multiline_list_has_one_marker_per_line() {
        let t = TextBox::new(Style::Bullets, "Alpha\nBeta".into());
        assert_eq!(t.latex(500.).matches("blacktriangleright").count(), 2)
    }
}
