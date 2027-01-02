//! Reading PDF documents: what a page looks like, what it says and where it leads.
use rusty_gui::{Point, Size, image::ImageData, pdf::*};

const SAMPLE: &[u8] = include_bytes!("../examples/pdf_view/lagoon.pdf");
const PICTURES: &[u8] = include_bytes!("fixtures/pdf/pictures.pdf");
const LOCKED: &[u8] = include_bytes!("fixtures/pdf/locked.pdf");

fn open(bytes: &[u8]) -> PdfDocument {
    PdfDocument::open(bytes.to_vec()).expect("a good document")
}
/// A document of one page, 200 points wide and 100 high.
fn page(content: &str, resources: &str, more: &str) -> Vec<u8> {
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_owned(),
        format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Resources<<{resources}>>/Contents 4 0 R{more}>>"
        ),
        format!("<</Length {}>>stream\n{content}\nendstream", content.len()),
    ];
    let mut out = String::from("%PDF-1.7\n");
    let mut places = vec![];
    for (n, object) in objects.iter().enumerate() {
        places.push(out.len());
        out += &format!("{} 0 obj\n{object}\nendobj\n", n + 1);
    }
    let table = out.len();
    out += "xref\n0 5\n0000000000 65535 f \n";
    for place in places {
        out += &format!("{place:010} 00000 n \n");
    }
    out += &format!("trailer\n<</Size 5/Root 1 0 R>>\nstartxref\n{table}\n%%EOF");
    out.into_bytes()
}
fn draw(doc: &PdfDocument, page: usize, scale: f32) -> ImageData {
    let size = doc.page_size(page).expect("a page");
    doc.draw(PdfPart::whole(page, size, scale))
        .expect("a picture")
}
fn at(picture: &ImageData, x: u32, y: u32) -> [u8; 3] {
    let n = ((y * picture.width() + x) * 4) as usize;
    let p = &picture.rgba()[n..n + 3];
    [p[0], p[1], p[2]]
}
/// Mean difference of two areas of a picture, 0 to 255.
fn apart(p: &ImageData, a: (u32, u32), b: (u32, u32), gray: bool) -> f32 {
    let see = |(x, y): (u32, u32)| {
        let [r, g, b] = at(p, x, y).map(f32::from);
        if gray {
            [0.299 * r + 0.587 * g + 0.114 * b; 3]
        } else {
            [r, g, b]
        }
    };
    let mut sum = 0.;
    // Without the edges, where the ground of the page shines through.
    for y in 3..68 {
        for x in 3..88 {
            let (one, two) = (see((a.0 + x, a.1 + y)), see((b.0 + x, b.1 + y)));
            sum += one.iter().zip(two).map(|(a, b)| (a - b).abs()).sum::<f32>() / 3.;
        }
    }
    sum / (65. * 85.)
}

#[test]
fn shapes_are_where_the_document_puts_them_and_a_turned_page_is_turned() {
    let red = "1 0 0 rg 0 80 40 20 re f";
    let doc = open(&page(red, "", ""));
    assert_eq!(doc.page_size(0), Some(Size::new(200., 100.)));
    let p = draw(&doc, 0, 1.);
    assert_eq!((p.width(), p.height()), (200, 100));
    assert_eq!(at(&p, 10, 10), [255, 0, 0], "the top left corner");
    assert_eq!(at(&p, 50, 10), [255; 3]);
    assert_eq!(at(&p, 10, 30), [255; 3]);

    let doc = open(&page(red, "", "/Rotate 90"));
    assert_eq!(doc.page_size(0), Some(Size::new(100., 200.)));
    let p = draw(&doc, 0, 1.);
    assert_eq!(at(&p, 90, 10), [255, 0, 0], "clockwise it is top right");
    assert_eq!(at(&p, 10, 10), [255; 3]);
}

#[test]
fn a_part_of_a_page_is_the_same_as_in_the_whole() {
    let doc = open(SAMPLE);
    let whole = draw(&doc, 2, 2.);
    let part = PdfPart {
        x: 150,
        y: 180,
        width: 300,
        height: 200,
        ..PdfPart::whole(2, doc.page_size(2).unwrap(), 2.)
    };
    let part = doc.draw(part).unwrap();
    let mut worst = 0;
    for y in 0..200 {
        for x in 0..300 {
            let (a, b) = (at(&part, x, y), at(&whole, x + 150, y + 180));
            worst = a
                .iter()
                .zip(b)
                .map(|(a, b)| a.abs_diff(b))
                .max()
                .unwrap()
                .max(worst);
        }
    }
    assert!(worst <= 2, "{worst}");
}

#[test]
fn colors_layers_and_clips_are_mixed_as_the_format_says() {
    let state = "/ExtGState<</H<</ca 0.5>>/M<</BM/Multiply>>>>";
    let doc = open(&page(
        "/H gs 0 0 1 rg 0 0 50 100 re f \
         /M gs 1 1 0 rg 50 0 50 100 re f 0 1 1 rg 50 0 50 100 re f \
         q 100 0 50 50 re W n 0 g 100 0 100 100 re f Q",
        state,
        "",
    ));
    let p = draw(&doc, 0, 1.);
    let half = at(&p, 25, 50);
    assert!(half[0].abs_diff(128) < 2 && half[2] == 255, "{half:?}");
    let mixed = at(&p, 75, 50);
    assert!(
        mixed[1] > 250 && mixed[0] < 200 && mixed[2] < 200,
        "{mixed:?}"
    );
    assert!(at(&p, 125, 75)[0] < 140, "inside the clip");
    assert_eq!(at(&p, 125, 25), [255; 3], "above the clip");
    assert_eq!(at(&p, 175, 75), [255; 3], "beside the clip");
}

#[test]
fn every_picture_format_shows_the_same_picture() {
    let doc = open(PICTURES);
    let p = draw(&doc, 0, 1.);
    let cell = |n: u32| (5 + n % 6 * 98, 8 + n / 6 * 80);
    // name, cell, the cell it is held against, whether only its light counts, and what may differ.
    let table = [
        ("Fax, group 3", 1, 0, false, 0.),
        ("Fax, group 3 in two directions", 2, 0, false, 0.),
        ("JBIG2", 3, 0, false, 0.),
        ("JBIG2 with repeated lines", 4, 0, false, 0.),
        ("JBIG2 with symbols", 5, 0, false, 6.),
        ("JPEG 2000 without loss", 6, 18, false, 0.6),
        ("JPEG 2000 with loss", 7, 18, false, 9.),
        ("JPEG 2000 in tiles", 8, 18, false, 9.),
        ("JPEG 2000 in gray", 9, 18, true, 9.),
        ("JPEG 2000 in steps", 11, 18, false, 9.),
        ("JPEG 2000 with 16 bits", 12, 18, false, 9.),
        ("JPEG", 13, 18, false, 9.),
        ("JPEG in steps", 14, 18, false, 9.),
        ("JPEG for print", 15, 18, false, 25.),
        ("JPEG in gray", 16, 18, true, 9.),
        ("JPEG with restarts", 17, 18, false, 9.),
        ("16 bits", 19, 18, false, 1.),
        ("Gray in 4 bits", 21, 18, true, 9.),
        ("A palette", 22, 18, false, 12.),
        ("LZW", 24, 18, false, 1.),
    ];
    let mut wrong = vec![];
    for (name, n, held, gray, most) in table {
        let far = apart(&p, cell(n), cell(held), gray);
        if far > most {
            wrong.push(format!("{name}: {far}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(
        apart(&p, cell(0), cell(18), false) > 20.,
        "the pictures are not empty"
    );
}

#[test]
fn letters_are_read_in_order_and_found_without_regard_to_case() {
    let doc = open(SAMPLE);
    assert_eq!(doc.title().as_deref(), Some("A Day at the Lagoon"));
    assert_eq!(doc.page_count(), 6);
    let text = doc.text(2).unwrap();
    let start = "Two tides a day\nTwice a day the sea fills the lagoon";
    assert!(text.text().starts_with(start), "{}", text.text());
    let found = text.find("HIGH TIDE");
    assert_eq!(found.len(), 2, "{found:?}");
    let places = text.rects(found[0].clone());
    assert_eq!(places.len(), 1);
    // What is under the place is what was looked for, and a point in it leads back to the letter.
    assert_eq!(text.under(places[0]).to_lowercase(), "high tide");
    let first = Point::new(places[0].x + 2., places[0].center().y);
    assert_eq!(text.at(first).unwrap().range.start, found[0].start);
    let word = text.word(found[0].start);
    assert_eq!(text.slice(word), "high");
    // A search goes over the end of a line.
    assert_eq!(text.find("the reef lies three").len(), 1);
    assert!(text.find("whale").is_empty());
}

#[test]
fn links_and_headings_lead_to_their_pages() {
    let doc = open(SAMPLE);
    let text = doc.text(1).unwrap();
    let links = doc.links(1);
    let said: Vec<_> = links
        .iter()
        .map(|l| (text.under(l.rect), l.target.clone()))
        .collect();
    assert_eq!(said.len(), 4);
    for (n, (words, target)) in said.iter().enumerate() {
        assert!(words.starts_with(&(n + 1).to_string()), "{words}");
        assert!(
            matches!(target, PdfTarget::Page { page, .. } if *page == n + 2),
            "{target:?}"
        );
    }
    let out: Vec<_> = doc.links(5).into_iter().map(|l| l.target).collect();
    assert!(
        out.contains(&PdfTarget::Address("https://aotricx.dev/rusty-gui".into())),
        "{out:?}"
    );
    let headings = doc.headings();
    let titles: Vec<_> = headings.iter().map(|h| h.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Contents",
            "Two tides a day",
            "How far the light reaches",
            "Who lives here",
            "Notes"
        ]
    );
    assert!(matches!(
        headings[3].target,
        Some(PdfTarget::Page { page: 4, .. })
    ));
}

#[test]
fn a_document_with_a_password_opens_with_either_and_no_other() {
    assert_eq!(
        PdfDocument::open(LOCKED.to_vec()).unwrap_err(),
        PdfError::Password
    );
    let wrong = PdfDocument::open_with_password(LOCKED.to_vec(), "User");
    assert_eq!(wrong.unwrap_err(), PdfError::Password);
    for password in ["user", "owner"] {
        let doc = PdfDocument::open_with_password(LOCKED.to_vec(), password).unwrap();
        assert!(!doc.text(0).unwrap().text().is_empty());
    }
}

#[test]
fn a_document_with_a_lost_or_wrong_table_still_opens() {
    let good = page(
        "BT /F 20 Tf 10 40 Td (Still here) Tj ET",
        "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>",
        "",
    );
    let table = good.windows(4).position(|w| w == b"xref").unwrap();
    // Cut off, as after a download that stopped, and with bytes in front, as mail programs leave.
    let cut = good[..table].to_vec();
    let mut moved = b"Received: by example.com\r\n".to_vec();
    moved.extend(&good);
    for bytes in [good, cut, moved] {
        assert_eq!(open(&bytes).text(0).unwrap().text(), "Still here");
    }
    assert_eq!(
        PdfDocument::open(b"<html>Not found</html>".to_vec()).unwrap_err(),
        PdfError::Broken
    );
    assert_eq!(PdfDocument::open(vec![]).unwrap_err(), PdfError::Broken);
}

/// A stranger can write the file. None of these may stop the program or keep it busy.
#[test]
fn a_document_that_means_harm_ends_soon() {
    let itself = "/XObject<</X<</Type/XObject>>>>";
    let deep = "q ".repeat(200_000);
    let huge = "1 0 0 rg -1e30 -1e30 1e38 1e38 re f 1e30 w 0 0 m 1e30 1e30 l S [1e-9] 0 d 1 w 0 50 m 1e9 50 l S";
    for (content, resources) in [("/X Do", itself), (&*deep, ""), (huge, "")] {
        draw(&open(&page(content, resources, "")), 0, 1.);
    }
    // Pages that contain themselves.
    let ring = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[2 0 R 2 0 R]/Count 99999999>>endobj\ntrailer<</Root 1 0 R>>";
    if let Ok(doc) = PdfDocument::open(ring.to_vec()) {
        assert_eq!(doc.page_count(), 0);
    }
    // More pixels than a picture may have.
    let doc = open(SAMPLE);
    let part = PdfPart {
        width: u32::MAX,
        height: u32::MAX,
        ..PdfPart::whole(0, Size::new(9., 9.), 1.)
    };
    assert!(doc.draw(part).is_none());
    assert!(
        doc.draw(PdfPart::whole(99, Size::new(9., 9.), 1.))
            .is_none()
    );
}

/// A fax has lines of its own width, and only that one was held to the limit: the program ended.
#[test]
fn a_fax_that_claims_to_be_endlessly_wide_is_left_out() {
    for width in ["9223372036854775807", "1281120854910"] {
        let fax = format!(
            "BI /W {width} /H 1 /IM true /F /CCF /DP <</Columns 8/K -1>> ID \x01 EI 1 0 0 rg 0 0 9 9 re f"
        );
        let picture = draw(&open(&page(&fax, "", "")), 0, 1.);
        let bottom = picture.height() - 2;
        assert_eq!(at(&picture, 2, bottom), [255, 0, 0], "the rest is drawn");
    }
}

/// Both once added dashes for ever, until the memory was full.
#[test]
fn dashes_far_from_the_page_come_to_an_end() {
    let map = "1 0 0 1 -1e7 0 cm [.1] 0 d 10000010 50 m 10000090 50 l S";
    let nowhere = format!("[4 2] 1 d 0 0 m 10 80 80 10 90 9{} c S", "9".repeat(320));
    for content in [map, &nowhere] {
        let content = format!("q {content} Q 1 0 0 rg 0 0 9 9 re f");
        let picture = draw(&open(&page(&content, "", "")), 0, 1.);
        let bottom = picture.height() - 2;
        assert_eq!(at(&picture, 2, bottom), [255, 0, 0], "the rest is drawn");
    }
}

/// A letter that draws itself four times made each page take four thousand times as long.
#[test]
fn a_letter_that_draws_itself_ends_soon() {
    let mut document = page(
        "BT /L 20 Tf 10 10 Td (a) Tj ET 1 0 0 rg 0 0 9 9 re f",
        "/Font<</L 8 0 R>>/Shading<</S<</ShadingType 2/ColorSpace/DeviceGray/Coords[0 0 1 1]/Extend[true true]/Function<</FunctionType 2/Domain[0 1]/N 1>>>>>>",
        "",
    );
    let letter = "9 0 d0 /S sh /S sh BT /L 1 Tf (aaaaaaaa) Tj ET";
    let font = format!(
        "\n8 0 obj<</Type/Font/Subtype/Type3/FontBBox[0 0 9 9]/FontMatrix[.1 0 0 .1 0 0]/FirstChar 97/LastChar 97/Widths[9]/Encoding<</Differences[97/a]>>/CharProcs<</a 9 0 R>>>>endobj\n9 0 obj<</Length {}>>stream\n{letter}\nendstream\nendobj\n",
        letter.len()
    );
    // Without a table every object is looked for.
    let table = document.windows(4).position(|w| w == b"xref").unwrap();
    document.splice(table.., font.into_bytes());
    document.extend(b"trailer<</Root 1 0 R>>");
    let picture = draw(&open(&document), 0, 1.);
    let bottom = picture.height() - 2;
    assert_eq!(at(&picture, 2, bottom), [255, 0, 0], "the rest is drawn");
}

#[test]
fn notes_follow_the_quote_and_its_neighbors_or_report_uncertainty() {
    let page = |s: &str| PdfText::new(s.into(), vec![]);
    let original = page("Résumé: calm sea at dawn. Rough sea at dusk.");
    let range = original.find("sea at")[1].clone();
    let quote = PdfQuote::capture(7, &original, range.clone()).unwrap();
    assert_eq!(quote.page, 7);
    assert_eq!(quote.resolve(&original), QuoteMatch::Found(range));
    let edited = page("New paragraph. Calm sea at dawn. Rough sea　 \nat dusk.");
    let QuoteMatch::Found(found) = quote.resolve(&edited) else {
        panic!()
    };
    assert_eq!(edited.slice(found.clone()), "sea　 \nat");
    assert_eq!(found.start, edited.text().rfind("sea").unwrap());
    assert_eq!(quote.resolve(&page("No waves")), QuoteMatch::Orphan);
    let short = PdfQuote::capture(0, &page("sea"), 0..3).unwrap();
    assert_eq!(short.resolve(&page("a sea, a sea")), QuoteMatch::Ambiguous);
    assert!(PdfQuote::capture(0, &original, 2..3).is_none());
    assert!(PdfQuote::capture(0, &original, 0..0).is_none());
    let long = page(&"a".repeat(100_000));
    let quote = PdfQuote::capture(0, &long, 50_000..50_010).unwrap();
    assert!(quote.before.len() + quote.after.len() <= 128);
    assert_eq!(quote.resolve(&long), QuoteMatch::Found(50_000..50_010));
}

#[test]
fn search_maps_case_spaces_ligatures_and_line_breaks_back_to_paper() {
    let doc = open(&page(
        r"BT /F 12 Tf 10 80 Td (A \256ne sea-) Tj 0 -20 Td (shore sea-shore) Tj ET",
        "/Font<</F<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>",
        "",
    ));
    let text = doc.text(0).unwrap();
    let mut options = SearchOptions::default();
    assert_eq!(text.find("a fine"), text.find_with("A 　 FINE", options));
    assert_eq!(text.find("a fine").len(), 1, "{}", text.text());
    assert!(text.find_with("seashore", options).is_empty());
    options.join_hyphens = true;
    let found = text.find_with("FINE seashore", options);
    assert_eq!(found.len(), 1);
    assert_eq!(text.slice(found[0].clone()), "fine sea-\nshore");
    assert_eq!(text.rects(found[0].clone()).len(), 2);
    assert_eq!(text.find_with("sea-shore", options).len(), 1);
    options.case_sensitive = true;
    assert!(text.find_with("FINE", options).is_empty());
    assert_eq!(text.find_with("fine", options).len(), 1);
    assert!(text.find_with(" \n　", options).is_empty());
    let upper = PdfText::new("İ ÉCOLE".into(), vec![]);
    assert_eq!(upper.find("école")[0], 3..9);
}

#[test]
fn the_reader_reports_limits_and_a_new_document_still_works() {
    let data = page("q Q q Q", "", "");
    for limits in [
        PdfLimits {
            input_bytes: 8,
            ..Default::default()
        },
        PdfLimits {
            nesting: 1,
            ..Default::default()
        },
        PdfLimits {
            time: std::time::Duration::ZERO,
            ..Default::default()
        },
    ] {
        assert!(matches!(
            PdfDocument::open_with_limits(data.clone(), "", limits),
            Err(PdfError::TooLarge)
        ));
    }
    let doc = PdfDocument::open_with_limits(
        data,
        "",
        PdfLimits {
            operators: 2,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(doc.text(0).is_none());
    assert_eq!(doc.error(), Some(PdfError::TooLarge));
    assert!(open(SAMPLE).text(0).is_some());
}

#[test]
fn repeated_content_spends_one_allowance_even_across_clones() {
    let bytes = page(&" ".repeat(256), "", "");
    let doc = PdfDocument::open_with_limits(
        bytes,
        "",
        PdfLimits {
            page_bytes: 400,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(doc.clone().text(0).is_some());
    assert!(doc.text(0).is_none());
    assert_eq!(doc.error(), Some(PdfError::TooLarge));
}

#[test]
fn compressed_content_stops_at_the_stream_limit() {
    // One run of 128 spaces and an end marker, in a run-length encoded stream.
    let mut bytes = page("xxx", "", "");
    let at = bytes.windows(3).position(|w| w == b"xxx").unwrap();
    bytes[at..at + 3].copy_from_slice(&[129, 32, 128]);
    let pos = bytes.windows(7).position(|w| w == b"/Length").unwrap();
    bytes.splice(pos..pos, b"/Filter/RunLengthDecode".iter().copied());
    for stream_bytes in [127, 128] {
        let doc = PdfDocument::open_with_limits(
            bytes.clone(),
            "",
            PdfLimits {
                stream_bytes,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(doc.text(0).is_some(), stream_bytes == 128);
    }
}
