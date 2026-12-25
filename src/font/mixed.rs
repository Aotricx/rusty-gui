//! Lines with letters from right to left: their runs are shaped one after the other and stand in
//! the order of the eyes. Words of such scripts are set with the tables of a font and drawn whole.

use std::ops::Range;
use std::sync::OnceLock;

use super::{Chain, FontFace, FontWeight, ShapedGlyph, face, primary, register_design};
use super::{register_face, resolve, shape_plain, text_style};
use crate::geometry::Point;
use crate::shaping::Letter;
use crate::text::arabic::{self, Script};
use crate::text::bidi::{Paragraph, mirrored};
use crate::text::segmentation::grapheme_cluster_end;

/// Most letters shaped as one word, so that a text without spaces does not take ever longer.
const MAX_WORD: usize = 512;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// The script of a word with its face, and the weight to imitate.
    Word(Script, usize, FontWeight),
    /// Characters that only steer the ones around them.
    Silent,
    Other,
}

/// Letters that belong together.
struct Piece {
    clusters: Vec<Range<usize>>,
    kind: Kind,
}

/// Shapes a whole line with letters from right to left.
pub(super) fn shape_line(text: &str, size: f32, weight: FontWeight) -> (Vec<ShapedGlyph>, bool) {
    let mut glyphs = Vec::with_capacity(text.len());
    let mut host = false;
    for run in Paragraph::new(text, None).runs(text, 0..text.len()) {
        let rtl = run.is_rtl();
        host |= shape_part(text, run.range, rtl, size, weight, &mut glyphs);
    }
    (glyphs, host)
}

/// Shapes `range` of `text`, which runs in one direction, and appends its glyphs from left to
/// right. Letters at its ends keep the form their neighbours in `text` give them. Returns whether
/// the host measured any of it.
pub(crate) fn shape_part(
    text: &str,
    range: Range<usize>,
    rtl: bool,
    size: f32,
    weight: FontWeight,
    out: &mut Vec<ShapedGlyph>,
) -> bool {
    let chain = Chain::current(weight);
    let host_draws = crate::platform::portable::draws_text();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut at = range.start;
    while at < range.end {
        let end = grapheme_cluster_end(text, at).min(range.end);
        let cluster = &text[at..end];
        let script = cluster.chars().next().and_then(Script::of);
        let kind = match script {
            _ if cluster.chars().all(arabic::is_invisible) => Kind::Silent,
            Some(script) if host_draws => Kind::Word(script, usize::MAX, weight),
            Some(script) => face_for(script, cluster, weight, &chain)
                .map_or(Kind::Other, |(face, weight)| {
                    Kind::Word(script, face, weight)
                }),
            None => Kind::Other,
        };
        // Everything but words stays with its neighbours only from left to right, where the
        // usual path kerns it.
        let grows = |piece: &Piece| match kind {
            Kind::Word(..) => piece.clusters.len() < MAX_WORD,
            Kind::Silent => false,
            Kind::Other => !rtl,
        };
        match pieces.last_mut() {
            Some(piece) if piece.kind == kind && grows(piece) => piece.clusters.push(at..end),
            _ => pieces.push(Piece {
                clusters: std::iter::once(at..end).collect(),
                kind,
            }),
        }
        at = end;
    }
    if rtl {
        pieces.reverse();
    }
    let mut host = false;
    for piece in pieces {
        let (Some(first), Some(last)) = (piece.clusters.first(), piece.clusters.last()) else {
            continue;
        };
        let whole = first.start..last.end;
        match piece.kind {
            Kind::Silent => out.push(ShapedGlyph {
                cluster: whole,
                face_index: chain.head.or_else(primary).unwrap_or(usize::MAX),
                glyph_id: 0,
                advance: 0.,
                offset: Point::ZERO,
                hidden: true,
                native: false,
                weight,
                word: 0,
            }),
            Kind::Word(..) if host_draws => {
                host = true;
                host_word(text, &piece.clusters, rtl, size, weight, out);
            }
            Kind::Word(script, face, weight) => {
                own_word(
                    text,
                    &piece.clusters,
                    rtl,
                    size,
                    (script, face, weight),
                    out,
                );
            }
            Kind::Other => {
                let part = &text[whole.clone()];
                let turned = if rtl { turned(part) } else { None };
                let (run, measured) = shape_plain(turned.as_deref().unwrap_or(part), size, weight);
                host |= measured;
                out.extend(run.glyphs.into_iter().map(|mut g| {
                    g.cluster = if turned.is_some() {
                        whole.clone()
                    } else {
                        whole.start + g.cluster.start..whole.start + g.cluster.end
                    };
                    g
                }));
            }
        }
    }
    host
}

/// `cluster` with its mirror image, such as a bracket, when it has one.
pub(super) fn turned(cluster: &str) -> Option<String> {
    let mut chars = cluster.chars();
    let first = chars.next()?;
    let other = mirrored(first);
    (other != first).then(|| std::iter::once(other).chain(chars).collect())
}

fn has(index: usize, cluster: &str) -> bool {
    face(index).is_some_and(|f| {
        cluster
            .chars()
            .all(|c| arabic::is_invisible(c) || f.glyph_index(c) != 0)
    })
}

/// The face for a letter with its marks, and the weight that has to be imitated in it.
fn face_for(
    script: Script,
    cluster: &str,
    weight: FontWeight,
    chain: &Chain,
) -> Option<(usize, FontWeight)> {
    let own = chain.head.or_else(primary).filter(|&i| has(i, cluster));
    if let Some(index) = own {
        return Some((index, chain.weight_for(index)));
    }
    if let Some(found) = made_for(script, weight).filter(|&(index, _)| has(index, cluster)) {
        return Some(found);
    }
    let base = cluster.chars().find(|c| !arabic::is_invisible(*c))?;
    let (index, id) = resolve(base, chain);
    (id != 0).then(|| (index, chain.weight_for(index)))
}

/// Faces the systems draw a script with, before those that happen to have its letters.
fn made_for(script: Script, weight: FontWeight) -> Option<(usize, FontWeight)> {
    const HEBREW: &[&str] = &[
        "/System/Library/Fonts/SFHebrew.ttf",
        "/usr/share/fonts/noto/NotoSansHebrew-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansHebrew-Regular.ttf",
        "/system/fonts/NotoSansHebrew-Regular.ttf",
    ];
    const ARABIC: &[&str] = &[
        "/System/Library/Fonts/SFArabic.ttf",
        "/usr/share/fonts/noto/NotoSansArabic-Regular.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansArabic-Regular.ttf",
        "/system/fonts/NotoNaskhArabic-Regular.ttf",
    ];
    /// A face and the weight to imitate, once somebody asked.
    type Known = OnceLock<Option<(usize, FontWeight)>>;
    static FOUND: [[Known; 4]; 2] = [const { [const { OnceLock::new() }; 4] }; 2];
    let (row, paths) = match script {
        Script::Hebrew => (0, HEBREW),
        Script::Arabic => (1, ARABIC),
        _ => return None,
    };
    let open = |path: &str| {
        // Looking first saves every other system a failed read for each path.
        std::path::Path::new(path).exists().then_some(())?;
        register_face(&FontFace {
            path: path.into(),
            collection_index: 0,
            family: String::new(),
            style: String::new(),
            weight: 400,
            italic: false,
            monospace: false,
        })
    };
    *FOUND[row][weight as usize].get_or_init(|| {
        let (path, plain) = paths.iter().find_map(|&p| Some((p, open(p)?)))?;
        if weight == FontWeight::Regular {
            return Some((plain, weight));
        }
        // The weight as the font draws it, in its own design or its own file.
        let class = f32::from(weight.class());
        let heavy = register_design(plain, &[(*b"wght", class)]).or_else(|| {
            let name = match weight {
                FontWeight::Medium => "-Medium.",
                FontWeight::SemiBold => "-SemiBold.",
                _ => "-Bold.",
            };
            open(&path.replace("-Regular.", name))
        });
        Some(heavy.map_or((plain, weight), |index| (index, FontWeight::Regular)))
    })
}

/// Shapes a word with the tables of its face.
fn own_word(
    text: &str,
    clusters: &[Range<usize>],
    rtl: bool,
    size: f32,
    (script, index, weight): (Script, usize, FontWeight),
    out: &mut Vec<ShapedGlyph>,
) {
    let Some(face) = face(index) else { return };
    let mut letters = Vec::with_capacity(clusters.len() * 2);
    for (part, cluster) in clusters.iter().enumerate() {
        for (at, ch) in text[cluster.clone()].char_indices() {
            // A mark the face does not have is left out; the letter still says enough.
            let missing = at > 0 && face.glyph_index(ch) == 0;
            if arabic::is_invisible(ch) || missing {
                continue;
            }
            letters.push(Letter {
                ch,
                part,
                through: part,
                form: if script.joins() {
                    arabic::form_at(text, cluster.start + at, ch)
                } else {
                    arabic::Form::Isolated
                },
            });
        }
    }
    let glyphs = face.shape(&letters, script, rtl);
    let scale = size / face.units_per_em();
    // Joined letters keep together, whatever room the text asks for between its letters.
    let spacing = if script.joins() { 0. } else { text_style().3 };
    let more = weight.extra_weight_px(size) * 0.45;
    let blank = |cluster: usize, advance: f32| ShapedGlyph {
        cluster: clusters[cluster].clone(),
        face_index: index,
        glyph_id: 0,
        advance,
        offset: Point::ZERO,
        hidden: true,
        native: false,
        weight,
        word: 0,
    };

    // Glyphs that cannot be told apart by letter form a group, such as a lam with its alef.
    let mut groups: Vec<(usize, usize, Range<usize>)> = Vec::with_capacity(clusters.len());
    for (n, glyph) in glyphs.iter().enumerate() {
        match groups.last_mut() {
            Some(group) if glyph.first <= group.1 => {
                group.0 = group.0.min(glyph.first);
                group.1 = group.1.max(glyph.last);
                group.2.end = n + 1;
            }
            _ => groups.push((glyph.first, glyph.last, n..n + 1)),
        }
    }
    // Characters that show nothing keep a place to stand at.
    let mut covered = 0;
    let mut at = 0;
    while at <= groups.len() {
        let next = groups.get(at).map_or(clusters.len(), |g| g.0);
        if covered < next {
            groups.insert(at, (covered, covered, 0..0));
            covered += 1;
        } else {
            covered = groups.get(at).map_or(covered, |g| g.1 + 1);
        }
        at += 1;
    }
    if rtl {
        groups.reverse();
    }
    // Unique within the line, and never zero.
    // No other word starts one byte further, since these letters have two.
    let word = (clusters[0].start as u32).max(1);
    for (first, last, members) in groups {
        let count = last - first + 1;
        let part = |n: usize| if rtl { last - n } else { first + n };
        if members.is_empty() {
            out.push(blank(first, 0.));
            continue;
        }
        let shown = &glyphs[members.clone()];
        let whole: f32 = shown.iter().map(|g| g.advance * scale).sum::<f32>()
            + shown.iter().filter(|g| g.advance > 0.).count() as f32 * more;
        // Every letter of a group takes an equal part of its width.
        let share = whole / count as f32 + spacing;
        let mut pen = 0.;
        for n in 0..shown.len() {
            let glyph = &shown[if rtl { shown.len() - 1 - n } else { n }];
            let advance = glyph.advance * scale + if glyph.advance > 0. { more } else { 0. };
            // The last one moves the pen for all of them.
            let step = if n + 1 == shown.len() { share } else { 0. };
            out.push(ShapedGlyph {
                cluster: clusters[part(0)].clone(),
                face_index: index,
                glyph_id: glyph.id,
                advance: step,
                offset: Point::new(pen + glyph.x * scale, -glyph.y * scale),
                hidden: false,
                native: false,
                weight,
                word,
            });
            pen += advance;
        }
        for n in 1..count {
            let mut rest = blank(part(n), share);
            rest.word = word;
            out.push(rest);
        }
    }
}

/// Measures a word whose letters the host draws. Letters that join are narrower than alone, so
/// each takes what it adds to the ones before it.
fn host_word(
    text: &str,
    clusters: &[Range<usize>],
    rtl: bool,
    size: f32,
    weight: FontWeight,
    out: &mut Vec<ShapedGlyph>,
) {
    use crate::platform::portable::width;
    let measure = |text: &str| width(text, size, weight).unwrap_or(0.);
    let joiner = |at: usize| {
        if arabic::joined_at(text, at) {
            "\u{200D}"
        } else {
            ""
        }
    };
    // The host is asked as rarely as a long word allows.
    const STEP: usize = 32;
    let mut advances = Vec::with_capacity(clusters.len());
    for part in clusters.chunks(STEP) {
        let start = part[0].start;
        let before = joiner(start);
        let edge = |cluster: &Range<usize>| {
            let shown = &text[start..cluster.end];
            measure(&format!("{before}{shown}{}", joiner(cluster.end)))
        };
        let mut edges: Vec<f32> = part.iter().map(edge).collect();
        // A letter can take less room beside the next one, but the word is as wide as it is.
        for at in (1..edges.len()).rev() {
            edges[at - 1] = edges[at - 1].min(edges[at]);
        }
        let mut done = 0.;
        for edge in edges {
            advances.push(edge - done);
            done = edge;
        }
    }
    let mut glyphs: Vec<ShapedGlyph> = clusters
        .iter()
        .zip(advances)
        .map(|(cluster, advance)| ShapedGlyph {
            cluster: cluster.clone(),
            face_index: usize::MAX,
            glyph_id: 0,
            advance,
            offset: Point::ZERO,
            hidden: false,
            native: false,
            weight,
            word: 0,
        })
        .collect();
    if rtl {
        glyphs.reverse();
    }
    out.append(&mut glyphs);
}
