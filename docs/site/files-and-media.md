# Files, media and documents

Choose a file, read it in parts, play it, show it as a document and save a result. The same Rust runs on macOS, Windows, Linux, iOS, Android and in a browser.

```demo
route: media
title: Files, media and documents
size: l
caption: Running here, in your browser. Choose a film, a sound or a PDF of your own. It stays on your computer.
```

## Play video and sound

`MediaPlayer` has the picture, a time line, volume, speed and, when the app wants it, a button for full screen. The decoders are those of the system or the browser. The picture is part of the widget, so a menu or a dialog lies over it as over any other.

```rust
use rusty_gui::{MediaPlayer, files::PickedFile, media::Player};

fn film(file: &PickedFile) -> MediaPlayer {
    MediaPlayer::open(file.name(), file).with_full_screen()
}
fn broadcast() -> MediaPlayer {
    MediaPlayer::new("Reef radio", Player::open_address("https://media.example.com/reef.mp3")).sound_only()
}
```

Space or K plays and pauses, the arrows move by five seconds and change the volume, and M mutes. `take_event()` tells you when the person asks for full screen; the window or the page then does it, and `set_full_screen` tells the player. `set_speed(1.5)` starts it the way somebody likes it, and `speed()` is what to remember. A browser starts a film by itself only when it is silent: `set_muted(true)`, then `play()`.

| System | Plays |
| --- | --- |
| macOS | What AVFoundation plays, and MKV, WebM, AVI and FLV files after the library rewrapped them. VP8, and AV1 where the processor has no decoder, are coded again first, and the player says how far that is |
| Windows | What Media Foundation plays, with the codecs of the Store that are installed |
| Linux | What GStreamer plays. Without it the player says what to install |
| Browser | What the browser plays. MP4 with H.264 and AAC, and WebM with VP9 and Opus, work nearly everywhere |
| iOS | What AVFoundation plays, and the same rewrapped files as on macOS. AV1 needs an A17 Pro or later |
| Android | What MediaPlayer plays: MP4, WebM, MKV and more |

On a phone the player plays on while the screen is off, with the title and buttons on the lock screen. It stops for a call and goes on after it, and stops when headphones are pulled out. A tap on full screen turns a wide film on its side.

A player of your own, for example for frames that come from another computer, implements `media::Playback`: it takes commands and gives a status and the current picture.

## Show a PDF

`PdfView` reads the file in Rust, in a browser as well, and draws only the pages on the screen.

```rust
use rusty_gui::{PdfView, PdfViewEvent, files::PickedFile, untrusted::is_safe_web_link};

fn show(file: &PickedFile) -> PdfView {
    PdfView::open(file)
}
fn after_each_event(view: &mut PdfView) {
    while let Some(event) = view.take_event() {
        match event {
            // Somebody else wrote the address. Look at it before you open it.
            PdfViewEvent::Address(to) if is_safe_web_link(&to) => println!("open {to}"),
            PdfViewEvent::Failed(why) => println!("{why}"),
            _ => {}
        }
    }
}
```

`go_to(page, None)` opens a page, the first one is 0, `headings()` is the table of contents, and `set_zoom(PdfZoom::Width)` fits it.

| Keys | |
| --- | --- |
| Arrows, Space, Page Up and Down, Home, End | Move |
| `+` `-` `0` `9` | Larger, smaller, fit the width, fit the page |
| R | Turn the pages |
| Tab, Enter | Go through the links and follow one |
| Command or Ctrl with F, G, A, C | Search, next place, select all, copy |

After layout, use `visible_pages()` and `page_rect(page, rect)` to place an annotation. The result is clipped to the visible sheet. `reading_position()` gives the page and original point a third down the view. `fit_scale()` gives its effective zoom, with 1 at actual size. Both return `None` until a page is available. `selection_ranges()` returns page numbers, UTF-8 byte ranges and unrotated line boxes for loaded pages. Wait until `is_selecting()` is false before showing selection actions.

`PdfView::set_marks` accepts `PdfMark::new(key, page, lines, label)` with optional `with_author` and `with_tone`. Pass the lines from a selection or `PdfText::rects`. Replacing the notes retires the old pins, so a delayed press cannot open a different note. Only the pin takes a press, so highlighted text remains selectable. A numbered pin opens an inline choice. Use Next note to cycle, then press the bubble to choose. `take_mark_action()` returns the key and pin rectangle. Use `mark_anchor(key)` after each layout to move or hide your editor.

To reopen a note after edits, keep `pdf::PdfQuote::capture(page, &text, range)` alongside the document identifier. `resolve(&updated_text)` compares the quote and both neighbors. Only `QuoteMatch::Found(range)` identifies a passage. Ask the reader to place `Ambiguous` and `Orphan` notes. Page choice and storage belong to the app.

`PdfText::find_with(query, pdf::SearchOptions { case_sensitive: true, join_hyphens: true })` can join a word across a line break. Inline hyphens remain significant. The default matches `find`. Use `text.rects(range)` for all lines of a match.

For a custom find bar call `view.search_session_mut().start(query, options)` and pass its token to `supply(token, page, Some(&text))` or `supply(token, page, None)` after a failed read. Count distinct replies with `progress()`, compare with `view.page_count()`, and redraw on delivery. The view paints the results and handles F3 or Enter on the pages, with Shift to reverse. A button can call `view.step_search(back)`. `cancel()` rejects late replies. This path sends no search request to the source.

Custom `PdfSource` implementations can deliver a `pdf::PageIssue` from `take_page_issue()` without blocking. Use `PageOperation::Draw(part)`, `Read` or `Search(query)` for a known failure. Continue delivering other pages and finish a partial search with `PdfNews::Searched`. Existing sources inherit an empty channel.

`PdfView::page_issues()` lists the failed operations in page order. Refresh a host notice when `take_issue_change()` is true. The page itself offers Retry, also available through `retry_page(page)`. A failed search retries through `Read(page)` and local matching, preserving the other results. Try `pdf_view --retry` and `pdf_view --page 3 --notes` in snapshot mode.

Without a view, `pdf::PdfDocument` gives you pages as pictures and text:

```rust,no_run
use rusty_gui::pdf::{PdfDocument, PdfPart};

fn first_page(bytes: Vec<u8>) -> Option<(rusty_gui::image::ImageData, String)> {
    let document = PdfDocument::open(bytes).ok()?;
    let part = PdfPart::whole(0, document.page_size(0)?, 2.0);
    Some((document.draw(part)?, document.text(0)?.text().to_owned()))
}
```

### Reading limits

The default reader accepts an input of up to 64 MiB, with 192 MiB of estimated decoding work across the file, 64 MiB per page and 24 MiB per expanded stream. A drawing can contain up to 16,777,216 pixels. Lists, dictionaries and page branches have at most 64 levels. A page job can interpret up to a million operators. Opening and each page job have a two-second cooperative deadline. Time between drawing turns does not count.

The byte allowances count repeated reads and are shared by clones. They cover parsing, stream expansion and image work. They estimate costs and do not measure the whole heap. The reader checks time as it works and can finish an individual decoding operation after the deadline. For a strict response deadline, run the reader in a separate worker that the host can stop.

To change the defaults use `PdfDocument::open_with_limits(bytes, password, limits)`, `PdfReader::open_with_limits(&file, limits)` or `PdfReader::from_bytes_with_limits(bytes, limits)`. For instance, use `pdf::PdfLimits { input_bytes: 8 << 20, ..Default::default() }` for small attachments. Keep the format and stack safety limits in mind when raising allowances.

Opening can return `PdfError::TooLarge`. If reading reaches a limit later, `draw` and `text` return `None` and `document.error()` reports `Some(PdfError::TooLarge)`. The reader sends `PdfNews::Failed` and stops pending work. Open a new document to start with fresh allowances.

When the document lies on another computer, implement `PdfSource`: it gets questions such as "draw this part" or "find this" and answers when it can.

Documents encrypted for a certificate instead of a password do not open. Chinese, Japanese and Korean text whose font is not in the file is only found when the document uses Unicode names for it. Form fields without a picture of their own stay empty.

## Show a folder

`FileBrowser` has a folder tree, a grid and a list, a search, and a preview of pictures, text and code. It never touches a disk by itself: it asks, and you answer when you can.

```demo
route: browser
title: A folder
size: l
caption: Running here, in your browser. Open a file, or type the beginning of its name
```

```rust
use rusty_gui::{BrowserEntry, BrowserRequest, FileBrowser, FileContent};

fn after_each_event(browser: &mut FileBrowser) {
    while let Some(request) = browser.take_request() {
        match request {
            BrowserRequest::Folder(path) => browser.supply_folder(&path, vec![
                BrowserEntry::lazy_folder("Photos"),
                BrowserEntry::lazy_file("Notes.txt", "2 KB").with_modified("Today"),
            ]),
            BrowserRequest::Preview(path) => {
                browser.supply_preview(&path, FileContent::Text("Bring the tent.".into()));
            }
        }
    }
}

let mut browser = FileBrowser::lazy("Home");
after_each_event(&mut browser);
assert_eq!(browser.visible_count(), 2);
```

- **Answer later** from another thread or a server just as well. `fail_folder` and `fail_preview` say why something did not come.
- **Order.** Folders come first, and `Scan 9` comes before `Scan 10`.
- **Keyboard.** The arrows move, Enter opens, typing the beginning of a name goes to it, and Alt with Left goes back.
- **Only the files.** `FileCollection` is the grid or the list alone, for files you sorted yourself. `update_items` shows what changed in the folder and leaves the place and the selection as they are. With stable keys, `set_keyed` follows the selection through a rename or reorder while it is visible. Scroll away and a refresh keeps your place. In narrow lists the name gets the first line, with date and size underneath. `FilePreview` is the preview alone. For images, press 1 or choose 1:1 to map source pixels to display pixels. Press 0 to fit. Use `set_image_mode(ImageMode::ActualPixels)`, `ImageMode::Fit` or `ImageMode::Factor(0.5)` to control sizing. The method returns false for other content or invalid factors. Set the stops for plus and minus with `with_image_steps([0.5, 1., 2., 4.])`. After layout, `image_zoom()` gives the factor relative to fit and `image_rect()` gives the full destination rectangle. See `file_preview --actual`.

## Choose, read, save

```rust,no_run
use rusty_gui::{FileDialog, files::{FileError, PartError, SaveFile, Transfer, TransferOptions}};

/// Call it while a press is handled. Browsers open their dialog only then.
async fn copy(progress: Transfer) -> Result<(), FileError> {
    for file in FileDialog::new().choose_files().await? {
        let to = SaveFile::in_downloads(file.name(), Some(file.size())).await?;
        // Each part could as well come from your server.
        let part = |at, len| {
            let read = file.read(at, len);
            async move { read.await.map_err(PartError::from) }
        };
        progress.receive(&to, file.size(), TransferOptions::default(), part).await?;
        to.finish().await?;
    }
    Ok(())
}
```

Keep a clone of the `Transfer` beside the task. `progress()` says how far it is and whether it waits for the connection, `cancel()` ends it and leaves no half file. `Transfer::send` does the same in the other direction. A dropped file is the same `PickedFile`: take it from a `DropZone` with `take_dropped()` and `into_files()`.

| | Chrome, Edge | Firefox | Safari |
| --- | --- | --- | --- |
| Ask where to save | Yes | Saves as a download | Saves as a download |
| A large download without holding it in memory | Yes | Yes | From version 26. Before that it is held in memory |
| Volume | Yes | Yes | On iPhones only mute. The buttons at the side have the volume |

A page needs `media-src 'self' blob:` in its [policy](../PORTABLE.md#serve-it-with-a-policy) to play a chosen file.
