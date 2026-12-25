//! Hebrew, Arabic, Persian and Urdu in the ordinary widgets, mixed with Latin and numbers.
use super::sheet::Sample;
use rusty_gui::{
    CodeEditor, Conversation, DiffView, MarkdownView, Message, RichText, Terminal, TextSpan,
    diff::{DiffLayout, DiffModel, DiffOptions},
    prelude::*,
    syntax::Lang,
    widgets::rich_editor::RichTextEditor,
};

/// Hebrew: a greeting, a line with Latin words, brackets and numbers, and one with vowel points.
pub const HEBREW: &str = "שלום עולם! הטקסט הזה נכתב מימין לשמאל, והוא עובר לשורה הבאה כשאין יותר מקום.\n\
    התקנתי את Rusty GUI 2.0 על 3 מחשבים (כולל Linux) ב־25 בדצמבר 2026.\n\
    הַיֶּלֶד קוֹרֵא סֵפֶר טוֹב.";
/// Arabic: joined letters, both kinds of digits and a line with vowel marks.
pub const ARABIC: &str = "مرحبا بالعالم! هذا النص مكتوب من اليمين إلى اليسار، والحروف متصلة كما يجب.\n\
    تعمل النسخة 2.0 من Rusty GUI على ٣ أنظمة (macOS وLinux وWindows).\n\
    يَكْتُبُ مُحَمَّدٌ رِسَالَةً بِخَطٍّ جَمِيلٍ.";
/// Persian with a joining break inside words, and Urdu.
pub const PERSIAN: &str = "می‌خواهم این کتاب را بخوانم؛ قیمت آن ۱۲۵٬۰۰۰ تومان است.\n\
    یہ اردو کا ایک جملہ ہے، اور اس میں English بھی ہے۔";
/// English with words of the others in it.
pub const ENGLISH: &str = "She wrote \"שלום, מה שלומך?\" and he answered \"مرحبا، أنا بخير\" within 5 minutes (at 10:30).";

/// Widgets below each other, as wide as there is room: one with a height scrolls inside it.
fn pile<const N: usize>(widgets: [(Box<dyn Widget>, Option<f32>); N]) -> Box<dyn Widget> {
    let mut column = Column::new().with_gap(16.);
    for (widget, height) in widgets {
        let height = height.map_or(Length::Shrink, Length::Fixed);
        column = column.push_sized(Sample(widget), Sizing::new(Length::Fill, height));
    }
    Box::new(column)
}

/// Paragraphs that each begin on the side of their own language.
pub fn sentences() -> Box<dyn Widget> {
    let titled = |title: &str, text: &str| {
        RichText::new([
            TextSpan::new(format!("{title}\n")).weight(FontWeight::Bold),
            TextSpan::new(text),
        ])
    };
    pile([
        (Box::new(titled("עברית", HEBREW)), None),
        (Box::new(titled("العربية", ARABIC)), None),
        (Box::new(titled("فارسی / اردو", PERSIAN)), None),
        (
            Box::new(RichText::new([
                TextSpan::new(ENGLISH),
                TextSpan::new(" A "),
                TextSpan::new("קישור עם English").link(1),
                TextSpan::new(" stays one link."),
            ])),
            None,
        ),
    ])
}

/// Fields that turn round as soon as the first letter is written.
pub fn fields() -> Box<dyn Widget> {
    let mut letter = TextEditor::new().with_label("Letter");
    letter.set_value(format!("{HEBREW}\n\n{ARABIC}"));
    let name = TextBox::new()
        .with_label("Name")
        .with_value("עדה לאבלייס (Ada)");
    let city = TextBox::new()
        .with_label("City")
        .with_placeholder("اكتب اسم المدينة");
    pile([
        (Box::new(name), None),
        (Box::new(city), None),
        (Box::new(letter), Some(320.)),
    ])
}

/// Headings, a list, a quote and a table from the right.
pub fn markdown() -> Box<dyn Widget> {
    pile([
        (
            Box::new(MarkdownView::new(
                "## רשימת קניות\n\nצריך לקנות **לחם טרי**, `cargo` ו*חלב* עד 17:00.\n\n\
                 1. לחם\n2. חלב 3%\n   - [x] אורגני\n   - [ ] רגיל\n\n\
                 > ציטוט קצר עם English באמצע.\n\n\
                 | פריט | מחיר | Notes |\n| --- | ---: | --- |\n\
                 | לחם | 12.50 | fresh |\n| חלב | 7 | 1 liter |",
            )),
            Some(390.),
        ),
        (
            Box::new(MarkdownView::new(
                "## ملاحظات\n\nهذه **فقرة مهمة** تحتوي على `code` وعلى \
                 [رابط مفيد](https://example.com).\n\n- العنصر الأول\n- العنصر الثاني (Rust)",
            )),
            Some(200.),
        ),
    ])
}

/// The same marks while they are written.
pub fn document() -> Box<dyn Widget> {
    let editor = RichTextEditor::new().with_markdown(
        "# כותרת\n\nפסקה עם **הדגשה** ו־English.\n\n- פריט ראשון\n- פריט שני\n\n> ציטוט\n\n\
         A paragraph in English with מילה אחת.\n\n1. البند الأول\n2. البند الثاني",
    );
    pile([(Box::new(editor), Some(340.))])
}

/// What a person and a model wrote.
pub fn chat() -> Box<dyn Widget> {
    let mut chat = Conversation::new();
    chat.push(Message::user("אפשר להסביר לי מה זה Unicode, ב־2 משפטים?"));
    chat.push(Message::assistant(
        "התקן **Unicode** נותן מספר לכל אות.\n\n\
         לכן אפשר לכתוב עברית, العربية ו־English באותו משפט.",
    ));
    chat.push(Message::user("شكرا جزيلا!"));
    pile([(Box::new(chat), Some(300.))])
}

/// Code always begins on the left, with the words inside it in their own order.
pub fn code() -> Box<dyn Widget> {
    let old = "let title = \"שלום\";\nprintln!(\"{title} 1\");\n";
    let new = "let title = \"שלום עולם\"; // כותרת\nprintln!(\"{title} 2\");\n// مرحبا بالعالم\n";
    let diff = DiffView::new(DiffModel::from_texts(old, new, DiffOptions::default()))
        .with_language(Lang::Rust)
        .with_layout(DiffLayout::Unified);
    pile([
        (Box::new(CodeEditor::new(new, Lang::Rust)), Some(120.)),
        (Box::new(diff), Some(170.)),
    ])
}

/// Output of programs, which know nothing about directions.
pub fn terminal() -> Box<dyn Widget> {
    let mut terminal = Terminal::new();
    terminal.feed_bytes(
        "$ cat hello.txt\r\nשלום עולם 123 (ok)\r\nمرحبا بالعالم\r\n\
         \x1b[32m+ name = \x1b[33m\"דנה\"\x1b[0m; // done\r\n$ "
            .as_bytes(),
    );
    pile([(Box::new(terminal), Some(140.))])
}

/// Every sample by the name the example takes.
#[allow(clippy::type_complexity)]
pub const SAMPLES: [(&str, fn() -> Box<dyn Widget>); 7] = [
    ("sentences", sentences),
    ("fields", fields),
    ("markdown", markdown),
    ("document", document),
    ("chat", chat),
    ("code", code),
    ("terminal", terminal),
];
