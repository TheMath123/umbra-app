//! Modelo de "live preview" do Umbra, independente de UI: dado o texto
//! markdown e a posição do cursor, diz quais marcadores de sintaxe ficam
//! escondidos e quais blocos (tabela, imagem) são desenhados renderizados.
//!
//! Regra do produto: a sintaxe crua só aparece nas linhas ocupadas pelo nó
//! onde o cursor está. Todos os offsets são em bytes do texto-fonte.

use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub aligns: Vec<Align>,
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Heading(u8),
    Strong,
    Emphasis,
    Strikethrough,
    Code,
    Link { dest: String },
    Image { src: String, alt: String },
    Table(Table),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoration {
    pub kind: Kind,
    pub range: Range<usize>,
    /// Trechos de sintaxe (`**`, `#`, `](url)`...) que somem quando o nó
    /// não está ativo.
    pub markers: Vec<Range<usize>>,
}

pub fn decorate(src: &str) -> Vec<Decoration> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut out = Vec::new();

    let mut table: Option<Table> = None;
    let mut row: Vec<String> = Vec::new();
    let mut cell: Option<String> = None;
    let mut image: Option<(String, String)> = None;

    for (event, range) in Parser::new_ext(src, opts).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => out.push(Decoration {
                kind: Kind::Heading(level as usize as u8),
                markers: heading_markers(src, &range),
                range,
            }),
            Event::Start(Tag::Strong) => out.push(edges(Kind::Strong, src, range, |_| 2)),
            Event::Start(Tag::Emphasis) => out.push(edges(Kind::Emphasis, src, range, |_| 1)),
            Event::Start(Tag::Strikethrough) => {
                out.push(edges(Kind::Strikethrough, src, range, |s| run_len(s, '~')))
            }
            Event::Start(Tag::Link { dest_url, .. }) => out.push(Decoration {
                kind: Kind::Link { dest: dest_url.to_string() },
                markers: link_markers(src, &range),
                range,
            }),
            Event::Start(Tag::Image { dest_url, .. }) => {
                image = Some((dest_url.to_string(), String::new()));
            }
            Event::End(TagEnd::Image) => {
                if let Some((src_url, alt)) = image.take() {
                    out.push(Decoration {
                        kind: Kind::Image { src: src_url, alt },
                        markers: Vec::new(),
                        range,
                    });
                }
            }
            Event::Start(Tag::Table(aligns)) => {
                table = Some(Table {
                    aligns: aligns.iter().map(to_align).collect(),
                    header: Vec::new(),
                    rows: Vec::new(),
                });
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => row.clear(),
            Event::Start(Tag::TableCell) => cell = Some(String::new()),
            Event::End(TagEnd::TableCell) => row.push(cell.take().unwrap_or_default()),
            Event::End(TagEnd::TableHead) => {
                if let Some(t) = table.as_mut() {
                    t.header = std::mem::take(&mut row);
                }
            }
            Event::End(TagEnd::TableRow) => {
                if let Some(t) = table.as_mut() {
                    t.rows.push(std::mem::take(&mut row));
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(t) = table.take() {
                    out.push(Decoration { kind: Kind::Table(t), markers: Vec::new(), range });
                }
            }
            Event::Code(text) => {
                push_text(&mut image, &mut cell, &text);
                out.push(edges(Kind::Code, src, range, |s| run_len(s, '`')));
            }
            Event::Text(text) => push_text(&mut image, &mut cell, &text),
            _ => {}
        }
    }
    out.sort_by_key(|d| d.range.start);
    out
}

fn push_text(image: &mut Option<(String, String)>, cell: &mut Option<String>, text: &str) {
    if let Some((_, alt)) = image {
        alt.push_str(text);
    } else if let Some(c) = cell {
        c.push_str(text);
    }
}

fn to_align(a: &Alignment) -> Align {
    match a {
        Alignment::None => Align::None,
        Alignment::Left => Align::Left,
        Alignment::Center => Align::Center,
        Alignment::Right => Align::Right,
    }
}

fn run_len(s: &str, ch: char) -> usize {
    s.chars().take_while(|&c| c == ch).count()
}

/// Nó delimitado por `n` bytes de marcador de cada lado, com `n` medido a
/// partir do texto do nó.
fn edges(kind: Kind, src: &str, range: Range<usize>, n: impl Fn(&str) -> usize) -> Decoration {
    let text = src.get(range.clone()).unwrap_or("");
    let n = n(text);
    let markers = if n > 0 && range.len() >= 2 * n {
        vec![range.start..range.start + n, range.end - n..range.end]
    } else {
        Vec::new()
    };
    Decoration { kind, range, markers }
}

fn heading_markers(src: &str, range: &Range<usize>) -> Vec<Range<usize>> {
    let text = src.get(range.clone()).unwrap_or("");
    let hashes = run_len(text, '#');
    if hashes == 0 {
        return Vec::new(); // título "setext" (sublinhado): sem marcador à esquerda
    }
    let spaces = text[hashes..].chars().take_while(|&c| c == ' ' || c == '\t').count();
    vec![range.start..range.start + hashes + spaces]
}

fn link_markers(src: &str, range: &Range<usize>) -> Vec<Range<usize>> {
    let text = src.get(range.clone()).unwrap_or("");
    if !text.starts_with('[') {
        return Vec::new();
    }
    match text.rfind("](") {
        Some(tail) => vec![range.start..range.start + 1, range.start + tail..range.end],
        None => Vec::new(),
    }
}

fn line_of(src: &str, pos: usize) -> usize {
    src.as_bytes()[..pos.min(src.len())].iter().filter(|&&b| b == b'\n').count()
}

/// O cursor está numa das linhas ocupadas pelo nó?
pub fn is_active(src: &str, d: &Decoration, cursor: usize) -> bool {
    let first = line_of(src, d.range.start);
    let end = src[..d.range.end.min(src.len())].trim_end_matches(['\n', '\r']).len();
    let last = line_of(src, end.max(d.range.start));
    (first..=last).contains(&line_of(src, cursor))
}

/// Trechos de sintaxe que devem ficar escondidos com o cursor em `cursor`.
pub fn hidden_markers(src: &str, decos: &[Decoration], cursor: usize) -> Vec<Range<usize>> {
    let mut hidden: Vec<_> = decos
        .iter()
        .filter(|d| !is_active(src, d, cursor))
        .flat_map(|d| d.markers.iter().cloned())
        .collect();
    hidden.sort_by_key(|r| r.start);
    hidden
}

/// Blocos desenhados renderizados (tabela, imagem): os que não estão em edição.
pub fn rendered_blocks<'a>(src: &str, decos: &'a [Decoration], cursor: usize) -> Vec<&'a Decoration> {
    decos
        .iter()
        .filter(|d| matches!(d.kind, Kind::Table(_) | Kind::Image { .. }))
        .filter(|d| !is_active(src, d, cursor))
        .collect()
}
