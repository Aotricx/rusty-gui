//! A damaged file or a strange server gives an error or a picture with a hole. It never ends the
//! app, keeps it busy or takes its memory. Every reader of bytes from outside is tried here with
//! valid samples that were cut, flipped and filled with numbers at their limits. How to search
//! longer is written in `common/broken.rs`; faults that were found stand in the tests of their
//! readers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "common/broken.rs"]
mod broken;

use broken::{Reader, try_reader};
use rusty_gui::diagram::{ExportOptions, Scene, export_png, export_svg};
use rusty_gui::graphics::Frame;
use rusty_gui::media::{Captions, Decoders, plan, rewrap};
use rusty_gui::pdf::{PdfDocument, PdfPart};
#[cfg(unix)]
use rusty_gui::platform::atspi_bus;
use rusty_gui::platform::dbus;
use rusty_gui::syntax::{Lang, State, tokenize_line};
use rusty_gui::terminal::{Snapshot, TerminalState};
use rusty_gui::ttf::TrueTypeFont;
use rusty_gui::{Color, Rect, Size, SvgDocument, code, crypto, diff, image, ipc};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::io::{self, BufReader, Cursor, Read, Write};

thread_local! {
    static HELD: Cell<isize> = const { Cell::new(0) };
    static MOST: Cell<isize> = const { Cell::new(0) };
}

fn count(bytes: isize) {
    let held = HELD.get() + bytes;
    HELD.set(held);
    MOST.set(MOST.get().max(held));
}

struct Counting;

// SAFETY: every call goes on to the system allocator unchanged. The counters are plain cells of
// the thread without a destructor, so they allocate nothing and live as long as it.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        // SAFETY: the layout is the caller's.
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as isize);
        // SAFETY: the layout is the caller's.
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        // SAFETY: the pointer came from the system allocator with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(size as isize - layout.size() as isize);
        // SAFETY: as for `dealloc`, and the caller's new size.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn meter(reset: bool) -> usize {
    if reset {
        MOST.set(HELD.get());
    }
    MOST.get().max(0) as usize
}

fn no_mend(_: &mut [u8]) {}

struct Try<'a> {
    openers: &'a [&'a str],
    rounds: usize,
    memory: usize,
    mend: fn(&mut [u8]),
}
const TEXT: Try<'_> = Try {
    openers: &[],
    rounds: 1000,
    memory: 128,
    mend: no_mend,
};
/// Pictures may be as large as the library allows, and be converted once.
const PICTURE: Try<'_> = Try {
    openers: &[],
    rounds: 1000,
    memory: 800,
    mend: no_mend,
};

impl Try<'_> {
    fn on(&self, name: &str, samples: Vec<Vec<u8>>, read: impl Fn(&[u8]) + Sync) {
        let reader = Reader {
            name,
            samples,
            openers: self.openers,
            rounds: self.rounds,
            memory: self.memory,
            mend: self.mend,
            read: &read,
        };
        try_reader(&reader, Some(meter));
    }
    fn on_text(&self, name: &str, samples: &[&str], read: impl Fn(&str) + Sync) {
        let samples = samples.iter().map(|s| s.as_bytes().to_vec()).collect();
        self.on(name, samples, |data| read(&String::from_utf8_lossy(data)));
    }
}

macro_rules! file {
    ($name:literal) => {
        include_bytes!(concat!("fixtures/", $name)).to_vec()
    };
}

fn pixels(width: u32, height: u32) -> Vec<u8> {
    let at = |i: u32| (i * 7 % 251) as u8;
    (0..width * height * 4).map(at).collect()
}

/// A PNG of these chunks with right checksums.
fn png(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in chunks {
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(*kind);
        out.extend(data);
        out.extend([0; 4]);
    }
    mend_png(&mut out);
    out
}
fn mend_png(data: &mut [u8]) {
    let mut at = 8;
    while let Some(length) = data.get(at..).and_then(|d| d.first_chunk::<4>()) {
        let end = at + 8 + u32::from_be_bytes(*length) as usize;
        let Some(sum) = data.get(at + 4..end).map(crypto::crc32) else {
            return;
        };
        let Some(place) = data.get_mut(end..end + 4) else {
            return;
        };
        place.copy_from_slice(&sum.to_be_bytes());
        at = end + 4;
    }
}

#[test]
fn png_pictures() {
    let head = |w: u32, h: u32, bits: u8, kind: u8, laced: u8| {
        let mut data = [w.to_be_bytes(), h.to_be_bytes()].concat();
        data.extend([bits, kind, 0, 0, laced]);
        (b"IHDR", data)
    };
    let body = |len: usize| {
        let raw: Vec<u8> = (0..len).map(|i| (i % 5) as u8).collect();
        (b"IDAT", crypto::zlib_encode(&raw))
    };
    let palette = (b"PLTE", (0..48).collect::<Vec<u8>>());
    let end = || (b"IEND", vec![]);
    let samples = vec![
        rusty_gui::png::encode_png(9, 7, &pixels(9, 7)),
        file!("baseline-40x24.png"),
        png(&[
            head(16, 8, 4, 3, 0),
            palette,
            (b"tRNS", vec![0, 9, 200]),
            body(72),
            end(),
        ]),
        png(&[head(12, 9, 8, 6, 1), body(500), end()]),
        png(&[
            head(5, 4, 16, 2, 0),
            (b"tRNS", vec![0; 6]),
            body(124),
            end(),
        ]),
    ];
    let mend = mend_png;
    Try { mend, ..PICTURE }.on("png", samples, |data| {
        let _ = image::decode_png(data);
    });
}

#[test]
fn jpeg_pictures() {
    let samples = vec![
        file!("baseline-37x21.jpg"),
        file!("baseline-444-40x24.jpg"),
        file!("baseline-gray-40x24.jpg"),
        file!("progressive-40x24.jpg"),
        file!("progressive-444-restart-40x24.jpg"),
        file!("progressive-gray-40x24.jpg"),
    ];
    PICTURE.on("jpeg", samples, |data| {
        let _ = image::decode_jpeg(data);
    });
}

fn gif() -> Vec<u8> {
    let mut gif = b"GIF89a\x04\0\x03\0\x91\0\0\0\0\0\xff\0\0\0\xff\0\0\0\xff".to_vec();
    gif.extend(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0");
    for (left, dispose) in [(0u8, 4u8), (1, 8), (0, 12)] {
        gif.extend([0x21, 0xf9, 4, dispose | 1, 5, 0, 1, 0]);
        gif.extend([0x2c, left, 0, 0, 0, 3, 0, 3, 0, 0x40, 2]);
        // Codes of 3 bits, with a clear code before every pixel pair.
        let codes = [4u32, 1, 2, 4, 3, 0, 4, 1, 1, 4, 2, 3, 4, 0, 5];
        let bits = codes
            .iter()
            .rev()
            .fold(0u64, |all, c| all << 3 | u64::from(*c));
        gif.push(6);
        gif.extend(&bits.to_le_bytes()[..6]);
        gif.push(0);
    }
    gif.push(0x3b);
    gif
}

#[test]
fn gif_pictures() {
    let first = image::decode_gif(&gif()).and_then(|mut g| g.next_frame());
    assert!(first.unwrap().is_some(), "the sample is a valid file");
    PICTURE.on("gif", vec![gif()], |data| {
        let Ok(mut film) = image::decode_gif(data) else {
            return;
        };
        while let Ok(Some(_)) = film.next_frame() {}
    });
}

#[test]
fn bmp_and_ppm_pictures() {
    let mut bmp =
        b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x05\0\0\0\x04\0\0\0\x01\0\x18\0".to_vec();
    bmp.extend([0; 24]);
    bmp.extend([90; 64]);
    bmp[2] = bmp.len() as u8;
    assert!(
        image::decode_bmp(&bmp).is_ok(),
        "the sample is a valid file"
    );
    let mut binary = b"P6 5 4 255\n".to_vec();
    binary.extend([80; 60]);
    let plain = b"P3\n# a remark\n2 2\n255\n1 2 3 4 5 6 7 8 9 10 11 12\n".to_vec();
    let openers = &["#", "1 "][..];
    Try { openers, ..PICTURE }.on("bmp-ppm", vec![bmp, binary, plain], |data| {
        let _ = image::decode(data);
    });
}

#[test]
fn films() {
    let samples = vec![
        file!("media/h264-aac.mkv"),
        file!("media/h264-mp3.avi"),
        file!("media/h264-aac.flv"),
        file!("media/vp9-opus.webm"),
        file!("media/vp8-vorbis.webm"),
        file!("media/hev1.mp4"),
        file!("media/xvid.avi"),
        file!("media/vorbis.mka"),
        file!("media/av1-aac.mp4"),
        file!("media/av1-aac-parts.mp4"),
    ];
    // Pictures are not coded again: that is the work of the system, not of a reader.
    let mut can = Decoders::ALL;
    can.vp8 = false;
    can.av1_recoded = false;
    Try { memory: 64, ..TEXT }.on("films", samples, |data| {
        let _ = plan(&mut Cursor::new(data), can);
        let mut made = Cursor::new(Vec::new());
        let _ = rewrap(&mut Cursor::new(data), &mut made, can, &|| false);
    });
}

#[test]
fn captions() {
    let samples = [
        "WEBVTT\n\nNOTE x\n\n1\n00:00.500 --> 00:02.000 line:0\n<b>Hi</b> &amp; bye\n\n01:02:03.004 --> 99:00:00.000\nTwo\nlines\n",
        "1\r\n00:00:01,000 --> 00:00:02,500\r\nHello\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\n{\\an8}There\r\n",
    ];
    let openers = &[
        "<",
        "&",
        "0:",
        "\n\n",
        " --> ",
        "00:00.000 --> 00:01.000\nx\n\n",
    ][..];
    Try { openers, ..TEXT }.on_text("captions", &samples, |text| {
        let captions = Captions::parse(text);
        let _ = captions.at(std::time::Duration::from_secs(1));
    });
}

/// The document with its packed streams unpacked, so that damage reaches what is in them.
fn unpacked(pdf: &[u8]) -> Vec<u8> {
    let find = |from: usize, what: &[u8]| {
        let rest = &pdf[from..];
        rest.windows(what.len())
            .position(|w| w == what)
            .map(|n| n + from)
    };
    let (mut out, mut at) = (vec![], 0);
    while let Some(start) = find(at, b"stream") {
        let body = start
            + 6
            + pdf[start + 6..]
                .iter()
                .take_while(|b| b"\r\n".contains(b))
                .count();
        let end = find(body, b"endstream").unwrap_or(pdf.len());
        let head = String::from_utf8_lossy(&pdf[at..start]).into_owned();
        let flate = head
            .rfind("/FlateDecode")
            .filter(|_| !head.contains("/Predictor"));
        match flate.and_then(|_| crypto::zlib_decode(&pdf[body..end], 1 << 20).ok()) {
            Some(plain) if head.is_ascii() => {
                let plainly = head.replace("/Filter /Flate", "/Filter/Flate");
                out.extend(plainly.replace("/Filter/FlateDecode", "").bytes());
                out.extend(b"stream\n");
                out.extend(plain);
                out.extend(b"\n");
            }
            _ => out.extend(&pdf[at..end]),
        }
        at = end + 9;
        out.extend(b"endstream");
        if at >= pdf.len() {
            return out;
        }
    }
    out.extend(&pdf[at..]);
    out
}

fn draw_pdf(data: &[u8]) {
    let Ok(doc) = PdfDocument::open_with_password(data.to_vec(), "user") else {
        return;
    };
    let _ = (doc.title(), doc.headings());
    for page in 0..doc.page_count().min(3) {
        let _ = (doc.text(page), doc.links(page));
        if let Some(size) = doc.page_size(page) {
            let scale = 200. / size.width.max(size.height).max(1.);
            let _ = doc.draw(PdfPart::whole(page, size, scale));
        }
    }
}

#[test]
fn documents() {
    let lagoon = include_bytes!("../examples/pdf_view/lagoon.pdf");
    let pictures = file!("pdf/pictures.pdf");
    let samples = vec![
        file!("pdf/locked.pdf"),
        unpacked(lagoon),
        unpacked(&pictures),
        pictures,
    ];
    let openers = &[
        "[",
        "<<",
        "(",
        "1 0 obj<<",
        "/Kids[",
        "<</A ",
        "q ",
        "stream\n",
    ][..];
    let rounds = 12;
    Try {
        openers,
        rounds,
        ..PICTURE
    }
    .on("pdf", samples, draw_pdf);
}

/// One page that runs `content` with `resources`, beside the given objects.
fn small_document(objects: &[&[u8]], resources: &str, content: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    for object in objects {
        out.extend_from_slice(object);
        out.push(b'\n');
    }
    let page = format!(
        "90 0 obj<</Type/Catalog/Pages 91 0 R>>endobj\n91 0 obj<</Type/Pages/Kids[92 0 R]/Count 1>>endobj\n92 0 obj<</Type/Page/Parent 91 0 R/MediaBox[0 0 90 90]/Resources<<{resources}>>/Contents 93 0 R>>endobj\n93 0 obj<</Length {}>>stream\n{content}\nendstream\nendobj\ntrailer<</Root 90 0 R>>\n",
        content.len()
    );
    out.extend(page.bytes());
    out
}

/// Whether something is seen on the first page: damage to a sample that draws nothing finds nothing.
fn draws(data: &[u8]) -> bool {
    let doc = PdfDocument::open(data.to_vec()).unwrap();
    let whole = PdfPart::whole(0, Size::new(90., 90.), 1.);
    let picture = doc.draw(whole).unwrap();
    picture.rgba().iter().any(|v| *v != 255)
}

/// Fax, JBIG2, JPEG 2000 and the other pictures, each in a small document of its own: in a large
/// one hardly any damage reaches them.
#[test]
fn pictures_in_documents() {
    let all = file!("pdf/pictures.pdf");
    let find = |from: usize, what: &str| {
        let mut places = all[from..].windows(what.len());
        places.position(|w| w == what.as_bytes()).map(|n| n + from)
    };
    let object = |n: usize| {
        let start = find(0, &format!("\n{n} 0 obj")).unwrap() + 1;
        &all[start..find(start, "endstream").unwrap() + 16]
    };
    // The first six and the seventh, which needs the sixth, then the smaller ones of each kind.
    let samples = [1, 2, 3, 4, 5, 7, 9, 11, 12, 18, 19, 22, 24, 27].map(|n| {
        let shown = format!("/XObject<</X {n} 0 R>>");
        small_document(&[object(6), object(n)], &shown, "90 0 0 90 0 0 cm /X Do")
    });
    for (n, sample) in samples.iter().enumerate() {
        assert!(draws(sample), "picture {n}");
    }
    Try {
        rounds: 100,
        ..PICTURE
    }
    .on("pdf-pictures", samples.to_vec(), draw_pdf);
}

/// Runs of color, functions, patterns and letters that are drawings.
#[test]
fn drawings_in_documents() {
    let run = "/Function<</FunctionType 3/Domain[0 1]/Bounds[.5]/Encode[0 1 1 0]/Functions[<</FunctionType 2/Domain[0 1]/C0[1 0 0]/C1[0 1 0]/N 2>><</FunctionType 2/Domain[0 1]/C0[0 0 1]/C1[0 1 0]/N 1>>]>>";
    let resources = format!(
        "/Shading<</A<</ShadingType 2/ColorSpace/DeviceRGB/Coords[0 0 90 90]/Extend[true true]{run}>>/R<</ShadingType 3/ColorSpace/DeviceRGB/Coords[20 20 0 40 40 30]/Extend[true false]{run}>>/F<</ShadingType 1/ColorSpace/DeviceRGB/Matrix[90 0 0 90 0 0]/Function 1 0 R>>/M 2 0 R/T 5 0 R>>/Pattern<</P 3 0 R>>/Font<</L 4 0 R>>/ExtGState<</G<</ca .5/BM/Luminosity>>>>/ColorSpace<</S[/Separation/Gold/DeviceRGB 6 0 R]>>"
    );
    let content = "/A sh /R sh /F sh /M sh /T sh /G gs /Pattern cs /P scn 5 5 60 60 re f [4 2] 1 d 3 w 1 J 1 j 0 0 m 10 80 80 10 90 90 c S /S cs .4 scn BT /L 20 Tf 3 Tr 10 10 Td (aa) Tj 0 Tr [(a)-200(a)] TJ ET 9 9 30 30 re W* n 0 0 90 90 re B*";
    let objects: [&[u8]; 6] = [
        b"1 0 obj<</FunctionType 4/Domain[0 1 0 1]/Range[0 1 0 1 0 1]/Length 60>>stream\n{2 copy mul sqrt 3 1 roll dup 0.5 gt {pop 1}{2 exp} ifelse}\nendstream\nendobj",
        b"2 0 obj<</ShadingType 4/ColorSpace/DeviceRGB/BitsPerCoordinate 8/BitsPerComponent 8/BitsPerFlag 8/Decode[0 90 0 90 0 1 0 1 0 1]/Length 24>>stream\n\x00\x00\x00\xff\x00\x00\x00\xff\x00\x00\xff\x00\x00\x80\xff\x00\x00\xff\x01\xff\xff\xff\xff\x00\nendstream\nendobj",
        b"3 0 obj<</PatternType 1/PaintType 1/TilingType 1/BBox[0 0 8 8]/XStep 9/YStep 7/Matrix[1 .2 0 1 0 0]/Resources<<>>/Length 26>>stream\n1 0 0 rg 1 1 5 5 re f 0 0 m\nendstream\nendobj",
        b"4 0 obj<</Type/Font/Subtype/Type3/FontBBox[0 0 9 9]/FontMatrix[.1 0 0 .1 0 0]/FirstChar 97/LastChar 97/Widths[9]/Encoding<</Differences[97/a]>>/CharProcs<</a 7 0 R>>>>endobj\n7 0 obj<</Length 30>>stream\n9 0 0 0 9 9 d1 0 0 7 7 re f   \nendstream\nendobj",
        b"5 0 obj<</ShadingType 6/ColorSpace/DeviceGray/BitsPerCoordinate 8/BitsPerComponent 8/BitsPerFlag 8/Decode[0 90 0 90 0 1]/Length 29>>stream\n\x00\x10\x10\x10\x30\x10\x60\x10\x90\x30\x90\x60\x99\x90\x90\x90\x60\x99\x30\x90\x10\x60\x10\x30\x01\x00\x40\x80\xff\nendstream\nendobj",
        b"6 0 obj<</FunctionType 0/Domain[0 1]/Range[0 1 0 1 0 1]/Size[3]/BitsPerSample 8/Length 9>>stream\n\x00\x10\x20\x80\x90\xa0\xff\xff\x00\nendstream\nendobj",
    ];
    let sample = small_document(&objects, &resources, content);
    assert!(draws(&sample));
    let openers = &["/A sh ", "q /P gs ", "BT ", "0 0 m 9 9 l S ", "W n "][..];
    Try {
        openers,
        rounds: 30,
        ..PICTURE
    }
    .on("pdf-drawings", vec![sample], draw_pdf);
}

/// The fonts inside a document, which a stranger wrote as well.
#[test]
fn fonts() {
    let plain = unpacked(include_bytes!("../examples/pdf_view/lagoon.pdf"));
    let mut samples = vec![];
    for at in 0..plain.len().saturating_sub(12) {
        if [&b"\0\x01\0\0\0"[..], b"true\0", b"OTTO\0"]
            .iter()
            .any(|m| plain[at..].starts_with(m))
        {
            let rest = &plain[at..];
            let end = rest.windows(9).position(|w| w == b"endstream");
            samples.push(rest[..end.unwrap_or(rest.len())].to_vec());
        }
    }
    samples.retain(|data| TrueTypeFont::from_bytes(data.clone(), 0).is_some());
    assert!(!samples.is_empty(), "the document holds fonts");
    TEXT.on("fonts", samples, |data| {
        let Some(font) = TrueTypeFont::from_bytes(data.to_vec(), 0) else {
            return;
        };
        let _ = (
            font.ascent_px(14.),
            font.line_height_px(14.),
            font.x_height_px(14.),
        );
        for glyph in (0..40).chain([u16::MAX, font.glyph_index('é'), font.glyph_index('👋')]) {
            let _ = (font.advance_px(glyph, 14.), font.kerning_px(glyph, 5, 14.));
            let _ = font.rasterize(glyph, 14., 0.4);
        }
    });
}

#[test]
fn packed_data() {
    let plain: Vec<u8> = (0..3000u32).map(|i| ((i * i) >> 5) as u8 & 0x3f).collect();
    let samples = vec![
        crypto::zlib_encode(&plain),
        crypto::gzip_encode(&plain),
        crypto::deflate(&plain),
    ];
    Try { memory: 8, ..TEXT }.on("packed", samples, |data| {
        for read in [crypto::inflate, crypto::zlib_decode, crypto::gzip_decode] {
            assert!(read(data, 5000).map_or(0, |out| out.len()) <= 5000);
        }
    });
}

#[test]
fn json() {
    let samples = [
        r#"{"a":[1,-2.5e3,true,null,"x\u00e9\ud83d\ude00\n"],"b":{"c":{}}}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"open","params":{"path":"/a","deep":[[[]]]}}"#,
    ];
    let openers = &["[", "{\"a\":", "\"\\u", "[[],", "-", "9", "\"a\":", " "][..];
    Try { openers, ..TEXT }.on_text("json", &samples, |text| {
        if let Ok(value) = ipc::parse_json(text) {
            assert_eq!(
                ipc::parse_json(&ipc::to_json_string(&value)).unwrap(),
                value
            );
        }
        let _ = ipc::read_rpc_message(&mut BufReader::new(text.as_bytes()));
    });
}

/// What a peer sends, and nowhere to answer.
struct Peer<'a>(&'a [u8]);
impl Read for Peer<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        // In small pieces, as a network gives them.
        let some = into.len().min(700);
        self.0.read(&mut into[..some])
    }
}
impl Write for Peer<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn http_and_event_streams() {
    let samples = [
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\n\r\nhello",
        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n1;x=y\r\n!\r\n0\r\nA: b\r\n\r\n",
        "HTTP/1.0 200\r\n\r\nuntil the end",
        "POST /a?b=c HTTP/1.1\r\nHost: example.com\r\nContent-Length: 4\r\n\r\nbody",
        "\u{feff}id: 7\nevent: news\nretry: 50\ndata: one\ndata: two\n\n: remark\r\ndata\r\n\r\n",
    ];
    let openers = &[
        "a: b\r\n",
        "\r\n",
        "HTTP/1.1 100 Continue\r\n\r\n",
        "data: x\n",
        "1\r\na\r\n",
    ][..];
    Try { openers, ..TEXT }.on_text("http", &samples, |text| {
        let ask = ipc::HttpRequest::new(ipc::HttpMethod::Get, "/");
        let _ = ipc::http_exchange(Peer(text.as_bytes()), &ask, "example.com");
        let _ = ipc::read_http_request(&mut Peer(text.as_bytes()));
        if let Ok((_, body)) = ipc::http_request_stream(Peer(text.as_bytes()), &ask, "example.com")
        {
            let _ = rusty_gui::net::SseReader::new(body)
                .take(10_000)
                .filter(Result::is_ok)
                .count();
        }
        let _ = rusty_gui::net::SseReader::new(text.as_bytes())
            .take_while(Result::is_ok)
            .count();
    });
}

#[test]
fn web_sockets() {
    let hello = b"GET / HTTP/1.1\r\nHost: example.com\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: AAAAAAAAAAAAAAAAAAAAAA==\r\nSec-WebSocket-Version: 13\r\n\r\n";
    // A mask of zeros leaves the content readable, and damage to it does what it says.
    let frame = |first: u8, data: &[u8]| {
        let mut out = vec![first];
        match data.len() {
            n @ 0..126 => out.push(0x80 | n as u8),
            n => {
                out.push(0x80 | 126);
                out.extend((n as u16).to_be_bytes());
            }
        }
        out.extend([0; 4]);
        out.extend(data);
        out
    };
    let talk = [
        frame(0x81, "héllo".as_bytes()),
        frame(0x01, b"in "),
        frame(0x89, b"ping"),
        frame(0x80, b"parts"),
        frame(0x82, &[7; 300]),
        frame(0x88, &[3, 0xe8]),
    ];
    let read = |stream: &[u8]| {
        let mut both = hello.to_vec();
        both.extend_from_slice(stream);
        let mut socket = ipc::WsConnection::accept_if(Peer(&both), |_| true).unwrap();
        std::iter::from_fn(|| socket.recv().ok())
            .take(10_000)
            .count()
    };
    assert!(read(&talk.concat()) >= 3, "the sample is a valid talk");
    TEXT.on(
        "web-socket",
        vec![talk.concat(), frame(0x82, &[1; 200])],
        |data| {
            read(data);
            let _ = ipc::WsConnection::accept_if(Peer(data), |_| true);
        },
    );
}

#[test]
fn addresses_and_codes() {
    let samples = [
        "https://user@example.com:8443/a/../b?c=d#e",
        "http://[::1]:80/%zz",
        "unix:path=/run/bus,guid=00ff;tcp:host=localhost,port=1",
        "otpauth://totp/Acme:ada?secret=JBSWY3DPEHPK3PXP&digits=6&period=30",
        "aGVsbG8gd29ybGQ=",
        "ctrl-shift-a cmd-k alt-é",
    ];
    let openers = &["../", "%", "=", "ctrl-", "é", "a=b,", "(", "!", "a && "][..];
    Try { openers, ..TEXT }.on_text("addresses", &samples, |text| {
        if let Ok(url) = rusty_gui::net::Url::parse(text) {
            assert!(
                rusty_gui::net::Url::parse(&url.to_string()).is_ok(),
                "{url}"
            );
        }
        let base = rusty_gui::net::Url::parse("https://example.com/a/b").unwrap();
        let _ = base.join(text);
        let _ = dbus::parse_address(text);
        #[cfg(unix)]
        let _ = atspi_bus::parse_address_list(text);
        let _ = (crypto::TotpSecret::parse(text), crypto::base32_decode(text));
        let _ = (
            ipc::base64_decode(text),
            crypto::base64url_decode(text),
            crypto::hex_decode(text),
        );
        let _ = rusty_gui::diagram::scene::base64_decode(text);
        let _ = (
            rusty_gui::input::parse_keystrokes(text),
            rusty_gui::input::KeyContext::parse(text),
        );
        let _ = rusty_gui::input::ContextPredicate::parse(text);
        let _ = rusty_gui::QrCode::new(text);
        for tag in ["en-US", "de-DE", "ja-JP", text] {
            let formats = rusty_gui::locale::Formats::for_tag(tag);
            let _ = formats.parse_date(text);
        }
        let _ = rusty_gui::locale::Formats::parse_time(text);
        let _ = rusty_gui::untrusted::display_text(text);
        let _ = rusty_gui::untrusted::safe_file_name(text);
    });
}

const PROSE: [&str; 2] = [
    "# Title\n\nSome *text* with **bold _both_**, `code`, [a link](https://example.com \"t\") and ![pic](a.png).\n\n> - one\n>   1. two\n> - [x] done\n\n| a | b |\n|:-:|--:|\n| 1 | \\| |\n\n```rust\nfn main() {}\n```\n\n---\n<https://example.com> ~~gone~~ &amp; &#x41;[^1]\n\n[^1]: note\n",
    "<div style=\"color:red\"><h1>Title</h1><p>One <b>two <i>three</i></b><br>four &lt; &#128512;</p><ul><li>a<ol><li>b</ol></ul><table><tr><td>x</table><pre>  y </pre><a href='https://example.com'>z</a><!-- c --><script>if (a < b) {}</script></div>",
];
const PROSE_OPENERS: [&str; 34] = [
    "*",
    "_",
    "**a",
    "*a_",
    "`",
    "``a`",
    "[",
    "![",
    "[a](",
    "[a](b ",
    "](",
    "<",
    "<a ",
    "</",
    "<!--",
    "&",
    "&#",
    "~~",
    "> ",
    "- ",
    "  - a\n",
    "1. ",
    "|",
    "|a|\n|-|\n",
    "\\",
    "```\n",
    "$",
    "<div>",
    "<ul><li>",
    "<b>",
    "<table><tr><td>",
    "[^1]",
    "http://",
    "é*",
];

#[test]
fn markdown_and_html() {
    let (openers, rounds) = (&PROSE_OPENERS, 300);
    Try {
        openers,
        rounds,
        ..TEXT
    }
    .on_text("markdown", &PROSE, |text| {
        let _ = rusty_gui::markdown::parse(text);
        let doc = rusty_gui::richtext::markdown::parse(text);
        let html = rusty_gui::richtext::html::render(&doc);
        let _ = rusty_gui::richtext::html::parse(&html);
        let _ = rusty_gui::richtext::html::parse(text);
    });
}

#[test]
fn rich_text_in_json() {
    let sample = r#"{"type":"doc","content":[{"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"Hi","marks":[{"type":"bold"},{"type":"link","attrs":{"href":"https://example.com"}}]}]},{"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"é"}]}]}]}]}"#;
    TEXT.on_text("prosemirror", &[sample], |text| {
        if let Some(doc) = rusty_gui::richtext::prosemirror::parse_str(text) {
            let _ = rusty_gui::richtext::html::render(&doc);
        }
    });
}

#[test]
fn vector_pictures() {
    let samples = [
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><defs><linearGradient id="g"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="red"/></linearGradient><path id="p" d="M1 1L9 9"/></defs><g transform="translate(2 3) rotate(20)" fill="url(#g)" stroke="hsl(20 50% 50%)" stroke-width="2" stroke-dasharray="3 1"><path d="M2 2h5v5c1 2 3 4 5 6s2-1 3 1q1 1 2 2t4 4a3 4 10 0 1 5 5z"/><circle cx="5" cy="5" r="3"/><rect x="1" y="2" width="9" height="9" rx="2"/></g><use href="#p" x="3"/><polygon points="1,1 5,5 9,1"/><text x="2" y="9" font-size="8">Hi</text></svg>"##,
        r##"<svg viewBox="0 0 10 10"><style>.a{fill:#123}</style><symbol id="s"><use href="#t"/></symbol><symbol id="t"><use href="#s"/></symbol><use href="#s"/><ellipse class="a" cx="5" cy="5" rx="4" ry="2" opacity=".5"/></svg>"##,
    ];
    let openers = &[
        "<g>",
        "<svg>",
        "<a",
        "<!--",
        "&",
        "<use href=\"#s\"/>",
        "<path d=\"M0 0",
        "<svg><g transform=\"scale(9)\">",
    ][..];
    Try { openers, ..TEXT }.on_text("svg", &samples, |text| {
        if let Ok(picture) = SvgDocument::parse(text) {
            let mut frame = Frame::new(Size::new(40., 40.), 1.);
            picture.draw(&mut frame, Rect::new(0., 0., 40., 40.), Color::BLACK);
        }
    });
}

#[test]
fn diagrams() {
    let sample = std::fs::read_to_string("tests/fixtures/diagram_scene.excalidraw").unwrap();
    let small = r##"{"type":"excalidraw","version":2,"elements":[{"id":"a","type":"rectangle","x":10,"y":20,"width":100,"height":50,"angle":0.5,"strokeColor":"#1e1e1e","backgroundColor":"#ffc9c9","fillStyle":"hachure","strokeWidth":2,"strokeStyle":"dashed","roughness":1,"seed":7},{"id":"b","type":"arrow","x":0,"y":0,"width":50,"height":60,"points":[[0,0],[50,60]],"endArrowhead":"arrow","roundness":{"type":2}},{"id":"c","type":"text","x":5,"y":5,"width":40,"height":20,"text":"Hi","fontSize":20},{"id":"d","type":"freedraw","x":1,"y":1,"width":5,"height":5,"points":[[0,0],[3,3],[5,1]]}],"appState":{"viewBackgroundColor":"#fff"},"files":{}}"##;
    Try {
        rounds: 40,
        memory: 1500,
        ..TEXT
    }
    .on_text("diagram", &[&sample, small], |text| {
        if let Ok(scene) = Scene::parse(text) {
            let _ = export_svg(&scene, &ExportOptions::default());
            let _ = export_png(
                &scene,
                &ExportOptions {
                    scale: 1.,
                    ..Default::default()
                },
            );
        }
    });
}

#[test]
fn terminals() {
    let samples = [
        "$ ls\r\n\x1b[1;31mred\x1b[0m \x1b[38;2;1;2;3mrgb\x1b[48:5:9m\x1b[2J\x1b[3;4H\x1b[?1049h\x1b[5;10r\x1b[2L\x1b[3M\x1b[4@\x1b[5P\x1b[6X\x1bM\x1b7\x1b8\x1b[9S\x1b[8T",
        "\x1b]0;title\x07\x1b]8;id=1;https://example.com\x1b\\link\x1b]8;;\x1b\\\x1b]52;c;aGk=\x07\x1b]7;file://h/a%20b\x07\x1bP$qm\x1b\\\x1b[?2026h\x1b[c\x1b[6n\x1b[>1u\x1b[?1000h\x1b[1;5;3;9$r\x1b[8;50;100t",
        "日本語 e\u{301} 👩‍👩‍👧 \x1b(0lqk\x1b(B\x0e\x0f\t\x1b[3g\x1b[20b\x1b[5 q\x1b#8\x1b[?6h\x1b[?69h\x1b[3;7s",
    ];
    let openers = &[
        "\x1b[",
        "\x1b]",
        "\x1bP",
        "1;",
        "\x1b[1;",
        "\u{301}",
        "\t",
        "日",
        "\x1b[999999999b",
        "\x1b]8;;a\x07x",
        "\x1b[>1u",
        "\n",
        "\x1b[?1049h",
    ][..];
    let samples = samples.iter().map(|s| s.as_bytes().to_vec()).collect();
    Try { openers, ..TEXT }.on("terminal", samples, |data| {
        let mut screen = TerminalState::new(20, 6);
        for (i, part) in data.chunks(97).enumerate() {
            screen.feed_bytes(part);
            if i % 5 == 0 {
                screen.resize(1 + i * 7 % 60, 1 + i * 3 % 30);
            }
        }
        let _ = (
            screen.take_responses(),
            screen.take_events(),
            screen.all_text(),
        );
        let kept = screen.serialize();
        assert!(TerminalState::try_restore(&kept, 500).is_ok());
        for (cols, rows) in [(9, 4), (0, 0), (usize::MAX, 2)] {
            let snapshot = Snapshot {
                cols,
                rows,
                data: data.to_vec(),
            };
            let _ = TerminalState::try_restore(&snapshot, 100);
        }
    });
}

#[test]
fn source_code() {
    let sample = "fn main() { let s = \"a\\n{}\"; /* x /* y */ */ r#\"raw\"#; 'c' 0x1f }\n#include <a>\n`${a}` <b c='d'>&amp;</b> --x\n\"\"\"doc\"\"\" # y\nkey: [1, 2.5e3]\n$(echo \"$x\")\n<<EOF\n";
    let openers = &[
        "/*", "\"", "`${", "<", "{", "(", "r#", "'", "\"\"\"", "$(", "é", "<!--", "\\", "9.",
    ][..];
    const TAGS: [&str; 22] = [
        "rs", "ts", "tsx", "js", "py", "sh", "json", "toml", "yaml", "md", "html", "css", "c",
        "cpp", "go", "java", "sql", "xml", "rb", "swift", "kt", "diff",
    ];
    Try {
        openers,
        rounds: 40,
        ..TEXT
    }
    .on_text("code", &[sample], |text| {
        for tag in TAGS {
            let mut state = State::default();
            for line in text.lines() {
                let (tokens, next) = tokenize_line(Lang::from_tag(tag), state, line);
                state = next;
                for token in tokens {
                    let _ = &line[token.range.clone()];
                }
            }
            let _ =
                rusty_gui::markdown::highlight(rusty_gui::markdown::Language::from_tag(tag), text);
        }
        let mut model = code::CodeModel::new(text, Lang::from_tag("rs"));
        model.select_all();
        model.indent();
        model.newline();
    });
}

#[test]
fn patches() {
    let samples = [
        "diff --git a/x.rs b/x.rs\nindex 1..2 100644\n--- a/x.rs\n+++ b/x.rs\n@@ -1,3 +1,4 @@ fn\n a\n-b\n+c\n+d\n e\n\\ No newline at end of file\n",
        "diff --git \"a/\\303\\251\" b/y\nrename from é\nrename to y\nsimilarity index 90%\nBinary files a/z and b/z differ\n",
    ];
    let openers = &[
        "+a\n",
        "-a\n",
        "@@ -1 +1 @@\n",
        "diff --git a/a b/a\n",
        "\\",
    ][..];
    Try { openers, ..TEXT }.on_text("patches", &samples, |text| {
        for file in diff::parse_patch(text) {
            let model = diff::DiffModel::from_patch(&file);
            let _ = (model.stats(), model.max_line_number());
        }
        let half = text
            .char_indices()
            .nth(text.chars().count() / 2)
            .map_or(0, |c| c.0);
        let _ = diff::DiffModel::from_texts(&text[..half], &text[half..], Default::default());
    });
}

#[test]
fn messages_on_the_desktop_bus() {
    let mut message = dbus::Message::signal("/a/b", "a.b", "C").with_body(vec![
        dbus::Value::str("hello"),
        dbus::Value::array("u", vec![dbus::Value::U32(1), dbus::Value::U32(2)]),
    ]);
    message.serial = 1;
    let samples = vec![message.encode().unwrap()];
    TEXT.on("bus", samples, |data| {
        let _ = (dbus::Message::frame_len(data), dbus::Message::decode(data));
        #[cfg(unix)]
        {
            let _ = atspi_bus::Message::frame_len(data);
            let _ = atspi_bus::Message::decode(data);
            let _ = atspi_bus::parse_signature(&String::from_utf8_lossy(data));
        }
        let _ = rusty_gui::civil::TimeZone::parse_tzif(data);
    });
}
