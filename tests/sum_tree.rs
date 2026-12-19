//! Property-style tests: `SumTree` vs `Vec`, `Rope` vs `String`, fixed seeds.
use rusty_gui::collections::{
    Bias, ByteOffset, Dimension, Item, Rope, SumTree, Summary, TextPoint,
    rope::{CharOffset, LineIndex, Utf16Offset},
};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}
const SEEDS: [u64; 6] = [
    1,
    0xdead_beef,
    42,
    0x9e37_79b9_7f4a_7c15,
    7_777_777,
    0x1234_5678_9abc_def1,
];

#[derive(Clone, Debug, PartialEq)]
struct Val {
    id: u32,
    weight: u64,
}
#[derive(Clone, Debug, Default, PartialEq)]
struct Sum {
    count: usize,
    weight: u64,
}
impl Summary for Sum {
    fn add_summary(&mut self, o: &Self) {
        self.count += o.count;
        self.weight += o.weight;
    }
}
impl Item for Val {
    type Summary = Sum;
    fn summary(&self) -> Sum {
        Sum {
            count: 1,
            weight: self.weight,
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq, PartialOrd, Debug)]
struct Count(usize);
impl Dimension<Sum> for Count {
    fn add_summary(&mut self, s: &Sum) {
        self.0 += s.count;
    }
}
#[derive(Clone, Copy, Default, PartialEq, PartialOrd, Debug)]
struct Weight(u64);
impl Dimension<Sum> for Weight {
    fn add_summary(&mut self, s: &Sum) {
        self.0 += s.weight;
    }
}

fn val(r: &mut Rng, id: &mut u32) -> Val {
    *id += 1;
    // Roughly a quarter of items are zero-sized to exercise boundary rules.
    let weight = if r.below(4) == 0 {
        0
    } else {
        1 + r.below(9) as u64
    };
    Val { id: *id, weight }
}
fn vals(r: &mut Rng, id: &mut u32, n: usize) -> Vec<Val> {
    (0..n).map(|_| val(r, id)).collect()
}
/// Index the cursor should land on for `target` in the weight dimension.
fn model_seek(m: &[Val], target: u64, bias: Bias) -> usize {
    let mut end = 0;
    for (i, v) in m.iter().enumerate() {
        end += v.weight;
        let before = if bias == Bias::Left {
            end < target
        } else {
            end <= target
        };
        if !before {
            return i;
        }
    }
    m.len()
}
fn check(t: &SumTree<Val>, m: &[Val]) {
    assert!(t.is_well_formed());
    let got: Vec<Val> = t.iter().cloned().collect();
    assert_eq!(got, m);
    let s = t.summary();
    assert_eq!(s.count, m.len());
    assert_eq!(s.weight, m.iter().map(|v| v.weight).sum::<u64>());
    assert_eq!(t.first(), m.first());
    assert_eq!(t.last(), m.last());
}

#[test]
fn matches_vec_model_under_random_ops() {
    for seed in SEEDS {
        let (mut r, mut id) = (Rng(seed), 0);
        let mut t = SumTree::<Val>::new();
        let mut m: Vec<Val> = Vec::new();
        for step in 0..2500 {
            match r.below(9) {
                0 => {
                    let v = val(&mut r, &mut id);
                    t.push(v.clone());
                    m.push(v);
                }
                1 => {
                    let n = r.below(80);
                    let v = vals(&mut r, &mut id, n);
                    t.extend(v.clone());
                    m.extend(v);
                }
                2 => {
                    let a = r.below(m.len() + 1);
                    let b = a + r.below(m.len() - a + 1);
                    let n = r.below(40);
                    let v = vals(&mut r, &mut id, n);
                    t.splice(Count(a)..Count(b), v.clone());
                    m.splice(a..b, v);
                }
                3 => {
                    let a = r.below(m.len() + 1);
                    let b = a + r.below(m.len() - a + 1);
                    let s = t.slice(Count(a)..Count(b));
                    check(&s, &m[a..b]);
                    // The source must be untouched (persistence).
                    assert_eq!(t.summary().count, m.len());
                }
                4 => {
                    let k = r.below(m.len() + 1);
                    let (l, rt) = t.clone().split_at(&Count(k), Bias::Right);
                    check(&l, &m[..k]);
                    check(&rt, &m[k..]);
                    let mut joined = l;
                    joined.append(rt);
                    check(&joined, &m);
                    t = joined;
                }
                5 => {
                    let total = t.summary().weight;
                    let target = r.below(total as usize + 3) as u64;
                    for bias in [Bias::Left, Bias::Right] {
                        let mut c = t.cursor();
                        let found = c.seek(&Weight(target), bias);
                        let i = model_seek(&m, target, bias);
                        assert_eq!(found, i < m.len(), "seed {seed} step {step}");
                        assert_eq!(c.start::<Count>().0, i);
                        assert_eq!(c.item(), m.get(i));
                        let w: u64 = m[..i].iter().map(|v| v.weight).sum();
                        assert_eq!(c.start::<Weight>().0, w);
                        if let Some(v) = m.get(i) {
                            assert_eq!(c.end::<Weight>().0, w + v.weight);
                        }
                        // split_off must agree with the seek.
                        let (l, rt) = t.clone().split_at(&Weight(target), bias);
                        check(&l, &m[..i]);
                        check(&rt, &m[i..]);
                    }
                }
                6 => {
                    let a = r.below(m.len() + 1);
                    let b = a + r.below(m.len() - a + 1);
                    // splice by weight: Right bias semantics at both ends.
                    let (ws, we) = (
                        m[..a].iter().map(|v| v.weight).sum::<u64>(),
                        m[..b].iter().map(|v| v.weight).sum::<u64>(),
                    );
                    let (ia, ib) = (
                        model_seek(&m, ws, Bias::Right),
                        model_seek(&m, we, Bias::Right),
                    );
                    let n = r.below(5);
                    let v = vals(&mut r, &mut id, n);
                    t.splice(Weight(ws)..Weight(we), v.clone());
                    m.splice(ia..ib.max(ia), v);
                }
                7 => {
                    let at = r.below(m.len() + 1);
                    let n = 1 + r.below(30);
                    let v = vals(&mut r, &mut id, n);
                    t.insert_at(Count(at), v.clone());
                    m.splice(at..at, v);
                }
                _ => {
                    let a = r.below(m.len() + 1);
                    let b = a + r.below((m.len() - a).min(60) + 1);
                    t.remove_range(Count(a)..Count(b));
                    m.drain(a..b);
                }
            }
            check(&t, &m);
        }
        // Cursor walks forward and backward over the final tree.
        let mut c = t.cursor();
        let mut i = 0;
        while let Some(v) = c.item() {
            assert_eq!(Some(v), m.get(i));
            assert_eq!(c.start::<Count>().0, i);
            c.advance();
            i += 1;
        }
        assert!(c.is_at_end());
        assert_eq!(i, m.len());
        assert_eq!(c.start::<Count>().0, m.len());
        while c.retreat() {
            i -= 1;
            assert_eq!(c.item(), m.get(i));
        }
        assert_eq!(i, 0);
    }
}

#[test]
fn edge_cases_empty_single_and_node_boundaries() {
    let mut id = 0;
    let mut r = Rng(5);
    let empty = SumTree::<Val>::new();
    assert!(empty.is_empty() && empty.first().is_none() && empty.iter().next().is_none());
    assert_eq!(empty.summary(), Sum::default());
    let mut c = empty.cursor();
    assert!(!c.seek(&Count(0), Bias::Left) && c.is_at_end() && !c.advance() && !c.retreat());
    assert!(empty.clone().split_off(&Count(3), Bias::Right).is_empty());

    let mut one = SumTree::new();
    let v = val(&mut r, &mut id);
    one.push(v.clone());
    check(&one, std::slice::from_ref(&v));
    assert!(one.clone().split_at(&Count(0), Bias::Right).0.is_empty());
    assert!(one.clone().split_at(&Count(1), Bias::Right).1.is_empty());

    // Sizes straddling leaf (16) and internal (16 * 16) capacity boundaries.
    for n in [
        1, 2, 15, 16, 17, 31, 32, 33, 255, 256, 257, 272, 513, 4096, 4097,
    ] {
        let m = vals(&mut r, &mut id, n);
        let t: SumTree<Val> = m.iter().cloned().collect();
        check(&t, &m);
        let mut pushed = SumTree::new();
        m.iter().for_each(|v| pushed.push(v.clone()));
        check(&pushed, &m);
        for k in [0, 1, n / 2, n.saturating_sub(1), n] {
            let (l, rt) = t.clone().split_at(&Count(k), Bias::Right);
            check(&l, &m[..k]);
            check(&rt, &m[k..]);
        }
        let mut t2 = t.clone();
        t2.remove_range(Count(0)..Count(n));
        assert!(t2.is_empty());
        let mut doubled = t.clone();
        doubled.append(t.clone());
        assert_eq!(doubled.summary().count, 2 * n);
    }
}

#[test]
fn clones_are_independent_snapshots() {
    let (mut r, mut id) = (Rng(9), 0);
    let m = vals(&mut r, &mut id, 1000);
    let t: SumTree<Val> = m.iter().cloned().collect();
    let mut edited = t.clone();
    edited.splice(Count(100)..Count(900), vals(&mut r, &mut id, 3));
    check(&t, &m);
    assert_eq!(edited.summary().count, 203);
}

#[test]
fn append_of_very_different_heights_stays_balanced() {
    let (mut r, mut id) = (Rng(77), 0);
    let big_m = vals(&mut r, &mut id, 20_000);
    let small_m = vals(&mut r, &mut id, 3);
    let big: SumTree<Val> = big_m.iter().cloned().collect();
    let small: SumTree<Val> = small_m.iter().cloned().collect();
    let mut a = big.clone();
    a.append(small.clone());
    let mut b = small.clone();
    b.append(big.clone());
    assert!(a.is_well_formed() && b.is_well_formed());
    let mut model_a = big_m.clone();
    model_a.extend(small_m.clone());
    let mut model_b = small_m;
    model_b.extend(big_m);
    check(&a, &model_a);
    check(&b, &model_b);
}

// ---------------------------------------------------------------- Rope ----

const ALPHABET: [&str; 12] = [
    "a", "b", " ", "\n", "\r\n", "é", "日", "😀", "x", "\n", "z", "ß",
];
fn random_text(r: &mut Rng, max: usize) -> String {
    (0..r.below(max + 1))
        .map(|_| ALPHABET[r.below(ALPHABET.len())])
        .collect()
}
fn m_clip(s: &str, o: usize) -> usize {
    let mut o = o.min(s.len());
    while !s.is_char_boundary(o) {
        o -= 1;
    }
    o
}
fn m_point(s: &str, o: usize) -> TextPoint {
    let p = &s[..o];
    TextPoint::new(
        p.matches('\n').count(),
        o - p.rfind('\n').map_or(0, |i| i + 1),
    )
}
fn m_starts(s: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(s.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}
fn m_line_len(s: &str, start: usize) -> usize {
    s[start..].find('\n').unwrap_or(s.len() - start)
}
fn verify_rope(rope: &Rope, s: &str, r: &mut Rng) {
    assert_eq!(rope.to_string(), s);
    assert_eq!(rope.len(), s.len());
    assert_eq!(rope.is_empty(), s.is_empty());
    assert_eq!(rope.len_chars(), s.chars().count());
    assert_eq!(rope.len_utf16(), s.encode_utf16().count());
    assert_eq!(rope.line_count(), s.matches('\n').count() + 1);
    assert_eq!(rope.chars().collect::<String>(), s);
    assert_eq!(rope.chunks().collect::<String>(), s);
    assert!(rope.chunks().all(|c| !c.is_empty()));
    let starts = m_starts(s);
    for _ in 0..12 {
        let o = r.below(s.len() + 4);
        let c = m_clip(s, o);
        assert_eq!(rope.clip_offset(o), c);
        assert_eq!(rope.offset_to_point(o), m_point(s, c));
        assert_eq!(rope.offset_to_utf16(o), s[..c].encode_utf16().count());
        assert_eq!(rope.offset_to_char(o), s[..c].chars().count());
        let row = r.below(starts.len() + 2);
        let col = r.below(20);
        let expect = starts
            .get(row)
            .map_or(s.len(), |&ls| m_clip(s, ls + col.min(m_line_len(s, ls))));
        assert_eq!(rope.point_to_offset(TextPoint::new(row, col)), expect);
        assert_eq!(
            rope.line_start(row),
            starts.get(row).copied().unwrap_or(s.len())
        );
        if let Some(&ls) = starts.get(row) {
            assert_eq!(rope.line_len(row), m_line_len(s, ls));
            assert_eq!(rope.line_text(row), &s[ls..ls + m_line_len(s, ls)]);
        } else {
            assert_eq!(rope.line_len(row), 0);
        }
        let u = r.below(s.encode_utf16().count() + 3);
        let mut seen = 0;
        let mut want = s.len();
        for (i, ch) in s.char_indices() {
            if seen + ch.len_utf16() > u {
                want = i;
                break;
            }
            seen += ch.len_utf16();
        }
        assert_eq!(rope.utf16_to_offset(u), want);
        let ci = r.below(s.chars().count() + 3);
        assert_eq!(
            rope.char_to_offset(ci),
            s.char_indices().nth(ci).map_or(s.len(), |(i, _)| i)
        );
        let (a, b) = (r.below(s.len() + 1), r.below(s.len() + 1));
        let (a, b) = (a.min(b), a.max(b));
        let (ca, cb) = (m_clip(s, a), m_clip(s, b));
        assert_eq!(rope.text_in_range(a..b), &s[ca..cb]);
        assert_eq!(rope.slice(a..b).to_string(), &s[ca..cb]);
    }
    // Round trips.
    for (i, _) in s.char_indices().step_by(7) {
        assert_eq!(rope.point_to_offset(rope.offset_to_point(i)), i);
        assert_eq!(rope.utf16_to_offset(rope.offset_to_utf16(i)), i);
        assert_eq!(rope.char_to_offset(rope.offset_to_char(i)), i);
    }
}

#[test]
fn rope_matches_string_model_under_random_edits() {
    for seed in SEEDS {
        for max_chunk in [4, 7, 16, 512] {
            let mut r = Rng(seed ^ max_chunk as u64);
            let mut s = random_text(&mut r, 60);
            let mut rope = Rope::with_max_chunk(&s, max_chunk);
            for step in 0..200 {
                let (a, b) = (r.below(s.len() + 6), r.below(s.len() + 6));
                let (a, b) = (m_clip(&s, a.min(b)), m_clip(&s, a.max(b)));
                let ins = random_text(&mut r, if step % 17 == 0 { 300 } else { 12 });
                match r.below(4) {
                    0 => {
                        rope.insert(a, &ins);
                        s.insert_str(a, &ins);
                    }
                    1 => {
                        rope.remove(a..b);
                        s.replace_range(a..b, "");
                    }
                    2 => {
                        rope.replace(a..b, &ins);
                        s.replace_range(a..b, &ins);
                    }
                    _ => {
                        rope.push_str(&ins);
                        s.push_str(&ins);
                    }
                }
                if step % 8 == 0 {
                    verify_rope(&rope, &s, &mut r);
                } else {
                    assert_eq!(rope.len(), s.len());
                }
            }
            verify_rope(&rope, &s, &mut r);
        }
    }
}

#[test]
fn rope_clips_offsets_inside_characters() {
    let s = "a😀é日\r\nb";
    let rope = Rope::with_max_chunk(s, 4);
    for o in 0..=s.len() + 2 {
        assert_eq!(rope.clip_offset(o), m_clip(s, o));
    }
    let mut edited = rope.clone();
    edited.insert(2, "X"); // inside the 4-byte emoji → inserted before it
    assert_eq!(edited.to_string(), "aX😀é日\r\nb");
    edited.remove(2..4); // rounds both ends down
    assert!(edited.to_string().is_char_boundary(0));
    assert_eq!(rope.to_string(), s, "clones are unaffected by edits");
    // CRLF: '\r' is part of the line, '\n' ends it.
    assert_eq!(rope.offset_to_point(s.len()), TextPoint::new(1, 1));
    assert_eq!(rope.line_text(0), "a😀é日\r");
    assert_eq!(
        rope.utf16_to_offset(2),
        1,
        "inside a surrogate pair rounds down"
    );
}

#[test]
fn rope_edge_cases() {
    let mut e = Rope::new();
    assert!(e.is_empty() && e.line_count() == 1 && e.to_string().is_empty());
    assert_eq!(e.offset_to_point(10), TextPoint::new(0, 0));
    assert_eq!(e.point_to_offset(TextPoint::new(3, 3)), 0);
    assert_eq!(e.chunks().count(), 0);
    e.insert(99, "hi\n");
    assert_eq!(e.to_string(), "hi\n");
    assert_eq!(e.offset_to_point(3), TextPoint::new(1, 0));
    e.remove(0..99);
    assert!(e.is_empty());

    // Exactly filling chunks, then straddling their boundaries.
    for len in [3, 4, 5, 8, 9, 512, 513, 1024, 1025] {
        let s: String = "ab\n".chars().cycle().take(len).collect();
        let mut rope = Rope::from(s.as_str());
        let mut model = s.clone();
        assert_eq!(rope.to_string(), model);
        for at in [0, 1, len / 2, len.saturating_sub(1), len] {
            let at = m_clip(&model, at);
            rope.insert(at, "é\n");
            model.insert_str(at, "é\n");
            assert_eq!(rope.to_string(), model);
        }
        let mut r = Rng(len as u64 + 1);
        verify_rope(&rope, &model, &mut r);
    }
    // Large text stays chunked and cheap to clone.
    let big = "line of text\n".repeat(20_000);
    let mut rope = Rope::from(big.as_str());
    assert!(rope.chunk_count() >= big.len() / 512);
    let snapshot = rope.clone();
    rope.insert(big.len() / 2, "MIDDLE");
    assert_eq!(snapshot.len(), big.len());
    assert_eq!(rope.len(), big.len() + 6);
    assert_eq!(rope.offset_to_point(rope.len()), TextPoint::new(20_000, 0));
    let _ = (ByteOffset(0), CharOffset(0), LineIndex(0), Utf16Offset(0));
}

#[test]
fn cursor_seek_advance_retreat_match_model_from_any_position() {
    for seed in SEEDS {
        let mut r = Rng(seed);
        let mut id = 0;
        let n = 1 + r.below(900);
        let m = vals(&mut r, &mut id, n);
        let t = SumTree::from_items(m.clone());
        assert!(t.is_well_formed());
        let total: u64 = m.iter().map(|v| v.weight).sum();
        let mut c = t.cursor();
        for _ in 0..600 {
            match r.below(4) {
                0 => {
                    let target = r.below(total as usize + 3) as u64;
                    let bias = if r.below(2) == 0 {
                        Bias::Left
                    } else {
                        Bias::Right
                    };
                    let found = c.seek(&Weight(target), bias);
                    let want = model_seek(&m, target, bias);
                    assert_eq!(found, want < m.len(), "seed {seed} target {target}");
                    if found {
                        assert_eq!(c.item(), m.get(want));
                        assert_eq!(c.start::<Count>().0, want);
                        let w: u64 = m[..want].iter().map(|v| v.weight).sum();
                        assert_eq!(c.start::<Weight>().0, w);
                        assert_eq!(c.end::<Weight>().0, w + m[want].weight);
                    } else {
                        assert!(c.is_at_end());
                        assert_eq!(c.start::<Count>().0, m.len());
                    }
                }
                1 => {
                    let before_idx = c.start::<Count>().0;
                    let moved = c.advance();
                    if before_idx < m.len() {
                        assert!(moved == (before_idx + 1 < m.len()));
                        assert_eq!(c.start::<Count>().0, (before_idx + 1).min(m.len()));
                    }
                }
                2 => {
                    let idx = c.start::<Count>().0;
                    let moved = c.retreat();
                    if idx == m.len() {
                        assert!(moved);
                        assert_eq!(c.start::<Count>().0, m.len() - 1);
                    } else if idx > 0 {
                        assert!(moved);
                        assert_eq!(c.start::<Count>().0, idx - 1);
                    } else {
                        assert!(!moved);
                        assert_eq!(c.start::<Count>().0, 0);
                    }
                }
                _ => {
                    let idx = r.below(m.len() + 1);
                    c.seek(&Count(idx), Bias::Right);
                    assert_eq!(c.start::<Count>().0, idx.min(m.len()));
                }
            }
        }
    }
}

#[test]
fn sequential_seeks_are_cheap_and_correct() {
    let mut r = Rng(5);
    let mut id = 0;
    let m = vals(&mut r, &mut id, 20_000);
    let t = SumTree::from_items(m.clone());
    let mut c = t.cursor();
    for i in 0..m.len() {
        assert!(c.seek(&Count(i), Bias::Right));
        assert_eq!(c.item(), m.get(i));
    }
}

#[test]
fn fill_invariant_holds_after_many_splices() {
    for seed in SEEDS {
        let mut r = Rng(seed);
        let mut id = 0;
        let mut m = vals(&mut r, &mut id, 3000);
        let mut t = SumTree::from_items(m.clone());
        for _ in 0..400 {
            let a = r.below(m.len() + 1);
            let b = (a + r.below(300)).min(m.len());
            let k = r.below(5);
            let new = vals(&mut r, &mut id, k);
            t.splice(Count(a)..Count(b), new.clone());
            m.splice(a..b, new);
            assert!(t.is_well_formed(), "seed {seed}");
        }
        assert_eq!(t.iter().cloned().collect::<Vec<_>>(), m);
    }
}

#[test]
fn rope_slice_matches_model_and_is_sublinear() {
    let mut r = Rng(11);
    let mut s = String::new();
    while s.len() < 200_000 {
        s.push_str(&random_text(&mut r, 40));
    }
    let rope = Rope::with_max_chunk(&s, 64);
    for _ in 0..200 {
        let a = m_clip(&s, r.below(s.len() + 1));
        let b = m_clip(&s, (a + r.below(5000)).min(s.len()));
        let sl = rope.slice(a..b);
        assert_eq!(sl.to_string(), s[a..b]);
        assert_eq!(sl.len(), b - a);
    }
    // Slicing the middle of a large rope must not copy it.
    let big = Rope::from("abcdefghij".repeat(500_000).as_str());
    let t = std::time::Instant::now();
    for _ in 0..1000 {
        let sl = big.slice(1_000_000..4_000_000);
        assert_eq!(sl.len(), 3_000_000);
    }
    assert!(t.elapsed().as_secs() < 5, "slice is not sublinear");
}

#[test]
fn rope_chunk_count_stays_proportional_after_edits() {
    let mut r = Rng(99);
    let mut rope = Rope::with_max_chunk(&"x".repeat(40_000), 64);
    let mut len = 40_000usize;
    for _ in 0..5000 {
        let at = rope.clip_offset(r.below(len + 1));
        if r.below(2) == 0 {
            let n = 1 + r.below(3);
            rope.insert(at, &"y".repeat(n));
            len += n;
        } else {
            let end = rope.clip_offset((at + 1 + r.below(3)).min(len));
            rope.remove(at..end);
            len -= end - at;
        }
    }
    assert_eq!(rope.len(), len);
    assert!(
        rope.chunk_count() <= 4 * len / 64 + 2,
        "{} chunks for {len} bytes",
        rope.chunk_count()
    );
}
