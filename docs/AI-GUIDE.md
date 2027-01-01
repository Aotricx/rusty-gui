# AI Builder's Guide to `rusty-gui`

> **Designed for AI coding agents (Claude, GPT/Codex, Gemini, Cursor) and human developers alike.**
> Use the [design system](UI-DESIGN.md) when planning a view. Start with the [research guide](UI-RESEARCH.md) for sizing and accessibility decisions, then use the [checklist](UI-CHECKLIST.md) to verify the result. Read [untrusted input](UNTRUSTED-INPUT.md) before handling anything a website, peer, file or model supplies.

---

## Picking a platform

Use [portable application hosts](PORTABLE.md) to share a root widget between the browser, iOS and Android. The [browser runtime](PORTABLE-RUNTIME.md) is cooperative. Use [semantic HTML and CSS](SITES.md) for static and server-rendered pages. Native desktop windows and headless snapshots use the APIs below.

## 1. The 30-Second Mental Model

`rusty-gui` gives you **three ways** to build UIs, all backed by the same OKLCH design system, TrueType/CoreText font engine, SDF 2D painter, Metal GPU / tiled CPU renderer, and automated geometry prober:

1. **Direct Stateful `Widget` Composition** (what almost every app should use):
   - Put built-in widgets into containers and the page into a `WindowRoot`, the root that handles background, margin, focus, phone width and dialogs. Keep a hold on a control with `shared(..)`. [Recipe 1](#recipe-1-a-window-and-its-test) is a whole app, [everyday tasks](site/everyday.md) has a few lines for each next step, and the folder [`template`](../template/README.md) a project to copy.
   - Every control implements `rusty_gui::Widget` (`id`, `measure`, `layout`, `paint`, `handle_event`, optional `ime_cursor_rect`).
   - In a widget of your own, lay out children with `Rect` or `src/layout_engine/` (`solve_flex`, `solve_grid`, `solve_split`, `solve_scrollable`) or container widgets (`Row`, `Column`, `Container`, `Stack`, `Grid`, `Responsive`, `PaneGrid`, `Scrollable`).
   - Pass `&UiContext` everywhere. Read state directly from widgets (`btn.was_clicked()`, `input.value()`, `tabs.selected()`, `selector.take_changed()`).
2. **Messages over ready controls: `ReactiveApp` + `RuntimeDriver` in a `WindowRoot`** (for a state that only `update` changes, with async tasks and subscriptions):
   - The window is the one of the first way. After every event it sends messages, drains the driver and shows the new state in the controls. [Recipe 3](#recipe-3-messages-tasks-and-ready-controls) and `examples/message_driven.rs` are whole apps.
3. **`Application` + `ApplicationHost`** (for an interface you draw yourself from the state):
   - There are elements for transitions, cached and stateful parts, but none for the built-in controls: `examples/reactive.rs` writes its own for a button. Take one of the other ways if you want the widgets below: focus, the keyboard of a phone, popups, dialogs and what a screen reader does are theirs. Work on other threads reaches the first one through a [`WindowHandle`](site/concepts.md#async-work).
   - Implement `rusty_gui::Application` (`init`, `update -> Task<M>`, `view -> Element<'_, M>`, `subscription -> Subscription<M>`, `theme`, `title`).
   - Run through `ApplicationHost<A>` (which itself implements `Widget`, so it plugs straight into `run_window` and `HeadlessHost`!).

Import everything cleanly with:

```rust
use rusty_gui::prelude::*;
```

---

## 2. Complete Widget Picker ("Need X? Use Y")

Pick the right built-in widget instead of hand-drawing chrome from scratch.

### Inputs & Actions
| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Standard button | `Button` | `Button::new("Save").with_variant(ButtonVariant::Primary \| Secondary \| Ghost \| Danger).with_size(ButtonSize::Sm \| Md \| Lg)`, `was_clicked()` |
| Keyed toolbar | `ActionStrip` | Chain `.action("open", "Open", Some(IconName::File), false)`, consume `take_action()`. For custom layouts call `start()`, `add()` or `tools()`, and include `nodes()` in the parent. Rows that scroll go between `scroll_in(Some(view))` and `scroll_in(None)`. See `examples/action_strip.rs`. |
| Commands on a row | [`RevealActions`](../examples/reveal_actions.rs) | `RevealActions::new(content, actions)` reserves room before hover or keyboard focus. Compact mode shows commands directly. Use `set_pinned(true)` through a confirmation and `ActionPlacement::Below` for long commands. |
| Icon-only button | `IconButton` | `IconButton::new(IconName::Plus, "Add").with_variant(...)`, `was_clicked()`. With `with_avatar(face)` it is the button of an account menu: open `Dialog::new(name).with_content(..).beside(button.bounds())` |
| Single-line text input | `TextBox` | `TextBox::new().with_placeholder("...").with_value("...").with_error(true)`, `value()`, `set_value(...)`, `was_submitted()` for Enter, blinking caret + selection + IME + undo/redo |
| Secret such as a key or password | `SecureInput` | `SecureInput::new("Access key")`, `take_submitted()`, `value()`, `clear()`. Bullets hide the value until Show is pressed. Copy and cut never work, and the reader never hears it |
| Growing draft | `PromptInput` | `with_min_lines(2).with_max_lines(12).with_resizing(true)` adds a desktop handle. Drag or use Up and Down. Enter or double-click restores automatic growth. Compact layouts always grow automatically. See [draft](../examples/draft.rs). |
| Multi-line text editor | `TextEditor` | `TextEditor::new().with_value("...")`, word wrap, vertical scroll, line/word navigation, undo/redo, clipboard, `select_bytes(anchor, head)` and `replace_bytes(range, text, (anchor, head))` |
| Source code editor, read-only file viewer | `CodeEditor` | `CodeEditor::new(text, Lang::Rust)`, `read_only(true)`, `wrapped(true)`, `find_for("x")`, `goto_line`, `toggle_fold`, `take_changed`; multi-cursor (Alt+click, Primary+D), find/replace (Primary+F/H), syntax colours from theme tokens |
| File diff (unified / side by side) | `DiffView` | `DiffView::new(DiffModel::from_texts(old, new, DiffOptions::default()))` or `DiffModel::from_patch(&parse_patch(text)[0])`, `with_layout`, `next_hunk`, folds expand on Enter or click. A diff that updates while it is read: `show(path, model)` keeps the line being read in place and remembers each file; a view that is rebuilt: `reading_position()` then `restore_position(&position)` |
| Commit history with lanes | `CommitGraph` | `CommitGraph::new(Vec<Commit>).with_has_more(true)`, `selected_ids`, `take_activated`, `take_load_more`, `append`, `set_filter` |
| Search input w/ clear | `SearchField` | Create `SearchField::new().with_placeholder("Search")`. Read the query with `value()`, check for user edits with `take_changed()` and clear the field with `set_value("")`. For a search icon on a `TextBox`, use `with_leading_icon(IconName::Search)`. Above a list of results: `with_results(true)`, then hand `take_key()` (Up, Down, Enter) to the list. |
| Keyed search results | [`SuggestionList`](../examples/suggestion_list.rs) | Supply filtered `Suggestion` rows or `SuggestionGroup`s. Call `set_query("ada notes")` to underline each word in titles and details and show context around a late match. Clear with `set_query("")`. For people, use `Suggestion::new("ada", "Ada Lovelace").with_avatar(Avatar::new("Ada Lovelace").with_status(AvatarStatus::Online))`. Forward unmodified keys with `handle_key` before the field edits its text. Use `set_active_key`, `active_key`, `take_choice` and optional `with_wrap` or `with_tab_accept`. Use `begin_query` and `supply` for delayed results, `dismiss` to invalidate them. Show loading, retry and empty states separately. |
| Completion at the caret | [`Completion`](../examples/completion.rs) | Wrap `TextBox`, `TextEditor`, `RichTextEditor`, `Composer` or `PromptInput`. Call `begin(start..caret)` with UTF-8 bytes and pass the resulting token to `supply(token, choices)`. A `CompletionItem` reports a command via `take_intent`, inserts literal text with `with_text`, or marks a person with `with_mention`. Reuse the token for a second page. Escape dismisses. Tab acceptance is opt-in. |
| Searchable dropdown | `ComboBox` | `ComboBox::new(options)`, `.with_placeholder("Find a teammate")`, live filtering, keyboard + pointer popup |
| Live model catalogs | [`ModelSelector`](../examples/model_groups.rs) | Supply `ModelGroup`s with `set_groups` and restore a provider and model with `select_route`. Search matches all words, including IDs and notes. Read `take_choice` for each explicit pick or custom-ID request. Supply an entered ID as a regular row on each refresh. |
| Provider, account, model and reasoning effort | `ModelPicker` | Build a catalog with `ModelRoute::new(provider_id, provider_name, model_id, model_name)`. Add `.effort(id, name, detail)` for each supported level and choose `.default_effort(id)` when applicable. Use `.with_icon(svg)` for a provider mark, `.provider_only()` for a direct choice, `.with_symbol(IconName::Clock)` for an alternative and `.unavailable(reason)` to explain an unavailable row. See [Model and effort in the Composers gallery](../examples/gallery/workspace.rs). |
| Dropdown select | `PickList` | `PickList::new(options).with_placeholder("Choose").with_layers(stack)`, `selected()`, `take_changed()`, `set_options(..)`; arrows, Home/End, Enter/Space, Escape, type-ahead, outside-press dismissal; disabling the picker clears the type-ahead prefix and stops its timer. The popup paints and hit-tests above later siblings in `Column`/`Row`/`Stack` and escapes `Scrollable` viewports |
| Settings row: label, hint, control | [`FormRow`](../examples/settings_form.rs) | `FormRow::new("Interface language", control).with_description("...")`; the visible label names the control for probes and screen readers, so give the control no label (`Switch::new("")`). `set_error("Enter a name.")` says below it what is wrong, an empty text takes that away. Stacks when narrow. In a form that lays itself out, add a `WidgetRole::Text` node per label and call `control_node.labelled_by(&label_node)` |
| Date input + calendar | `DatePicker` | `DatePicker::new()` + `set_date(..)`, `date()`; the field and calendar follow `locale` |
| Checkbox (tri-state) | `Checkbox` | `Checkbox::new("Alerts").with_checked(true)`, `is_checked()` |
| Radio option | `Radio` | `Radio::new("Private").with_selected(true)`, `is_selected()`. Clear the others when one is chosen, or use `SegmentedControl` or `PickList`, which do it themselves |
| Toggle switch | `Switch` | `Switch::new("Auto-save").with_checked(true)`, `is_checked()` |
| [Save a slider edit](../examples/slider_commit.rs) | `Slider`, `VerticalSlider` | Read `value()` for live feedback. Drain `take_committed()` after each event to save on release, key steps or assistive edits. |
| Horizontal slider | `Slider` | `Slider::new(0.0, 100.0, 50.0).with_step(1.0)`, `value()` |
| Vertical slider | `VerticalSlider` | `VerticalSlider::new(0.0, 100.0, 68.0)`, `value()` |
| HSB color picker and text contrast checker | `ColorPicker` | `ColorPicker::new(color)`, live 2D shade + hue slider + hex input, `with_contrast_against(background)`, `contrast_ratio()` |
| Full theme switcher | `ThemeSelector` | `ThemeSelector::new().with_selection(sel)`, `take_changed()`, `active_theme()` |
| Preview and favorite an appearance | [`ThemeTile`](../examples/gallery/theme_tile.rs) | Pass the preview palette, optionally `with_alternate`. Apply `take_action()` in the host, then refresh selection and favorite with `set_flags`. |

Every host tells popups where the window ends, so menus, dropdowns, calendars, tooltips and popovers flip and scroll to stay inside it. Call `set_viewport(rect)` only to keep a popup inside a smaller pane; those bounds then win, however small, so never pass the bounds of a form or a scroll area. A widget with its own popup reads `overlay::window_viewport()`.

For a staged model choice, use `ModelPicker::new(routes).with_layers(stack)`. Restore the current IDs with `set_selection(provider, model, effort)` and call `set_viewport(pane)` during layout. Route input to the open picker first and paint it last. Only apply a change when `take_changed()` returns a complete selection. A model without effort levels commits immediately with an empty effort ID. Escape dismisses tentative choices. Run `./scripts/dev.sh snapshot model_picker --snapshot .private/evidence/model-picker.png` to inspect the open cards. Add `--compact` to see one step at a time.
Add `.with_accounts(AccountStep::Last, rows, current_id)` to the first route of a provider, or use `AccountStep::AfterProvider`. A `ModelAccount::new(id, name, detail)` accepts up to two `.usage(percent)` bars and an optional `.unavailable(reason)`. Read `account()` together with `take_changed()`. Existing callers need no new fields. A single effort is selected automatically. On a phone give the picker the full visible viewport so the sheet ends above the keyboard.

When fitting picker rows, use local heights for the header, search field and list. Test the last visible row with a fractional trigger origin as well as integer coordinates.

### Navigation, Layout & Containers
| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Segmented switch | `SegmentedControl` | `SegmentedControl::new(vec![SegmentOption::new("day", "Day"), ...])`, `selected()`, `take_changed()` |
| Nested destinations | `NavigationTree` | Pass `NavigationNode` rows in preorder. Use `branch(true)` on open parents and `at_depth(1)` on their children. `with_destination` lets two keys reach one place. For asynchronous children show a disabled loading row or an enabled retry row, then call `set_nodes`. `with_menu([MenuItem::action("rename", "Rename")])` gives a row its commands, which arrive as `NavigationEvent::Command { key, action }`. |
| Reorderable icon strip | [`NavStrip`](../examples/nav_strip.rs) | Put fixed controls beside it in a `Row` or `Column`. Use `set_axis` to rotate. Handle `take_action()` for activation, relative moves (drag or Alt+arrow) and a placement or reset menu. Apply accepted changes with `set_selected` and `set_items`. |
| Page tabs and sideways scrolling navigation | `Tabs` | `Tabs::new(vec![TabItem::new("id", "Label")])`, `with_variant(TabsVariant::Pill)`, `selected()`, `set_selected("id")`, `take_changed()`. Equal parts of the width, or more room for longer names and more rows when they do not fit. Use `with_sideways_scroll()` for a single row of full names on phones. Swiping or scrolling browses the strip. Selection and keyboard focus reveal the tab. A screen reader can reach even distant tabs and bring them into view before activation. `with_natural_widths()` for a page's own tabs: each as wide as its words, from the left, in more rows when they do not fit |
| The page under the tabs | `Pages` | `Pages::new().push("books", page)`, `show("books")` when `tabs.take_changed()`, `shown()`. Hidden pages keep their state |
| Closable document tabs | `DocumentTabs` | `DocumentTabs::new(vec![DocumentTab::new("id", "Index").with_dirty(true)])`, `open(...)`, `take_closed()`, `take_add_requested()`. Edges fade on overflow. Down or the chevron opens tab search. Use `with_layers(...)`, `set_viewport(...)`, and route events first and paint last while `is_open()`. |
| Application menu bar | `MenuBar` | `MenuBar::new([("File", vec![MenuItem::action("open", "Open")])])`, `take_action()` |
| Right-click context menu | `ContextMenu<W>` | `ContextMenu::new(child, items)`, `take_action()` |
| Dropdown menu button | `MenuButton` | `MenuButton::new("Actions", items)`, `take_activated()` |
| Scrollable viewport | `Scrollable<W>` | `Scrollable::new(child)`, clipped viewport, scrollbars (a tap in their wide hit area goes to the control below, a drag scrolls), nested wheel remainder, `scroll_to_smooth` / `scroll_to_rect_smooth`; `scroll_pages(0.88)` and `scroll_to_widget(id)` where there is no context, as in `WindowRoot::on_event` |
| 100k+ row virtual list | `VirtualList` | `VirtualList::new(100_000, \|row\| format!("Row {row}"))`, `set_row_height(key, height)`, `selected_key()`, `scroll_to_row_smooth`; lays out only what is visible |
| Variable-height live rows | [`WidgetList`](../examples/widget_list.rs) | `WidgetList::new(keys, make_row)`, `set_keys`, `invalidate(&key)`, `scroll_to(&key, RowAlign::Start)`, `visible_keys()` |
| History with unread divider and jump action | `ReadingPosition` | `list.with_reading_position(ReadingPosition::open(Some(key)))`, `list.arrived(new_ids)`, `list.jump_to_latest()` |
| Reorderable drag list | `DragList` | `DragList::new(vec![DragItem::new("id", "Title")])`, pointer + `Alt+Up/Down`, `take_reordered()` |
| Drag rows onto folders | `DragArea` | `DragArea::new(child, source, places)` around both views, with `List::ids_at` and `NavigationTree::drag_targets`. After each event `take_move()` gives keys and place, `take_open()` a closed folder to open. Give rows a command as well, for fingers and keys. |
| Drag between views | [`DragTargets<K>`](../examples/drag_targets.rs) | Call `set_targets` each layout with visible `DragTarget`s. Use `begin(keys, event)` on a grip or `command(keys)` from the keyboard. Route `event` first, forward `wants_tick`, handle `take_open()` for folders and validate `take_move()` before writing. |
| Folder navigation and preview | `FileBrowser`, `FileTree` | `FileBrowser::new(root, entries)` or `FileBrowser::lazy(root)`, `take_request()`, `supply_folder()`, `supply_preview()`. Compose separately with `FileTree::new(nodes).with_explorer_style(true)`, `FileCollection` and `FilePreview`. |
| Code review across threads | `ThreadSidebar`, `ChangeReview` | `ThreadSidebar::new(groups)`, `take_opened()`, `ChangeReview::new(files)`, `take_event()` |
| Desktop sharing display | `DesktopView`, `ControlBar` | `DesktopView::new(name, AgentPointer::new(agent))`, `set_frame()`, `take_click()`, `ControlBar::new()`, `take_action()` |
| OS file drop zone | `DropZone` | `DropZone::new("Drop files here")`, handles `Event::FileDrop`, `take_dropped()` |
| Video and sound | `MediaPlayer` | `MediaPlayer::open("Reef", &file)` or `new(title, Player::open_address(url))`, `with_full_screen()`, `sound_only()`, `take_event()`. Decoders of the system or browser, pictures drawn as part of the widget |
| Detected PDF headings | `pdf::DetectedHeadings` | Start with `fallback(&document.headings())`, feed extracted pages with `push(page, &text)` and label the candidates “Detected headings”. Drop to cancel. Scanned pictures need external recognition. |
| [PDF reading and notes](site/files-and-media.md) | `PdfView` | `PdfView::open(&file)`, `find()`, `go_to()`, `set_zoom()`, `selection_ranges()`, `set_marks(Vec<PdfMark>)`, `search_session_mut()`, `page_issues()`, `retry_page(page)`, `take_event()` (`Address` for links outside: check, then open). For a document elsewhere implement `PdfSource`. Pages as pictures or text without a view: `pdf::PdfDocument` |
| Host-rendered document | `DocumentFrame` | Provide pixels, logical size and equivalent text. Drain `take_input()` after events and layout, check its revision, and pass partial wheel residuals to the surrounding page. A fully unused wheel event bubbles. |
| Grouped choices | `GroupSelection` | Supply `GroupRow` values in tree order, including folded items. Call `select(&key, modifiers)` then `selected_leaves()`. See [mailbox](../examples/mailbox.rs). |
| Recursive split panes | [`PaneGrid`](../examples/pane_grid.rs) | `PaneGrid::new(child)`, split, close, maximize and restore. Use `set_limits(id, Limits { min, max })` and `size_to(id, axis, px)` before layout. Read `extent(id, axis)` to save a size or `unsatisfied_limits()` to choose a narrower view. Drag a divider or use arrows, Home and End. |
| Master-detail split | `SplitView` | `SplitView::new(items)`, `set_items(items)`, `selected_index()`, responsive list/detail view |
| [Wrapping controls](../examples/wrap_row.rs) | `WrapRow` | `WrapRow::new().with_gap(gap).with_line_gap(lines).push(child)` keeps insertion order. Give the surrounding page the measured height. |
| Flex / Grid / Stack / Box | `Row`, `Column`, `Container`, `Stack`, `Grid`, `Responsive` | `Column::new().push(child).push_sized(child, Sizing::fill())`; `Grid::fitting(240.0)` picks the number of columns, `Row::new().with_align(Alignment::Center)` centers lower children beside a button. `add`, `remove(index)` and `clear` change what is shown. They route events and move the focus. Wrap a child in `shared(..)` to ask it things later, and in `follow(widget, \|w\| ..)` when its text follows a value |
| Dividers & spacers | `Rule`, `Space` | `Rule::horizontal()`, `Rule::vertical()`, `Rule::horizontal().with_label("Today")` for a word in the line, `Space::new(w, h)` |
| Root of a window | `WindowRoot<W>` | `WindowRoot::new(page).on_event(\|screen, event\| {})`, or `WindowRoot::scrolling(page)` for a page that may be longer than the window: background, margin, Tab, phone width, `event.is_key("secondary-f")`, `set_theme(theme)`, `show("ask", dialog)` and `take_answer("ask")`. For a key without Ctrl or Command, as Delete for the chosen row, ask `was_taken()` first: then a text field or a button used it |
| Subtree theme override | `Themer<W>` | `Themer::new(child, theme)` |
| Pointer / hover / opaque | `MouseArea<W>`, `Hover<W>`, `Opaque<W>` | Custom pointer actions, cursor overrides, event absorption |
| Animations & wrappers | `Fade<W>`, `Slide<W>`, `Collapse<W>`, `Crossfade<A, B>`, `Transition` | Calm 120–240ms bounce-free wrappers, analytical `Spring`, `Keyframe`/`AnimationTimeline`, `stagger_delay`, `motion.reduced` |
| Viewport & memoization | `Sensor`, `Lazy`, `Kept<W>`, `Component` | Viewport observation, memoized subtrees, kept panels of a window you draw yourself, local component state |
| Keyed file actions | [`FileCollection`](../examples/gallery/file_collection.rs) | `set_keyed` preserves selection on rename and reorder. Use `item_at`, `bounds_for` and `take_context` for menus. For a drag, use `keys_at(point)` and `drag_targets()`. Existing indexed calls still work. |
| Select and rename files | [`FileCollection`](../examples/gallery/file_collection.rs) | Enable `with_multiple(true)`. Hold an item on a phone or call `set_choosing(true)` to toggle by tapping. Read `is_choosing()`, `selected_keys()` and `take_selection_changed()`. Use `clear_selection()` to reset. F2 or `start_rename(key)` edits the name. Validate the pair from `take_rename()` before applying it and refreshing with `set_keyed`. |
| Panel that folds into one button when it gets too tall | `AdaptivePanel` | `AdaptivePanel::new("Tools", child).with_height_limit(240.0).with_layers(stack)`, `is_collapsed()`, `close()`. Paint an open panel after its siblings |
| Tiles that share a page evenly | `BalancedGrid` | `BalancedGrid::new().with_cell("build", child)`, `insert`, `remove`, `move_cell`, `with_max_columns(3)`. Keys keep each tile's state when the order changes |

### Phones & Tablets
| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Folders, a list and what was chosen side by side | `PageColumns` | `PageColumns::new().column(PageColumn::new("Rooms", list).with_width(200., 260., 400.))`. A wide window shows them beside each other with lines to drag, a phone one at a time with an arrow back. `show(1)`, `take_change()`, `set_hidden(2, true)` |
| Room around a page | `Container` | `Container::new(page).with_padding(insets).with_max_width(760.).with_fill()`. Without `with_fill` the content is only as large as it wants to be. `with_surface()` draws the surface of a card behind any widgets |
| Places of an app at the lower edge | `TabBar` | `TabBar::new([TabBarItem::new("Chats", IconName::Chat)])`, `take_choice()`, `set_badge(0, 3)`, `set_upright(true)` for the side of a tablet |
| Page over a page, with back | `PageStack` | `PageStack::new(root)`, `push("Title", page, ctx)`, `pop(ctx)`, `take_change()`. The back gesture of the system pulls the page along |
| Pages side by side | `Pager` | `Pager::new().push("One", page)`, `page()`, `set_page(1, ctx)`, `take_change()`, `with_dots(false)` |
| Pull down for something new | `PullToRefresh<W>` | `PullToRefresh::new(scrollable)`, `take_request()`, `set_refreshing(false, ctx)` when it is there, or `show_refreshing(false)` where there is no context, as in `WindowRoot::on_event` |
| Swipe a row for its actions | `SwipeActions<W>` | `SwipeActions::new(row).with_actions(SwipeSide::Trailing, [SwipeAction::new("Delete").with_tone(SwipeTone::Danger)])`, `take_action()` |
| Keys a phone does not have | `KeyBar<W>` | `KeyBar::terminal(terminal)`, or `KeyBar::new(child, [BarKey::ctrl(), BarKey::key(Key::Escape, "Esc", "Escape")])`. Nothing shows on a desktop |

See [`examples/phone.rs`](../examples/phone.rs) for all of them in one app, and [Phones](PORTABLE.md#build-for-a-phone) for what an app does besides. Most other widgets need nothing: with `ctx.compact` they give a finger 44 px, a held finger selects text or opens the context menu, and one tap opens a file.

### Content, Surfaces & Rich Media
| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Selectable text | `Text` | `Text::new("...")`, `set_text("...")`, wrapping, ellipsis, drag select, `Cmd/Ctrl+C` |
| Formatting controls | `FormatBar` | `FormatBar::new(commands).with_editor(editor)` wraps complete buttons. Use arrows within the bar, then Enter to apply and return to the selection. `with_shortcut` displays your binding. `take_link_request()` asks the host to edit a destination. See [rich_editor](../examples/rich_editor.rs). |
| Rich text with its toolbar in one piece | `FormattedEditor` | `FormatBar::new(commands).with_editor(editor)` returns it. `editor()`, `editor_mut()`, `take_link_request()` |
| Formatted editing (notes, mail, messages) | `RichTextEditor` | `RichTextEditor::new().with_people(people)`, `set_markdown` / `set_html` / `set_prosemirror`, `markdown(ImageSyntax)` / `html()` / `prosemirror()`, `take_changed()`, `try_edit_committed(revision, command)` for toolbar commands and completions |
| Excalidraw diagrams | `diagram::DiagramEditor` | `DiagramEditor::with_scene(Scene::parse(text)?)`, `state_mut()`, `scene.to_json_string()`, `export_png` / `export_svg` |
| Styled text + links | `RichText` | `RichText::new([TextSpan::new("New: ").weight(FontWeight::Bold), TextSpan::new("Docs").link(7)])`, `take_activated()` returns the number of the link |
| Markdown formatting | `FormatEdit` | `note.format(FormatStyle::Bold)` or `FormatEdit::plan(doc, bytes, style)` for marks, whole lines, escaped links and host templates. Primary+B, I, Shift+X and E use this path. |
| Markdown keyboard commands | `BlockEdit` | Use the arrow destination at block edges. Enter continues lists or quotes and preserves table and fenced code breaks. Backspace and Delete join adjacent blocks. LiveNote handles these and undo/redo automatically. |
| Live Markdown page | `LiveNote` | `LiveNote::new(SourceBlocks::parse(text))`, `set_mode(NoteMode::Reader)`, `Live` or `Raw`, `activate_at(byte)`, `source()`, `take_edit()`, `take_activated_link()`. Give the page the available height. See [live note](../examples/live_note.rs). For commands after a slash: `Completion::new(note.clone())`, then after each event `note.leading_query('/')`, `begin`, `supply`, `take_intent` and `insert_block`. |
| Lossless Markdown edits | `SourceBlocks` | `SourceBlocks::parse(text)`, `blocks()`, `at(byte)`, `replace(range, text)`. Save `source()` directly. Apply `edit.inverse()` to undo. Stale plans fail without changing the source. |
| Full Markdown document | `MarkdownView` | `MarkdownView::new(markdown_str)` renders headings, tables, nested lists, tasks, quotes, links, bare web addresses and embedded `CodeBlock`s. Use `hovered_link()` for previews and `take_activated_link()` for navigation. For replies that arrive in chunks, use `StreamingText`, which reads each line once. In a message or a card use `with_natural_size(true)`, which makes it as large as its text. |
| Embedded mail reader | `EmailView` | `with_header_visible(false).with_reply_actions(false)` keeps attachments and quotes. Inspect `selected_text()` and `hovered_link()` without navigating. |
| Inspect mail before displaying images | [`widgets::email::body_parts`](../examples/mail_reader.rs) | Walk ordered text, quoted regions, image references and explicit omissions. Resolve embedded IDs only against this message. Leave remote images blocked until allowed. |
| Syntax-highlighted code | `CodeBlock` | `CodeBlock::new(Language::Rust, source)`, line numbers + Copy button |
| Files at a shell prompt | `TerminalShell` | Set `with_shell(TerminalShell::Cmd)` for cmd. Defaults to PowerShell on Windows and POSIX elsewhere. For a drop, use `if let Some(text) = term.shell().quote_paths(paths) { term.paste(&text) }` to match clipboard paste. |
| Full terminal emulator | `Terminal` | `Terminal::new()` + `with_pty(pty)` / `with_clipboard`; alternate screen, scroll regions, wide/emoji/combining cells, SGR + truecolor, mouse 1000/1002/1003 (legacy, 1005, 1015, SGR 1006), bracketed paste, focus events, kitty keyboard flags, OSC 0/2/4/7/8/10-12/52 (52 denied unless `ClipboardAccess` allows it), DA/DSR/CPR/DECRQM/DECRQSS/XTVERSION replies, reflow on resize (output continues after the last character even on a full row), search, link detection, `serialize()`/`restore()` (including a held 2026 frame), keypad-aware `encode_key_at` (`KeyDown.keypad`). `FontRole::Mono` defaults to a fixed-pitch system face (`font::default_mono_family`); `font::set_family(FontRole::Mono, ..)` picks another. Custom painters draw box and block glyphs with `widgets::terminal::boxdraw::draw`. Headless-test via `TerminalState::feed_bytes` |
| Card / Tiles | `Card`, `Tile`, `TileStrip` | `Card::new().with_title("...").with_subtitle("...").with_footer_text("...")`. It holds text, not other widgets. `with_action(true)` makes the whole card one button for a `Grid::fitting(240.)`: keep it with `shared(card)` and ask `was_clicked()` after each event. `with_icon(IconName::Mail)` or `with_avatar(Avatar::new("Ada"))` stands before the title, `with_subtitle_lines(3)` wraps the words and `with_aside_badge("New")` marks it |
| A whole app to start from | [`examples/workplace`](../examples/workplace/app.rs) | One file per screen, data in one place, wide window and phone. Its first lines say how a screen is added and tested |
| Rows with independent actions | [`List`](../examples/list_actions.rs) | Use unique row IDs. Add `with_excerpts(true)` and `set_unread`. Use `set_row_avatar(id, avatar)` for a photo or initials with presence. For two people use `set_row_avatar_pair(id, pair)`. Both share the `set_row_icon` slot. Status and time end the line of the title. The last setter wins. Call `with_actions()` for an `ActionList` with `set_row_actions(id, [ListAction::new("star", "Star", IconName::Star)])`. Tab reaches actions on the current row. Keep row IDs and command keys stable when refreshing rows so keyboard focus follows the command. Read `take_row_action()` for the row and command keys and `was_activated()` for the main target. |
| The list those buttons make | `ActionList` | `List::new(rows).with_actions()`, `set_row_actions(id, actions)`, `take_row_action()` gives the row and the action. Selection works as in `List` |
| Message header | `MessageEnvelope` | `MessageEnvelope::new(id, sender, subject).with_fields([DeliveryField::new("To", ["Ada"])])`. Mark always-visible lines with `.required()`. Supply authorized fields only. |
| Select several rows | [`List`](../examples/list_actions.rs) | Use `with_multiple(true)` with stable IDs. Hold Cmd/Ctrl and click to toggle a row, or use Up/Down to move and Space to toggle. Shift extends ranges, Cmd/Ctrl+A chooses all enabled rows, and Escape returns to one. Hold a row on a phone and tap to toggle. Read `selected_ids()` in display order, consume `take_selection_changed()`, or call `clear_selection()`. |
| Rows that open in a list | [`List`](../examples/workplace/mail.rs) | `ListRowItem::branch(open)` on the row, `at_depth(1)` on those below it. After `take_toggle()` returns `(id, open)`, pass the new rows to `set_items`. Right and Left work the same. For folders use `NavigationTree` |
| Structured list | `List` | `List::new(vec![ListRowItem::new("id", "Title")])`, `with_variant(ListVariant::Dense)`, `selected_index()`, `was_activated()`, `set_items(items)` keeps the selected row |
| [Keyed table actions](../examples/table_actions.rs) | `Table` | `reveal_id(id)`, `take_activated_id()`, `set_cell_hint(id, column, detail, Tone::Warning)`. Give rows unique IDs. Hint text replaces the short cell on hover or selection and stays in its accessible description. |
| Sortable data table | `Table` | `Table::new(vec![TableColumn::new("pages", "Pages")], vec![TableRow::new("id", vec!["304".into()])])`, `selected_index()`, `set_rows(rows)` keeps sorting and the selected row. Numbers sort as numbers. `TableRow::with_order(..)` sorts `1.2M` by its worth, `with_sort(..)` starts in a chosen order. Draws only visible rows, so 10,000 are fine |
| Badges, chips, banners | `Badge`, `Dot`, `Chip`, `Notice`, `EmptyState` | Semantic `Tone::{Neutral, Accent, Info, Success, Warning, Danger}` |
| User avatar + presence | `Avatar` | `Avatar::new("Ada Lovelace").with_size(AvatarSize::Md).with_status(AvatarStatus::Online)` |
| Photos and shared identities | `AvatarPair` | `Avatar::with_image` crops a shared image. Capture `image_key()` for a background load and apply it with `set_image_for`. Create one accessible group with `AvatarPair::new(first, second).with_label("Survey team")`. |
| Headers & key-values | `PageHeader`, `SectionTitle`, `Eyebrow`, `Toolbar`, `Details` | Clean typographic hierarchy |
| [Zoomable image](../examples/image_viewport.rs) | `ImageViewport` | `ImageViewport::new(pixels).with_alt(name)`. Read `mode()` or call `set_mode(ImageMode::Fit)` to allow enlargement. The default `ImageMode::ScaleDown` keeps small originals at physical size. Click or press Enter for physical pixels. Drag or use arrows to pan, +/− to zoom and 0 to fit. |
| Image preview with pan and zoom | `FilePreview` | `FilePreview::new(name, detail, FileContent::Image(data))`, `with_image_steps([0.5, 1., 2.])`, `set_image_mode(ImageMode::ActualPixels)`, `image_rect()`. See [the example](../examples/file_preview.rs). |
| Pending or failed picture | [`PictureBlock`](../examples/picture_block.rs) | `PictureBlock::new(key, alt)`, `token()`, `set_state(token, ImageState::Ready(pixels))`, `take_action()`. For a standalone Markdown image use `note.attach_picture(byte, picture)` then `note.set_picture_state(token, state)`. |
| Decoded image display | `Image` | `Image::new(Arc<ImageData>).with_fit(ContentFit::Contain \| Cover \| Fill \| ScaleDown \| None)` + `decode_image` for PNG, JPEG (turned the way the camera was held, so do not turn it again), BMP, PPM or the first GIF frame; `platform::pictures::decode` for WebP and AVIF on macOS (worker thread) |
| Vector picture | `Svg` | `Svg::new(document, "Route map")` for a picture with a meaning, `Svg::decorative(document)` for one without, `with_tint`, `with_size` |
| Animated GIF | [`AnimatedImage`](../examples/gif.rs) | `AnimatedImage::new(bytes)?.with_alt("...")`, `set_paused(bool)`, `set_viewport(rect)`. Forward ticks and merge responses. For custom painting, `decode_gif(bytes)?.next_frame()?` returns an optional `GifFrame` with shared RGBA pixels and raw delay. |
| Scannable QR code | `QrCode` | `QrCode::new("https://example.com")` (versions 1–10, L/M/Q/H) |
| Custom 2D vector canvas | `VectorCanvas` | Implement `CanvasProgram` with `PathBuilder`, `Fill`, `Stroke`, `GeometryCache` |
| Vector icons | `Icon` | `Icon::new(IconName::Search)` (crisp 24-unit strokes) |
| Resolve competing text | [`ConflictChoices`](../examples/gallery/conflict_choices.rs) | Interleave `ConflictPart::clean` with keyed alternatives. `set_parts` keeps decisions on unchanged text. `result()` returns None until every decision is made. |
| Read a large sheet | [`MatrixView`](../examples/gallery/matrix_view.rs) | Supply `(rows, columns)` and a cell lookup. Use `reveal` to navigate, `take_selection()` to open a wrapping row reader, and `replace` for a new sheet. |
| Edit large grouped tables with frozen columns | [`DataGrid`](../examples/desks.rs) · `desks-records` | `DataGrid::new(headers, rows).frozen(1).grouped_by(1)`. Tap or press Enter to edit, Escape to discard. Read `rows()` in source order after `take_changed()`. Drag headers or their edges to move or resize. Alt+Down opens column actions. Shift+arrows extend a range, Ctrl or Command+C copies TSV. Alt+Left or Right moves a column, with Shift resizes it. Phone cards open a detail page with a menu beside each field. Dates use ISO input. Set badge palette indices with `with_status_color("Ready", 2)` or leave them in first-appearance order. `with_number_formatter` changes display and keeps TSV raw. |
| Move dependent project tasks | [`GanttPlanner`](../examples/desks.rs) · `desks-plan` | `GanttPlanner::new(tasks)?` takes `PlanTask::new(label,start,days).after(index)`. Day offsets and task indices start at zero. Use `with_calendar` for dates. Drag bars, ends or the round link grip on the selected task. Toggle critical outlines and connectors in settings. Up and Down select a task. Left and Right move it by one day. Hold Shift to resize the finish or Alt to resize the start. A screen reader announces the selected task’s start date and duration. L then Enter links, M opens settings. Read `tasks()` after rescheduling. |
| Inspect nested JSON and search folded values | [`JsonInspector`](../examples/desks.rs) · `desks-inspect` | `JsonInspector::parse(text)?`, `pointer()` for the selected JSON Pointer. Ctrl+F searches folded values, G advances, Ctrl+Shift+C copies the path. Drag to select lines. `update(text)?` preserves selection and shows the previous value beside each change. |
| Calculate cells and ranges | [`FormulaSheet`](../examples/desks.rs) · `desks-sheetcalc` | `FormulaSheet::new(rows)`, `rows()` for source and `result(row,col)` for display. Use A1 references, parentheses, arithmetic, `SUM`, `COUNT`, `MIN`, `MAX` or `AVERAGE` over a range. Enter edits, Tab completes a function. Drag the corner to fill relative references, use $ to fix a row or column. General display rounds to two decimals unless you use `with_number_formatter`. Formulas keep full precision. Style zero-based rows with `with_heading_row(0)` and `with_total_row(9)`. M opens formats. Ctrl+Z undoes a paste or fill. |
| Reassign shifts across people and days | [`ShiftBoard`](../examples/desks.rs) · `desks-shifts` | `ShiftBoard::new(people,days,rows)` takes `HH:MM-HH:MM Role` or blanks. Set `with_open`, `with_targets` and `with_rest`. Drag the shift or its right grip. Roles get palette indices in source order. Override one with `with_role_color("Desk", 3)`. Enter picks and places, E edits, Shift+arrows resize, D switches days and weeks. Read `shifts()`. |
| Explore grouped subtotals and source records | [`PivotTable`](../examples/desks.rs) · `desks-pivot` | `PivotTable::from_records(headers,rows)` accepts raw records. Drag fields into Rows, Columns or Values, or use arrows and Enter. Select a header to sort. Select a value for `drill_indices()`. M changes the statistic, heat shading or row totals. Totals include all contributing records and support drill-through. `with_row_totals(false)` starts without them. `with_number_formatter` customizes aggregate display. |

### Data Visualization & Agent Activity
| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Sparkline w/ scrub | `Sparkline` | `Sparkline::new(values).with_goal(v)` |
| Stat KPI card | `StatTile` | `StatTile::new("Coverage", "84 km").with_delta(16.4)` |
| Loads side by side, such as processor cores | `Bars` | `Bars::new(vec![0.4, 0.9]).with_label("Cores")`. Each value is a load from 0 to 1, colored when it gets high. For numbers with names take `BarChart` |
| Progress / segmented bar | `ProgressBar`, `Meter` | `ProgressBar::new(62.0, 100.0)`, `Meter::new(0.62).with_label("Compute").with_value("62%")` |
| Ring / dual ring gauge | `RingGauge`, `DualRing`, `ProgressRing` | `RingGauge::new(0.72).with_readout("72%")`, `DualRing::new(0.88, 0.54)`, `ProgressRing::new(None)` |
| Heatmap / Uptime / Timeline | `Heatmap`, `UptimeStrip`, `Timeline` | Keyboard-navigable, WCAG-verified. A heatmap accumulates trackpad movement until a whole cell has passed and lets the surrounding page scroll at the edge. |
| Loading placeholders | `Skeleton`, `SkeletonText` | Calm shimmer respecting `motion.reduced` |
| Agent status & activity | `StatusDot`, `StatusPill`, `ActivityRail`, `AgentCard` | `ActivityState::{Idle, Queued, Working, NeedsInput, Done, Failed}` |
| Follow an activity stream | [`LogView`](../examples/gallery/log_view.rs) | `append` new arrivals, `set_records` after a filter or expiry. Scrolling away pauses. `take_action` reports a detail or copy request with its key. |

### Conversations & Agent Work
Guide: [agents.md](site/agents.md).

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Transcript that follows new text | `Conversation` | `Conversation::new().with_empty_state(title, message)`, `push(message)`, `message_mut(index)`. It stays at the bottom until the person scrolls up, then offers Jump to latest |
| One entry of a transcript | `Message` | `Message::user("...")`, `Message::assistant("...")`, `Message::assistant_streaming()` with `push_token` and `finish_stream`, `with_attachments`, `with_actions` |
| Copy, retry, rate or react to a message | `MessageActions` | `MessageActions::standard()`, `with_branches(2, 3)`, `with_reactions`, `take_event()` |
| Answer that arrives word by word | `StreamingText` | `StreamingText::streaming()`, `push(chunk)`, `finish()`, `take_activated_link()` |
| Message box with attachments, model and send | `Composer` | `Composer::new(ComposerStyle::Command)`, `with_options`, `add_attachment`, `set_generating(true)`, `take_action()` |
| First questions to ask | `Suggestions` | `Suggestions::new(["Plan a route"])`, `take_selected()` |
| How long a model should think | `ReasoningEffort` | `ReasoningEffort::standard().with_selected("high")`, `selected()`, `take_changed()` |
| Room left in the context | `ContextUsage` | `ContextUsage::new(12_400, 200_000).with_breakdown(parts)`, `set_used`. Near the limit an icon and a word say so |
| Numbered source inside an answer | `InlineCitation` | `InlineCitation::new(1, citation)` shows its card on hover or focus, `take_activated()` gives the address |
| Every source of an answer | `Sources` | `Sources::new(citations).with_expanded(true)`, `take_activated()` |
| File, table or picture an agent made | `ArtifactCard` | `ArtifactCard::code(title, language, source)`, `markdown`, `table`, `image`, `take_actions()` |
| Work given to another agent | `Subagent` | `Subagent::new("Mira", "Checks the timetable", ActivityState::Working)`, `with_summary`, `push_tool_call`, `set_state` |
| Face for an agent without a picture | `AgentAvatar` | `AgentAvatar::new("mira").with_status(ActivityState::Working)`. The same seed always draws the same face |
| Sign that something is going on | `ActivityIndicator` | `ActivityIndicator::new(style).with_label("Reading").with_animation(true)`, `set_active` |
| Pointer that shows where an agent acts | `AgentPointer` | `AgentPointer::new("Mira")`, `move_to(position, theme)`, `click(theme)`. Positions are fractions of the surface below |
| Passed and failed tests | `TestResults` | `TestResults::new(suites)`, `set_filter`, `take_open_request()` |
| Error with the calls that led to it | `StackTrace` | `StackTrace::parse(text)`, `with_internal_shown(true)`, `take_open_request()` |
| Talk with an agent | `VoiceSession` | `VoiceSession::new().with_mode(mode)`, `set_agent_state`, `set_level`, `push_caption`, `take_events()` |

### Calendars & Scheduling
See `examples/schedule.rs`.

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Month that stays on the page | `Calendar` | `Calendar::new().with_date(date).with_events(dates)`, `date()`, `cursor()` |
| Month with its appointments | `EventMonth` | `EventMonth::new(date)`, `set_segments(segments)`, `set_today`, `take_action()` |
| Day and week schedules | `TimeGrid` | `TimeGrid::new(days)` and `set_segments(events)` use local minutes. Call `set_gap(date, 120..180)` for a clock jump from 02:00 to 03:00, or `set_gap(date, 0..0)` to clear that date. The app validates `take_intent()` before saving. |
| Time of day | `TimeField` | `TimeField::new(formats).with_step(5)`, `set_time(minute)`, `take_commit()`. A date and a time zone stay with the app |
| Who is free at a proposed time | `BusyRows` | `BusyRows::new(540..1080)`, `set_rows(rows)`, `take_person()`. A missing answer stays unknown |

### Characters & Reactions

Little figures that act out what agents do, and the marks people leave on what they say. All are vector parts in theme colors, tinted from the agent's name like `AgentAvatar`. Guide with tested examples: [characters.md](site/characters.md). They tick only while something moves: an idle one rests after twelve seconds, and with reduced motion each state is one still picture. The state is always in words too. See `examples/companions.rs` and the gallery's `characters` section.

| Need | Use | Notes |
| :--- | :--- | :--- |
| One agent's character | `Companion` | `set_state(CompanionState::{Idle, Listening, Thinking, Working, Speaking, Waiting, Happy, Confused, Sorry, Asleep})`, `look_at`, `set_level` for the voice, `take_petted`; six `Species` by name or `with_species` |
| It says something and offers answers | `CompanionBubble` | `say` for whole text, `with_text` for words already said, `begin`/`push`/`finish` for a stream; `with_answers`, `take_answer`. Plain text, not Markdown |
| Several agents and who gives what to whom | `CompanionCrew` | `CrewMember`, `set_state`, `hand_off(from, to, what)`; `take_event` gives `CrewEvent::{Selected, Opened, Arrived}` |
| A character on the edge of a composer or field | `CompanionPeek::new(name, child)` | `set_state`, `set_ducked`, `set_eyes_covered` for secrets. Takes no Tab stop; the child keeps its events and id |
| Put a reaction on a message | `ReactionPicker` | `with_count`, `set_counts`, `take_change` (reaction, added, where) |
| Show that somebody reacted | `ReactionBurst::new(child)` | `burst(reaction, at, seed)` with `ReactionChange::at`; `burst_from` also announces the person |
| A goal is reached | `Celebration` | Plays once and ends in its still form; `settled()` for an earlier goal, `with_agent`, `with_action` |
| Agent confidence, unknown confidence or load | `MoodMeter` | `MoodScale::{Confidence, Load}`, `set_value(0.0..=1.0)`, optional `MoodReason`s. Use `MoodMeter::unknown`, `reading()` and `clear_reading()` for missing data |

### Working with AI Models
All of them treat text from a model as untrusted, queue what the person did (`while let Some(event) = widget.take_event()`, or the method named below), and keep still under `motion.reduced`. See `examples/ai_workbench.rs` (`--widget <name>`) and the guide with tested examples, [ai-widgets.md](site/ai-widgets.md).

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| One-time approval | `Confirmation` | `Confirmation::new(title, detail).with_always_allowed(false).with_autofocus(true)` keeps Deny first. Consume `take_decision()` once per card. See [review](../examples/assistant_review.rs). |
| Two to four answers side by side | `ResponseCompare` | `ResponseCompare::new(vec![ComparedAnswer::new("a", "Swift 3")])`, `with_blind(true)`, `push_text` while it streams, `set_state`, `CompareEvent::{Voted, Stop, Retry}` |
| How sure a model was of each word | `TokenView` | `TokenView::new(vec![ScoredToken::new("Paris", 0.92)])`, `with_branching(true)` for `TokenEvent` |
| Prompt with variables to fill in | `PromptTemplate` | `PromptTemplate::new("Write to {{name}}")` `.with_variable(PromptVariable::new("name"))`, `problem(name)`, `rendered()`, `take_submitted()` |
| Browse agent memory, inspect what an answer used and retry without a saved fact | `MemoryList` | `MemoryList::new(vec![MemoryEntry::new("food", "Eats no nuts")])`, `with_answer(text, ids)`, `take_retry_without()`, `set_answer`, `retry_failed`, `MemoryEvent::{Pinned, Edited, Forgotten}`. Forgetting can be undone for 8 s |
| A picture being generated | `ImageGeneration` | `ImageGeneration::new(prompt)`, `set_state`, `set_progress`, `set_preview`, `finish(images)`, `with_pictures(images)` for a saved one, `ImageGenerationEvent` |
| Test cases by models | `EvalBoard` | `EvalBoard::new(["Swift 3"]).with_cases(cases)`, `EvalScore::new(0.81).with_interval(0.74, 0.88).with_baseline(0.9)` |
| Agent handoffs, parallel work and missing contributions at a join | `HandoffGraph` | `HandoffGraph::new(agents, handoffs)`, `with_join(recipient, contributors)`, `set_agent`, `set_handoff_state`, `take_opened()` |
| What an agent did on a screen | `ComputerSteps` | `ComputerSteps::new(vec![ComputerStep::new(StepAction::Open("...".into()))])`, `push` while it runs, `ComputerStepsEvent::{Stop, Selected}` |
| Follow a live plan, new and dropped steps | `Plan` | `Plan::new("Survey").with_steps(steps)`, `revise(steps, reason)`, `set_step_state(index, state)`, `set_stopped(reason)` |
| Preview context window eviction and pinned tokens | `ContextMap` | `ContextMap::new(limit, parts).with_reserve(tokens)`, `ContextPart::new(name, tokens).pinned()` |
| Find blocked and overlapping tool calls | `ToolWaterfall` | `ToolWaterfall::new(spans)`, `ToolSpan::new(name, start_ms, elapsed_ms, state).under(index)`, `set_wait`, `set_error`, `set_stopped`, `update` |
| Take over paused agent work or hand it back | `HandoffCard` | `HandoffCard::new(agent, task).with_next(question)`, `take_request()`, `resolve(result)` |
| Track input and output tokens and cost per turn | `UsageStream` | `UsageStream::new(turns)`, `UsageTurn::new(name, input, output, price)`, `total_micros()` |
| Replay a voice conversation at an interruption | `VoiceTurns` | `VoiceTurns::new(turns)`, `VoiceTurn::person(start, duration, text).interrupting()`, `take_seek()` |
| Trace a sentence to evidence and cited passages | `RetrievalView` | `RetrievalView::new(query, vec![Passage::new("1", "Handbook", "...")])`, `PassageUse::{Found, Read, Used}`, `with_claim(sentence, [1])`, `RetrievalEvent` |
| Remaining quota | `QuotaWindow` | `set_usage(32, Some(50))`, `set_reset("in 3 hours · 16:00", ResetState::Current)`. Report stale or elapsed readings until fresh data arrives. |
| Spend against a limit | `CostMeter` | `CostMeter::new("June", 200.0)`, `outlook()`, `CostEvent::{ChangeLimit, StopAtLimit}` |
| Tool outcome | `ToolCall` | `with_icon(icon).with_summary(target)` keeps the target distinct. Use `set_not_run(reason)` for skipped work and `is_open()` to reveal a related diff. `set_state` clears the reason. |
| Tools and their permissions | `ToolCatalog` | `ToolCatalog::new(vec![CatalogTool::new("mail.send", "Mail", "Send mail")])`, `ToolPermission::{Allow, Ask, Block}`, `ToolCatalogEvent` |

### Voice & Sound
They open no microphone and play nothing: feed them, and take what the person asked for. Guide with tested examples: [voice.md](site/voice.md). See `examples/voice.rs` and the gallery's `voice` section.

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| What a voice agent is doing | `Orb` | `Orb::new().with_size(OrbSize::Xl).with_style(OrbStyle::{Silk, Liquid, Threads, Dust})`, `set_state(OrbState::{Offline, Connecting, Idle, Listening, Thinking, Speaking, Muted, Error})`, `hear(&spectrum)` or `set_level(0.0..=1.0)`, `with_tint(OrbTint)` |
| Loudness and frequency bands from samples | `media::Spectrum` | `Spectrum::new(rate)`, `push(&[f32])`, `push_i16`, `level()`, `bands()`; `media::peaks(samples, count)` for a whole recording |
| A microphone or a voice, live | `Waveform` | `Waveform::new().with_style(WaveformStyle::{Bars, Mirrored, Line, Circular})`, `hear(&spectrum)` or `set_level`, `set_paused` |
| A recording to play and seek in | `SoundTrack` | `SoundTrack::new(peaks, length)`, `take_event()` gives `SoundTrackEvent::{Play, Pause, Seek}` for a `media::Player`, `follow(&player.status())` |
| Record a message | `RecordButton` | `with_mode(RecordMode::{Either, Toggle, Hold})`, `with_limit`, `RecordEvent::{Started, Stopped(length), Cancelled}` |
| Captions word by word | `LiveCaptions` | `LiveCaptions::new([CaptionWord::new("Low", 0, 240)])`, `push`, `set_time`, `take_seek()` |

### Places & Scenes
Guide: [scenes.md](site/scenes.md). See `examples/scenes.rs`.

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Weather and hourly forecast | `WeatherPanel` | `WeatherPanel::new([Forecast::new("High Fell", 17, 12, Sky::Rain)])`, `with_unit`, `select`, `take_changed` |
| Compare local dates and clock faces across time zones | `WorldClock` | `WorldClock::new`, `select`, `current`, `take_changed` |
| Check sunrise, sunset and the hours of daylight | `DaylightPanel` | `DaylightPanel::new`, `select`, `current`, `take_changed` |
| Compare high and low tide times and heights | `TideChart` | `TideChart::new`, `select`, `current`, `take_changed` |
| Grow a habit garden from seven daily totals | `HabitGarden` | `HabitGarden::new`, `select`, `current`, `take_changed` |
| Seek by chapter in a podcast or audiobook | `EpisodePlayer` | `SoundTrack::with_chapters`, `Chapter::new`, `follow`, `take_event` |
| Choose a photo edit and compare it with the original | `PhotoPicker` | `PhotoPicker::new`, `select`, `current`, `take_changed` |
| Choose seats in a coach, cinema, hall or plane | `SeatPicker` | `SeatPicker::new`, `with_front`, `with_windows`, `without_aisle`, `with_party_size`, `with_details`, `select`, `selected`, `set_taken`, `take_changed` |
| Follow live sports scores, the game clock and the lead | `Scoreboard` | `Scoreboard::new`, `select`, `current`, `take_changed` |

### Charts

Guide: [charts.md](site/charts.md).

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| [Goal bars and remaining shortfalls](site/charts.md#goals) | `SeriesChart` | `SeriesChart::goals(title, rows).most_behind_first()` |
| [Funnel · Which stage loses the most people?](site/charts.md#funnel) | `SeriesChart` | `SeriesChart::funnel("Visits", [("Viewed", 200), ("Applied", 75)])` |
| [Period comparison · Which values rose or fell, and by how much?](site/charts.md#period-comparison) | `SeriesChart` | `SeriesChart::periods("Visits", ["May", "June"], [("Mill", 475., 870.)])` |
| [Shared cursor · Did several series peak at the same time?](site/charts.md#shared-cursor) | `SeriesChart` | `SeriesChart::trends("Visits", [("Mill", vec![6., 15., 9.])])` |
| [Flows · Where does each group send its share?](site/charts.md#flows) | `SeriesChart` | `SeriesChart::flows("Trips", [("Hill", "Port", 145.)])` |
| [Box plot · Which groups have the widest spread around the median?](site/charts.md#box-plot) | `SeriesChart` | `SeriesChart::box_plot("Minutes", [("Lunch", vec![6., 10., 17., 22., 28.])])` |
| [Waterfall · How did gains and losses change the balance?](site/charts.md#waterfall) | `SeriesChart` | `SeriesChart::waterfall("Stock", 350., [("Delivery", 280.), ("Orders", -145.)])` |

### Glance Cards
One subject in three real layouts: small (160 by 160), medium (340 by 160) and large (340 by 360). `with_size(GlanceSize::Small)` picks one, or the rectangle does. `set_state(GlanceState::{Live, Stale, Offline, Missing})` with your words shows how far a reading can be trusted. Guide: [glance.md](site/glance.md). The [live views](site/glance-watch.md) put controls directly on the drawings in `examples/glance_watch.rs`. See `examples/glance_travel.rs`, `examples/glance_home.rs` and `examples/glance_body.rs`.

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Directions turn by turn on a drawn map | `Navigation` | `Navigation::new(StreetMap::new(streets), route).with_steps(steps)`, `set_progress(meters)` with every position, `set_speed`, `set_summary`, `with_heading_up(true)`, `take_preview()` |
| Speed with the limit, the last minutes and the trip | `SpeedTrip` | `SpeedTrip::new(120.)`, `set_speed`, `set_limit(Some((50., "Limit 50".into())))`, `set_trace(speeds)`, `set_trip("12.4 km", "32 min")`, `is_over()`, `take_reset()` |
| A flight: the time until the next thing, how far it is, gate and seat | `FlightCard` | `FlightCard::new(("Fern Bay", "14:05"), ("North Tor", "17:40"))`, `set_headline("24 min", "until boarding")`, `set_progress(0.6)`, `with_facts([("Gate", "B12")])`, `set_fact("Gate", "C4")`, `with_reminder(name, on)`, `take_reminder()` |
| A parcel, a meal or a ride on its way to your door | `ArrivalCard` | `ArrivalCard::new(map, route).with_vehicle(ArrivalVehicle::Van)`, `set_progress(meters)`, `set_headline("8 min", "arrives 10:42")`, `with_stages(["Packed", "On its way", "Delivered"], 1)`, `set_stage`, `with_person(name, about)`, `with_actions([(IconName::Chat, "Message")])`, `take_action()` |
| A compass, the way to a place, or a direction to hold | `CompassCard` | `CompassCard::new(312.)`, `set_heading(degrees)`, `with_target(6., "Lake hut", "1.2 km")`, `set_held(Some(330.))`, `held()`, `take_change()`, `turn()`, `with_position("840 m")`, `with_words(CompassWords)` |
| The way of a run, a ride or a hike with its heights | `TrackCard` | `TrackCard::new(way.map(\|p\| TrackPoint::new(east, south, height)))`, `set_track(points)`, `distance()`, `with_headline("8.4 km", "Two hills round")`, `with_facts([("Climb", "187 m")])`, `with_view(degrees)`, `looked_at()`, `look_at(Some(3100.))` |
| The weather at a glance, with the sky and the hours ahead | `WeatherCard` | `WeatherCard::new([Forecast::new("Fern Bay", 16, 18.5, Sky::Clear)])`, `set_hours(hours)`, `with_unit(TemperatureUnit::Celsius)`, `looked_at()`, `look_at(Some(3))`, `with_words(WeatherWords)` |
| Say when to leave for the next bus or train | `DepartureCard` | `DepartureCard::new(600., 6., [LineDeparture::new("7", "Harbor", 618).with_delay(2)])`, `set_now(minutes)`, `set_walk(minutes)`, `set_departures(list)`, `with_platform_change(true)`, `with_cancelled`, `with_last`, `with_stops(names, Some(1.4))`, `leave_in()`, `is_on_my_way()`, `take_change()`, `with_words(DepartureWords)` |
| Ride a train or metro and get off at the right stop | `TrainRide` | `TrainRide::new("Line 4", [RideStop::new("Harbor").with_minute(842)])`, `set_at(1.5)` in stops, `set_now(minute)`, `set_delay(Some(4))`, `set_stage(RideStage::{Riding, Standing, Held(words)})`, `with_kind(RideKind::Tunnel)`, `take_exit()`, `take_wake()` |
| See what is still ahead on a hike, along its real heights | `MountainHike` | `MountainHike::new("Eagle ridge", [(km, height)])`, `with_stops([HikeStop::new(HikeKind::Hut, "Fern hut", 10.6)])`, `set_walked(km)`, `set_warning(words)`, `with_pace(1.2)`, `time_left()`, `climb_left()`, `looked_at()` |
| Set the temperature of a room | `Thermostat` | `Thermostat::new("Hall", 21.5).with_now(19.)`, `with_range(60., 86., 1.)`, `with_activity(ClimateActivity::Heating)`, `with_mode`, `with_plan([ClimatePeriod::new(1350, 17., "Night")], minute)`, `take_change()` |
| Switch, dim and tint a lamp | `RoomLight` | `RoomLight::new("Desk", 70.).with_kelvin(2700., [2200., 6500.])`, `with_scenes([LightScene::new("Reading", 80.)])`, `set_on`, `set_level`, `take_changes()` |
| See where the power of a house comes from and goes to | `HomeEnergy` | `HomeEnergy::new("Home", EnergyReading::new(1.3).with_solar(4.2).with_battery(82., 1.8).with_grid(-1.1))`, `with_time(minute)`, `with_day([(minute, reading)])`, `set_reading`, `looked_at()` |
| Watch and steer how a car charges | `CarCharge` | `CarCharge::new("Family car", 62.).with_plug(CarPlug::Charging)`, `with_power("11 kW")`, `with_range("248 km")`, `with_ready(minute)`, `with_limit(80., [50., 100.])`, `set_level`, `take_change()` |
| See how good the air is and what is in it | `AirQuality` | `AirQuality::new("Bedroom", 42.).with_scale([AirBand::new("Good", 50.)])`, `with_parts([AirPart::new("Fine dust", "8 µg/m³", 0.2)])`, `with_advice`, `with_purifier(false)`, `set_value`, `take_purifier_change()` |
| See how long a washing machine or an oven still takes | `HomeAppliance` | `HomeAppliance::new(ApplianceKind::Oven, "Oven").with_run(ApplianceRun::Running)`, `with_program([("Bake", 35.)])`, `with_left(18.)`, `with_ready(minute)`, `with_fact("200°", "Heat")`, `with_more_time(5.)`, `set_left`, `set_run`, `take_change()` |
| Make an espresso: weight, time, pressure and recipes | `EspressoShot` | `EspressoShot::new("Kitchen", [ShotRecipe::new("Espresso", 36.)])`, `set_stage(EspressoStage::{Off, Heating(0.4), Ready, Brewing, Done, Fault(words)})`, `set_shot(seconds, grams)`, `set_pressure(Some(9.1))`, `with_water("93°")`, `take_change()` for `EspressoChange::{SwitchOn, Brew, Recipe}` |
| See where a robot vacuum was, choose rooms and send it | `RobotVacuum` | `RobotVacuum::new("Robot", [CleanRoom::new("Kitchen", Rect::new(0., 0., 4., 3.))])` in meters, `with_doors`, `with_dock`, `go_to(place)` for each report, `set_done(area, minutes)`, `set_battery`, `set_stage(VacuumStage::Cleaning)`, `take_change()` for `VacuumChange::{Clean(rooms), Pause, GoOn, GoHome}` |
| See whether a door is locked, and lock or unlock it | `DoorLock` | `DoorLock::new("Front door", LockState::Locked)`, `with_since(minute)`, `with_open(false)`, `with_log([LockEntry::new(minute, "Ada locked")])`, `with_hold(900.)`, `set_lock` with what the lock reports, `take_change()` |
| Show on a card what plays, pause it and skip | `NowPlaying` (with a file or a stream of your own: `MediaPlayer`, `SoundTrack`) | `NowPlaying::new(PlayingTrack::new("Low Tide", "Paper Harbour").with_length(length).with_peaks(media::peaks(&samples, 120)).with_cover(image))`, `with_liked(true)`, `follow(&player_status)` or `set_playing`, `set_position`, `set_track`, `take_change()` |
| See how full the batteries of several devices are | `DeviceBatteries` | `DeviceBatteries::new([DeviceBattery::new(DeviceShape::Phone, "Phone", 82.).with_charging(true).with_note("Full at 7:10")])`, `with_away("2 h ago")`, `with_low(20.)`, `set_devices`, `lowest()`, `take_chosen()` |
| A heart rate with live beats, hours of the day and zones | `HeartRate` | `HeartRate::new(72)`, `with_zones([HeartZone::new("Easy", 70, 95)])`, `with_resting`, `with_day`, `beat(832.)`, `set_bpm`, `selected_hour()` |
| Goals of the day as rings, with the days before | `ActivityRings` | `ActivityRings::new([ActivityGoal::new("Move", 412., 520.).with_unit("kcal")])`, `with_days`, `set_value`, `take_changed()` |
| A night with its phases of sleep | `SleepNight` | `SleepNight::new(23 * 60 + 12, [(SleepStage::Light, 24), (SleepStage::Deep, 48)])`, `set_night`, `asleep()`, `minutes(stage)`, `selected()` |
| A workout in progress with a goal, a break and splits | `WorkoutCard` | `WorkoutCard::new("Evening run", seconds)`, `with_measures([WorkoutMeasure::new("Distance", "5.24", "km")])`, `with_goal("of 8 km", 0.65)`, `with_splits`, `set_elapsed`, `set_done`, `take_action()` |
| Interval training with hard parts and rests | `IntervalTraining` | `IntervalTraining::rounds("Sprints", 8, ("Sprint", s(40)), ("Rest", s(20)))` or `new(name, [IntervalPart::new("Warm up", s(180), Effort::Easy)])`, `set_running(true)`, `take_events()` for `IntervalEvent::{Running, Part, Finished}` to play a sound, `set_elapsed` after sleep. It counts by itself |
| Rowing with pace, rate, power and the force of each stroke | `RowingCard` | `RowingCard::new().with_goal(5000.)`, `set_distance(meters)`, `set_pace(Some(time_for_500_m))`, `set_rate`, `set_power(Some(184.))`, `set_stroke(forces)`, `take_paused()` |
| A guide for calm breathing | `BreathingGuide` | `BreathingGuide::new([BreathPattern::new("Calm", [4., 1., 6., 1.])], 6)`, `start()`, `stop()`, `choose(1)`, `phase()`, `take_event()` |
| Water through the day, with amounts to add | `WaterDay` | `WaterDay::new(2000.).with_drinks([(490, 250.)])`, `with_amounts([200., 300.])`, `with_format`, `set_drinks`, `total()`, `take_action()` |
| Medicines due today | `DosesToday` | `DosesToday::new([MedicineDose::new(8 * 60, "Vitamin D", "1 tablet")])`, `with_now(minutes)`, `set_now`, `set_taken(index, true)`, `next()`, `take_changed()` |
| A reading of the body beside its usual range | `VitalReading` | `VitalReading::new("Temperature", 36.7, "°C").with_usual(36.2, 37.1)`, `with_points([VitalPoint::new("Mon", "Monday", 36.5)])`, `with_format`, `set_value`, `place()`, `selected()` |
| Steps of the day with a goal | `StepsToday` | `StepsToday::new(8000).with_hours(7, [320, 1450, 90])`, `with_facts([("Distance", "1.3", "km")])`, `with_format`, `set_hours`, `total()`, `selected()` |
| Run several timers at once, add a minute, pause and clear them | `TimerCard` | `TimerCard::new([NamedTimer::new("Pasta", length).with_left(left)])`, `set_timers` with the true times, `take_change()` for `TimerChange::{Minute, Running, Cleared}` with the place in the list. It counts by itself and makes no sound |
| Show the next alarm and the sleep that is left, skip it once or snooze | `AlarmCard` | `AlarmCard::new(NextAlarm::new(minute, left).named("Work days").with_bedtime(1380))` or `None`, `set_stage(AlarmStage::Ringing)` when yours rings, `take_change()` for `AlarmChange::{Skip, Snooze, Stop}`. It never rings by itself |
| See day and night at several places, who can be called now or a few hours later | `WorldHours` | `WorldHours::new(unix_now(), [LocalClock::new("Home", &zone, now).with_call_window(480, 1320)])`, the first place is the person's own, `set_now`, `set_shift(seconds)`, `shown()`, `reachable()`, `places()` |
| Show the time until the next meeting, when to leave, what overlaps and the rest of the day | `NextMeeting` | `NextMeeting::new(minute_of_day, meetings)` takes the `Meeting`s of `Agenda` for today, `with_travel(id, length)`, `set_now`, `set_meetings`, `current()`, `take_action()` for `MeetingAction::{Join, Route}` with the id |
| Explore science and machines by touch | `Orrery`, `FourStroke`, `WindTurbine`, `Seismograph`, `Microscope`, `DiveTank`, `Clockwork`, `BridgeCrane`, `ElectronShells`, `GlassPrism` | `WindTurbine::new(9)`, `value()`, `take_change()`, `kilowatts()`. [Gestures and models](site/glance-science.md), `examples/glance_science.rs` |
| Aim, follow a player or choose a night out | `PoolTable`, `DartBoard`, `BowlingLane`, `ClimbingWall`, `RaceCircuit`, `FootballPitch`, `PrizeClaw`, `FireworkShow`, `FishingLake`, `WineCellar` | `DartBoard::new(301)`, `value()`, `take_move()`, `points()`. [Moves and feeds](site/glance-play.md), `examples/glance_play.rs` |
| Plan a night: pull bedtime and the time to get up on a dial of 24 hours | `BedtimeDial` | `BedtimeDial::new("Weekdays", 1365, 420).with_goal(480).with_now(minute)`, `take_change()` for `[bed, up]` in minutes of the day, `set_night`, `length()`. Guide to all twelve cards for daily life: [glance-daily.md](site/glance-daily.md), an app from them: `examples/gallery/day.rs` |
| Keep readings of the blood pressure over the ranges of your app | `PressureLog` | `PressureLog::new(name, [PressureReading::new(118., 76., "Today, 7:40").with_pulse(62.)]).with_ranges(60.0..=80., 90.0..=120.)`, `take_add()`, `set_readings`, `shown()`. Draws data and does not diagnose |
| Show the days of a cycle, what is expected, and notes for each day | `CycleRing` | `CycleRing::new("Cycle", 28, 12).with_phases([CyclePhase::new("Period", 1..=5, 7)]).with_notes(["Tired"])`, `take_changes()` for `(day, note, on)`, `set_note`, `set_today`. `CyclePhase::expected()` for what your app works out. Predicts nothing |
| Keep a diary of moods with reasons | `MoodDay` | `MoodDay::new("Sunday").with_days([("Sat", Some(0.9))]).with_reasons(["Sleep"])`, `take_entry()` for `MoodEntry { mood, reasons }`, `set_mood` |
| Show which muscles worked, on a body from both sides | `MuscleMap` | `MuscleMap::new("This week").with_load(Muscle::Quads, 0.7, "Yesterday")`, `add_load`, `load`, `shown()` |
| Write down the day of a baby or a pet with one tap | `CareDay` | `CareDay::new("Mia", [CareKind::new("Sleep", CareSign::Sleep, 6).lasting()]).with_now(minute).with_entries([CareEntry::between(0, -270, 95)])`, `take_events()` for `CareEvent::{Now, Began, Ended}`, `entries()`, `set_now` once a minute |
| Hold something level | `SpiritLevel` | `SpiritLevel::new("Shelf").with_tolerance(0.3)`, `set_tilt([right, near])` in degrees from your sensor, `take_level()`, `is_level()`, `set_zero` |
| Brew coffee by hand along a recipe, with or without a scale | `PourOver` | `PourOver::new(name, 165., [PourStep::new("Bloom", 0., 12., 50.)])`, `set_running`, `set_poured(Some(grams))`, `take_events()` for `PourEvent::{Running, Pour, Finished}`. It counts by itself and makes no sound |
| Work out the plates on a barbell and tick off the sets | `BarbellLoad` | `BarbellLoad::new("Back squat", 82.5).with_sets([5, 5, 5])`, `with_bar(45., [45., 25.])`, `side()`, `take_events()` for `BarbellEvent::{Weight, Set}` |
| Look back at the kilometers of a run with its hills | `RunSplits` | `RunSplits::new(name, start, [RunSplit::new(seconds, height)])`, `with_length(0.4)` for the last part, `shown()`, `distance()` |
| Keep the beat, tap or pull the tempo | `Metronome` | `Metronome::new(name, 96).with_bar(3)`, `set_running`, `take_beats()` after each tick for `MetronomeBeat { number, first, late }`, `take_change()` for a new tempo |
| Tune an instrument | `PitchTuner` | `PitchTuner::new("Guitar").with_strings(TunerString::guitar())`, `set_pitch(Some(hertz))` from your microphone, `note()`, `cents()`, `take_right()` |
| Let people arrange cards on a grid: move, resize, take off, bring back | `GlanceBoard` | `GlanceBoard::new([BoardCard::new("water", "Water", WaterDay::new(2000.))])`, `set_editing(true)`, `take_change()`, `arrangement()`, `arrange(&places)`, `add("water")`, `undo()`, `with_shelf(false)`. See [the guide](site/glance-board.md) and `examples/home_screen.rs` |
| Show a price with the shape of its day, a holding, a closed market or delayed data | `TickerCard` | `TickerCard::new(name, price_of_yesterday).with_day([(minute, price)]).with_holding(12.0).with_delay("15 min late")`, `push(minute, price)`, `set_stage(MarketStage::Closed(words))`, `price()`, `looked_at()`, formats in `TickerWords` |
| Show a market's candles with its live order book, and what a large order would cost | `OrderBook` | `OrderBook::new("Copper", [PriceCandle::new(open, high, low, close)])`, `set_book(buyers, sellers)` as `(price, size)`, `set_price`, `push_candle`, `quote(50.)` gives a `BookQuote`, `looked_at()`, `set_closed("Opens at 9:00")`. It never trades. |
| Show what may be spent until payday, for each day and after the bills | `BudgetCard` | `BudgetCard::new(balance, days).with_planned(50.0).with_bills([ComingBill::new("Rent", 620.0, 4)])`, `set_balance(balance, days)`, `free()`, `a_day()`, `tried()`, currency in `BudgetWords::money` |
| Show the days to something that matters, growing nearer | `CountdownCard` | `CountdownCard::new(today, [BigDay::new("Island", date).with_kind(BigDayKind::Holiday).since(start)])`, `set_today` when a day begins, `days_left()` |
| Show a match before it starts, live, in a break or finished | `ScoreCard` | `ScoreCard::new(MatchScore::new("2nd half", "Harbor", 2, "Ridge", 1))`, `set_phase(MatchPhase::{Before(time), Live, Break, Finished})`, `set_score`, `set_progress(0.7)`, `add_moment(MatchMoment::new(side, part, "61'", who))` |
| Which house plant is thirsty, and water it | `PlantCare` | `PlantCare::new([HousePlant::new("Fern", PlantKind::Fern, 16.).with_range(30., 70.).with_next("Today")])`, `set_moisture(index, Some(61.))`, `take_watered()`, `shown()` |
| Planets, the moon and a space station tonight | `SkyTonight` | `SkyTonight::new(dusk, dawn, [SkyObject::new(SkyKind::Station, "Space station", from, to).with_note("West to north")])` in minutes of the day, `set_now(minute)` each minute, `set_clouds(Some(0.3))`, `next()`, `looked_at()` |
| Follow a 3D print, make it wait or go on | `PrintJob` | `PrintJob::new("Vase", layers).with_shape(PrintShape::{Vase, Pawn, Bowl, Outline(widths)})`, `with_color(1)`, `set_layer`, `set_left(Some(48))`, `set_heat("215°", "60°")`, `set_stage(PrintStage::Printing)`, `take_change()` |
| Drum pads for fingers and keys with a loop | `DrumPads` | `DrumPads::new("Studio", [DrumPad::new("Kick", 1).with_steps([0, 8])]).with_tempo(96.)`, play a sample for each of `take_hits()` after events and ticks, `hit(pad)`, `set_playing`, `set_recording`, `take_changed()`, `steps(pad)`. It makes no sound |
| Play silent instruments and edit sound | `PatchSynth`, `Turntable`, `LoopStation`, `GraphicEq`, `TapeDeck`, `GuitarChords`, `Theremin`, `Kalimba`, `AmpEnvelope`, `FifthsWheel` | Read `take_changed()` after input and supply the audio clock. [Making music](site/music.md) and `examples/music.rs` |
| Speed, wind, heading and depth of a sailing boat | `SailingCard` | `SailingCard::new("Blue Heron", 6.2).with_wind(angle_from_bow, speed).with_heading(215.).with_depth(8.4, least)`, `set_*`, `set_stage(SailStage::Anchored)`, `is_shallow()`, `take_marked()` |
| Look after an aquarium: water values, food and lamp | `Aquarium` | `Aquarium::new("Living room", [(FishKind::Tetra, 7)])`, `with_temperature(25.4, [23., 27.])`, `set_values([WaterValue::new("pH", 7.1, [6.5, 7.5])])`, `is_well()`, `take_feed()`, `take_lamp()` |
| A chess clock with the position on its board | `ChessClock` | `ChessClock::new(["Ada", "Lin"], time).with_increment(time)`, `set_position(fen, Some("e2e4"))`, `set_running(true)`, `press()`, `set_left(ChessSide::White, time)`, `take_event()` for `ChessEvent::{Pressed, Paused, Resumed, TimeUp}` |
| A release pipeline that a person launches with a lever | `ReleaseLaunch` | `ReleaseLaunch::new("Website 2.4", ["Build", "Test"])`, `set_step(0, StepState::{Waiting, Running, Done, Failed})`, `is_ready()`, `take_launch()`, `take_again()`, `set_stage(LaunchStage::Live)` |
| A rack of servers whose lamps flicker as they work, the one in trouble first | `ServerRack` | `ServerRack::new("Rack 4", [RackUnit::new(RackKind::Server, "web-1").with_load(0.4).with_state(RackState::Warning(words)).with_fact("52 °C", "Heat")])`, `set_units(all)`, `shown()`, `running()` |
| Review aurora forecasts | `AuroraCard` | `AuroraCard::new(title, readings)` with one `AuroraForecast` per entry, `with_clouds(percentages)` |
| Compare ski lifts, wait times and snow | `SkiArea` | `SkiArea::new(title, readings)` with one `SkiLift` per entry, `take_position()` |
| Check the distances to the green and pin | `GolfHole` | `GolfHole::new(title, readings)` with one `Approach` per entry, `with_clubs(bag)`, `take_target()` |
| Compare honey, frames and bee traffic | `BeeHive` | `BeeHive::new(title, readings)` with one `HiveCheck` per entry, `with_frames(notes)`, `frame()` |
| Replay bank and pitch from a flight | `FlightHorizon` | `FlightHorizon::new(title, readings)` with one `Attitude` per entry, `attitude()` |
| Compare aperture, shutter and exposure | `ExposureMeter` | `ExposureMeter::new(title, readings)` with one `Exposure` per entry, `with_histogram(bins)` |
| Tune between FM stations | `RadioDial` | `RadioDial::new(title, readings)` with one `Station` per entry, `set_readings(readings)`, `take_change()` |
| Replay rain over a range grid | `WeatherRadar` | `WeatherRadar::new(title, readings)` with one `RadarScan` per entry, `set_readings(readings)`, `take_change()` |
| Watch elevators by landing and direction | `ElevatorCard` | `ElevatorCard::new(title, readings)` with one `LiftCar` per entry, `with_floors(floors)`, `take_floor()` |
| Find a parcel in a locker bank | `ParcelLocker` | `ParcelLocker::new(title, readings)` with one `LockerPickup` per entry, `take_code()`, `set_open(open)` |
| See scores and lit bumpers | `PinballBoard` | `PinballBoard::new(title, readings)` with one `PinballScore` per entry, `set_readings(readings)`, `take_change()` |
| Review pairs of dice and their totals | `DiceTable` | `DiceTable::new(title, readings)` with one `DiceThrow` per entry, `set_readings(readings)`, `take_change()` |
| Compare pool sets by lane and stroke | `SwimSession` | `SwimSession::new(title, sets)` with one `SwimSet` per effort. Supply completed lengths, lap percentage and a style key per stroke |
| Inspect a garden watering schedule | `IrrigationPlan` | `IrrigationPlan::new(title, zones)` with a `WateringZone` polygon, moisture and schedule per bed |
| Compare a firing with its target | `KilnCurve` | `KilnCurve::new(title, samples)` with `KilnSample` in elapsed minutes and °C. Use `actual: None` for planned points and `select(now_index)` for the cursor |
| Follow a two-colour knitting chart | `KnitGuide` | `KnitGuide::new(title, rows)` with `KnitRow` from the bottom up, `worked` stitches and optional repeat width |
| Practise a word and reveal its meaning | `DailyWord` | `DailyWord::new(language, words)` with this week’s `StudyWord` entries, today first, including pronunciation and streak |
| Check parking time and find the car | `ParkingSession` | `ParkingSession::new(garage, spots)` with `ParkingSpot` and optional `ParkingPlan`. Handle `take_extend()` and `take_find()`. [Field notes](site/glance-field.md) and `examples/glance_field.rs` cover all six |
| Track a starter against its feeding height | `StarterRise` | `StarterRise::new(now, readings)` with elapsed minutes and `StarterSample`. [Little worlds](site/glance-worlds.md) |
| Review a fire by flue temperature and flame height | `Hearth` | `Hearth::new(now, readings)` with `HearthSample`. Supply the target with `with_flue_range(low, high)` and an optional reminder with `set_refuel_at(Some(minute))`. |
| Check chicks and unhatched eggs | `NestBox` | `NestBox::new(now, readings)` with `NestCheck` |
| Count flashes at dusk | `Fireflies` | `Fireflies::new(now, readings)` with `FlashCount` |
| Follow a plume and tremors | `Volcano` | `Volcano::new(now, readings)` with `PlumeCheck` |
| Watch butterflies emerge | `ButterflyHouse` | `ButterflyHouse::new(now, readings)` with `ButterflyCount` |
| Follow a parcel through its stops | `ParcelRoute` | `ParcelRoute::new(report)`, `update(report)`. [Live reports](site/glance-updates.md) |
| Read a tide trace and surf window | `TideSurf` | `TideSurf::new(report)`, `update(report)`. [Live reports](site/glance-updates.md) |
| Check the approach to a golf green | `GolfApproach` | `GolfApproach::new(report)`, `update(report)`. [Live reports](site/glance-updates.md) |
| Monitor a greenhouse and its vents | `Greenhouse` | `Greenhouse::new(report)`, `update(report)`. [Live reports](site/glance-updates.md) |
| Tare a scale and weigh recipe ingredients | `KitchenScale` | `KitchenScale::new(report)`, `update(report)`. [Live reports](site/glance-updates.md) |
| Spot a stalled printer among active jobs | `PrinterFarm` | `PrinterFarm::new(report)`, `update(report)`. [Live reports](site/glance-updates.md) |
| Compare wind and gusts with a kite or sail window | `KiteWind` | `KiteWind::new(report)`, `update(report)`. [Live reports](site/glance-updates.md) |
| Watch a chess game and its evaluation | `ChessGame` | `ChessGame::new(report)`, `update(report)`. [Live reports](site/glance-updates.md) |
| Your own subject in the same frame | `GlanceCard` | `begin(bounds, ctx)` returns the size, `part(key, place, ctx)` moves a part between sizes, `paint_card`, `push_clip(open_area(..))`, `paint_picture`, `paint_words`, `advance` on a tick |

### Living Figures

Guide: [figures.md](site/figures.md). See `examples/figures.rs`.

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| A number that rolls to its new value | `AnimatedNumber` | `AnimatedNumber::new(1204.5).with_decimals(2).with_prefix("$")`, `set_value`, `with_announcements(true)` |
| [Stacked bars](../examples/stacked_bars.rs) | `BarChart` | `BarChart::grouped(names, parts).with_stacked(true)`. Supply parts, e.g. 8 delivered and 2 failed. Read `active_total()` and `active_segment()`. Incomplete stacks have no total. |
| Bars with a name and a number each, also in groups and below zero | `BarChart` | `BarChart::new([("May", 1430), ("June", 1512)]).with_label("Loans")`, `BarChart::grouped(names, [("2025", vec![18.2, 24.5])])`, `with_format`, `set_bars`, `take_pressed()` |
| Every day of a year by how busy it was | `ActivityCalendar` | `ActivityCalendar::new(last_day, counts)`, `with_unit("commit", "commits")`, `take_pressed()` |
| A dial with zones and a goal | `Gauge` | `Gauge::new(min, max, value)`, `with_zones([GaugeZone::new(70., "Normal", ZoneTone::Good)])`, `with_goal` |
| Light round whatever is being worked on | `GlowFrame::new(child)` | `set_active(true)`, `with_status("Summarizing")` |

### Parts of an App
Guide: [parts.md](site/parts.md). See `examples/parts.rs` and the booking app in `examples/gallery/parts/booking.rs`.

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| [Turn, section and pick a 3D model](site/scene3d.md) | `Scene3d` | `Scene3d::new("Model")`, `set_mesh`, `set_cut`, `pick`, `anchor`, `handle` |
| A map to move, with pins, a route and where the person is | `MapView` | `MapView::new(MapPlace::new(lat, lon), zoom).with_pins([MapPin::new(id, place, name).with_text("$61")])`, `with_tiles(19)` and `take_tiles()`, `set_tile`, `fail_tile`, or `with_streets` without a connection, `with_page_scrolling(true)` inside a page, `take_event()` |
| A bottom sheet: a list pulled up over a map or a picture, beside it on a wide window | `PullUpSheet` | `PullUpSheet::new(behind, pane).with_stops([SheetStop::Height(108.), SheetStop::Part(0.55), SheetStop::Full])`, `set_stop`, `take_change()` |
| A carousel: a row of things that goes on sideways | `Shelf` | `Shelf::new("Stay by the water").with_item_width(210.).push(card)`, `with_action("Show all")`, `take_action()` |
| Something chosen by its pictures | `PictureCard` | `PictureCard::new(title).with_pictures([CardPicture::Ready(picture)])`, `with_price`, `with_rating`, `with_saved(false)`, `with_sold_out`, `with_layout(PictureLayout::Row)`, `was_opened()`, `take_saved()` |
| A day and a free time | `SlotPicker` | `SlotPicker::new([SlotDay::new(date, [SlotTime::new(9, 0)]), SlotDay::loading(date)])`, `with_waiting_list()`, `selected()`, `take_change()`, `take_load()` then `set_slots` or `set_failed` |
| Color, size and what is left | `VariantPicker` | `VariantPicker::new([VariantGroup::of("Size", ["S", "M"])]).with_stock(\|at\| at != [0])`, `selected()`, `is_available()`, `take_change()` |
| The cart of a shop, with undo and a total | `Basket` | `Basket::new([BasketItem::new(id, name, cents).with_count(1, 9)]).with_extra("Delivery", 490).with_checkout("Check out")`, `total()`, `take_change()`, `take_checkout()` |
| A payment card | `PaymentField` | `PaymentField::new().with_name()`, `check()` shows what is missing and goes there, `take_complete()`, `take_submit()`, `clear()` afterwards |
| The words of a song while it plays | `SyncedLyrics` | `SyncedLyrics::new(LyricLine::from_lrc(file))`, `set_position`, `set_playing(true)`, `take_seek()` |
| A house to turn, with lamps in its rooms | `HouseModel` | `HouseModel::new([HouseFloor::new(name, [HouseRoom::new(id, name, (x, y, wide, deep))])])`, `set_light(id, level)`, `take_event()` |
| A ticket whose stub is torn off at the door | `TearTicket` | `TearTicket::new(title).with_fact("Date", "Fri").with_stub("Admit one").with_code(address)`, `take_torn()`, `set_state(TicketState::Used(when))` |

### Interactive 3D views

Use [Scene3d](site/scene3d.md) for an orthographic viewport with shared meshes, stable object IDs, CPU picking and anchored controls. See `examples/scene3d.rs` for the desktop sample and `examples/scene3d_web.rs` for its browser entry point.

### Creative Tools
Guide: [creative.md](site/creative.md). See `examples/craft.rs` and the film studio in `examples/gallery/craft/film.rs`. Each has `undo`, `redo`, `can_undo` and `can_redo`.

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| A video editor: cut, trim and move clips of film, titles and sound | `VideoTimeline` | `VideoTimeline::new([TimelineTrack::new("Film", TrackKind::Picture, [TimelineClip::new(id, name, start, length).with_source(from, whole)])])`, `set_position`, `take_change()`, `clip_at(position)`, `source_at`, `split()`, `missing_pictures()` then `set_pictures` |
| An audio mixer: faders, meters, pan, mute and solo | `MixerDesk` | `MixerDesk::new([MixerChannel::new("Voice").with_level(-2.).with_pan(0.3)])`, `gains(channel)` for your player, `set_levels(&measured)`, `take_change()` |
| Notes on a grid, as a MIDI editor or sequencer has them | `PianoRoll` | `PianoRoll::new([RollNote::new(60, 0., 1.)]).with_length(16.).with_scale(0, steps).with_tempo(96.)`, `take_started()` while it plays, `take_change()` |
| Crop, straighten, turn and compare a photo | `PhotoStage` | `PhotoStage::new(photo)`, `set_mode(PhotoMode::Crop)`, `set_look(look)`, `crop()`, `result(Some(2000))` |
| Exposure, contrast, warmth and other dials of a photo filter | `AdjustStrip` | `AdjustStrip::photo(&PhotoLook::default())`, `photo_look()`, `take_change()`, or `AdjustStrip::new([Adjustment::new("Bass")])`. `PhotoLook::apply(&picture)` works alone |
| How bright and dark a picture is | `ToneHistogram` | `ToneHistogram::new(&picture)`, `set_picture`, `lost()` |
| Color grading: tint shadows, midtones and highlights | `GradingWheels` | `GradingWheels::new(Grade { shadows: GradeTone::new(214., 0.4), ..Grade::default() })`, `grade()`, `take_change()`, `PhotoLook::with_grade` |
| Keyframes and easing: values that change over time | `CurveEditor` | `CurveEditor::new(6., [CurveTrack::new("Height", [CurveKey::new(0., 0.), CurveKey::new(2., 80.)]).with_range(0., 100.)])`, `sample(track, time)`, `set_position`, `take_change()` |
| A workflow of nodes and connections | `NodeFlow` | `NodeFlow::new([FlowNode::new(id, title, at).with_inputs(["In"]).with_outputs(["Yes", "No"])]).with_wires([FlowWire::new(from, to)])`, `set_running(true)`, `tidy()`, `take_change()` |
| Draw and paint with pen pressure, on layers | `SketchPad` | `SketchPad::new(800., 560.).with_layers([SketchLayer::new(name, strokes)])`, `layers()`, `picture(scale)`, `take_change()` |
| A sticker, badge or emblem with words around it | `StickerMaker` | `StickerMaker::new(Sticker { top: "OLD MILL".into(), ..Sticker::default() })`, `sticker().picture(1024)`, `take_change()` |
| A pot of clay that turns and is shaped with a finger | `PotteryWheel` | `PotteryWheel::new(Pot::new(PotStart::Vase).with_glaze(0.7, 1., 2))`, `pot().walls()`, `set_tool(PotTool::Glaze)`, `take_change()` |

### Fields for More Than Text
Guide: [fields.md](site/fields.md). See `examples/fields.rs`.

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Labels, people, addresses as tags | `TagInput` | `TagInput::new(["design"])`, `with_suggestions`, `with_check(fn)`, `tags()`, `take_changed()` |
| Editable recipients | `TagInput` | `with_tokenizer(recipient_tokens)` respects quotes and escapes. Use `with_edit_on_backspace(true)`, `take_edit()` and `invalid_reason(index)`. Check `commit_draft()` for remaining input. See [people](../examples/people.rs). |
| Directory choices | `IdentityToken` | `TagInput::with_identities` keeps the visible label separate from the submitted value. Use `accept` for a suggestion, `resolve` for a raw tag and `reconcile` after a directory refresh. Review `unresolved()` before submitting. |
| A code from a message | `CodeInput` | `CodeInput::new(6).with_groups_of(3)`, `take_completed()`, `set_error` |
| A number that is typed or stepped | `NumberField` | `NumberField::new(min, max, value)`, `with_step(0.5)`, `with_unit("kg")`, `with_decimals(2)`, `value()`, `take_changed()` |
| A rating, or an average | `StarRating` | `StarRating::new(3.5).with_halves(true)`, `with_read_only(true)`, `take_changed()` |
| Record or clear a keyboard shortcut | `ShortcutRecorder` | `ShortcutRecorder::new(action, binding)`, `with_suggestions`, `take_changed()` |
| Review and edit permissions by role | `PermissionMatrix` | `PermissionMatrix::new(roles, actions)`, `with_grant`, `with_lock`, `granted` |
| Build nested All or Any conditions for table filters and conditional form fields | `QueryBuilder` | `QueryBuilder::new(fields).with_value(rule)`, `value()`, `summary()`, `is_valid()`, `matches()`, `undo()`. See [Making and choosing](site/studio.md#querybuilder). |
| Set a repeating event or reminder | `RepeatEditor` | `RepeatEditor::new().with_start(start).with_rule(rule)`, `RepeatRule::dates`, `RepeatEnd::Until`, `summary()` |
| Group scheduling and free times | `Availability` | `Availability::new(day, &[]).with_people(calendars)`, `with_duration`, `take_selection()` |
| From and to on a scale, trim audio or video at named cues | `RangeSlider` | `RangeSlider::new(min, max, low, high)`, `with_histogram`, `with_named_markers`, `with_kept_length`, `with_min_gap`, `range()` |
| A value along a line that is not straight: a trail, a river, a track | `PathSlider` | `PathSlider::new(min, max, value).with_path("M0 40C30 0 60 80 90 20")` or `with_points(points)`, `with_stops([(4.4, "Lake hut")])`, `with_done(1.6)`, `with_step`, `with_format`, `value()`, `stop()`, `take_changed()` |
| A decision that nobody makes by accident, without a question after it | `PullLever` | `PullLever::new("Publish").with_hint("Pull it all the way").with_done("Published")`, `with_danger(true)`, `take_pulled()`, `set_thrown(false)` when it can be used again |
| First and last day | `DateRangePicker` | `with_presets([("Last 7 days", DateRange::new(a, b))])`, `with_limits`, `range()` |
| Up to eight commands round the pointer | `CommandDial::new(child, items)` | `DialItem::new("copy", "Copy", IconName::Copy)`, `take_action()`, `open()`. While `is_open()`, send it events first and paint it last |

### Messages, Tours & Boards
Guide: [guides.md](site/guides.md). See `examples/guides.rs`.

| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Aligned messages with cards and receipts | `MessageBubble` | `MessageBubble::new(BubbleSide::Incoming, body).with_header(author).with_quote(reply).with_footer(receipt).with_actions(actions)`. Set `with_group(BubbleGroup::Last)` to omit repeated identity. `with_marked(true)` marks the message a quote or a search led to. See [messages](../examples/messages.rs). |
| Draft and received attachments | `AttachmentTray` | Give each `AttachmentItem` a stable ID, optional size and thumbnail. Set `with_actions` for Preview, Save, Reveal or Remove. Apply `take_event()` to the matching draft and refresh with `set_items`. |
| Searchable emoji and symbol catalog | `SymbolGrid` | Supply `SymbolItem::new(id, glyph, name, group).with_aliases(names)`. Use `set_group`, `set_recent`, `show_recent` and `take_picked`. Give the page one `Scrollable` for long catalogs. |
| Reactions with people and counts | `ReactionStrip` | Supply `ReactionItem::new(id, glyph, count, mine).with_participants(names)`. `take_toggle()` returns the ID and desired state. Reconcile success or rejection with `set_counts`. |
| Jobs and transfers with actions | `OperationRow` | Set `set_state`, `set_progress(done, total)`, `set_detail` and `set_actions`. After handling `take_action()`, acknowledge with `set_pending(false)`. Only state changes are live announcements. |
| Messages with an undo, above a window | `ToastStack::new(root)` | `push(Toast::new("Archived").with_id("m1").with_action("Undo"))`, `Toast::working` then `update(id, toast)`, `ToastEvent::{Action, Closed}`. `with_clear(Insets)` keeps messages off a bar above or below |
| A tour of a window | `GuidedTour::new(root, steps)` | `TourStep::new(title, text).at("label of a widget")`, `start()`, `take_ended()` |
| The steps of a longer task | `Stepper` | `Stepper::new([Step::new("Cart")])`, `advance`, `back`, `set_error`, `with_vertical(true)`, `take_chosen()` |
| Cards that move between columns | `KanbanBoard` | `KanbanColumn::new(id, title).with_cards(..).with_limit(2)`, `take_move()`, `take_opened()` |
| Two pictures of the same thing | `CompareSlider` | `CompareSlider::new(before, after).with_labels("Raw", "Edited")` |

### Canvas layers, blur, civil time and routing

| Need | API |
|---|---|
| Rotated / faded / scaled group of drawing | `canvas.draw_layer(bounds, Transform2D::rotate_about(angle, pivot), opacity, \|c\| ...)`, `draw_rotated`, `draw_with_opacity`; blit a `Pixmap` with `draw_pixmap`, `draw_pixmap_rotated`, `draw_pixmap_transformed`. Moving, uniform fading and scaling stay on the GPU and reuse the layer's texture while its content is unchanged; rotation, mirroring, dashed strokes and pixmap blits repaint the whole window on the CPU. Assert `HeadlessHost::pixel_reading_call()` is `None` for screens that must stay smooth |
| Widget subtree into a `Pixmap` (drag preview, fade) | `render_widget(&widget, bounds, ctx, scale)` / `render_to_pixmap(bounds, scale, \|c\| ...)`, then blit; `pixmap.canvas_at(origin)` paints window coordinates into a small pixmap |
| Scrim / frosted surface | `canvas.blur_backdrop(rect, radii, radius)`, `canvas.draw_frosted(rect, radii, radius, tint)`, `pixmap.blur(radius)`; cost is independent of radius and of `motion.reduced` |
| Dashed outline | `canvas.stroke_dashed_rounded_rect(rect, radii, width, color, dash, gap)` |
| Wrapped, centered text | `canvas.draw_text_centered(...)`, `canvas.draw_text_wrapped(text, rect, &WrappedText::new(..).centered())`, `measure_wrapped(...)` |
| Embedded editor | `TextEditor::new().with_frameless(true)`, `set_placeholder`, `content_height()` |
| Heading as selectable text | `RichText::new(spans).with_font_size(theme.type_scale.heading)` / `.with_scale(f)` |
| Container event routing | `Router<K>::route(container_id, &mut [RouteItem], event, ctx)` |
| Dates and times a person reads or types | `locale::follow_system()` once at startup, then `locale::current().date(..)`, `clock(..)`, `time_range(..)`, `short_date(..)`, `week()`, `parse_date(..)`, `Formats::parse_time(..)`; tests use `locale::scoped(Formats::for_tag("en-GB"))`. Keep ISO for files, logs and protocols. Text kept between frames must be rebuilt when `locale::revision()` changes |
| Local time and dates | `civil::local_time_zone()`, `civil::local_time_zone_name()`, `civil::TimeZone::named("Europe/Paris")`, `civil::scoped_time_zone` in tests, `civil::local_utc_offset(unix)`, `civil::TimeZone::parse_tzif`, `CivilDateTime::from_unix(..)`, `format_relative_day`, `format_age` |
| Installed fonts and a user-chosen family | `font::installed_families()` (names + faces), `font::set_family(FontRole::Ui, Some("Inter"))`, `FontRole::Mono` for `Terminal` / `CodeBlock`, `None` restores defaults, `font::apply_settings(&FontSettings { ui, mono })`; then `handle.request_redraw()`. Missing glyphs fall back to the built-in faces; `FontWeight::Bold`, `font::with_text_style(role, FontStyle::Italic, ..)`, `Canvas::draw_text_styled` |
| A document's own fonts | `font::load_named_family("Georgia")` on a worker, then measure and draw inside `font::with_family(id, FontStyle::Normal, \|\| ..)`. `font::metrics(size, weight)` gives ascent, descent, line gap and x-height; `font::with_letter_spacing(px, \|\| ..)` inside it spreads letters. `font::load_system_text_family(size)` with `font::system_text_spacing(size)` is the macOS system font as a browser shows it |
| Custom title bar | `WindowConfig::desktop(..).with_chrome(WindowChrome::custom(40.).with_controls_side(ControlsSide::Left).with_controls_style(ControlsStyle::Circles).with_title_bar_color(Some(c)))` (a custom bar gets the whole window, no outer padding), draw it with `TitleBar::new(title, chrome, handle.clone())`, change it live with `handle.set_chrome(..)`, `handle.set_title(..)`, `handle.request_control(WindowControl::Minimize)`. Per-platform behaviour: `platform::chrome` module docs. Headless: `host.title()`, `host.chrome()`, `host.take_control_requests()` after `pump_wakes()` |
| Read pixels of the presented frame (eyedropper) | `handle.set_frame_capture(true)`, then `handle.read_pixel(pos)` / `handle.last_frame()`; `HeadlessHost::read_pixel` / `last_frame`; `Canvas::read_pixel`, `Pixmap::read_logical` |
| Host-grade child processes | `PtyCommand::new("/bin/sh").args(["-c", "..."]).cwd(d).env(k, v).size(120, 40)`; `NativePty::spawn_command(&cmd, Some(waker))` (`PosixPty` / Windows `ConPty`); `pid()`, `signal_group(PtySignal::Term \| Int \| Kill)`, `exit_status()`, `wait_exit(t)`, `try_read()` / `wait_output(t)` (bounded queue, backpressure, never drops), waker fires on output and exit |
| Find processes again after a restart | `proctable::find_by_marker("MYAPP_TAG", value)`, `proctable::list(Some(var))`, `listening_ports_of(pid)`, `capabilities()` says what the OS hides (SIP binaries and other users are `Marker::Unreadable`; Windows has no argv/cwd/env). `origins()?.unrelated(pid, ancestor)` rules out strangers among the unreadable ones |
| Shut down cleanly on Ctrl+C / SIGTERM / SIGHUP / console close | `signals::install()?.recv()` or `recv_timeout(d)` from a loop or reader thread (self-pipe on Unix, condvar on Windows; nothing polls); `Signal::Interrupt \| Terminate \| Hangup \| Break \| Close \| Logoff \| Shutdown` |
| One process, not its group | `process::signal_process(pid, GroupSignal::Term)` (Unix), `terminate_process(pid)` (all), `group_alive(pgid)`, `process_group_members(pgid)`, `assign_to_kill_on_close_job(pid)` (Windows job, no-op on Unix); `ProcessInfo::start_time_ms` with the pid identifies a process across pid reuse |
| Process that outlives the app | `DaemonDir::new(dir)?.spawn("name", DaemonCommand::new(exe).inherit(fd), timeout)`; the daemon calls `daemon::publish_endpoint(&Endpoint::Unix(path))`; later `dir.find("name")` and `dir.connect("name")` |
| Watch a folder tree | `Watcher::new(root, Duration::from_millis(150), window_sink(&handle))`; widgets decode `WatchEvent::from_event(&ev)`; `rescan` means re-read the tree |
| Open the first window sooner | `rusty_gui::prepare_window()` as the first line of `main`, before the application loads its state (macOS compiles the Metal programs meanwhile) |
| Remember settings until the next start | `platform::saved::read("my-app", "dark")`, `saved::write("my-app", "dark", "yes")?`, `saved::rows_to_text` and `text_to_rows` for a list, `saved::folder("my-app")` for files of your own. A file on a computer or phone, `localStorage` in a browser |
| Read text aloud | `let speaker = Speaker::new(window_sink(&handle))` (`platform::speech`), `speaker.speak(&spoken_text(markdown), None, 1.)`, `stop()`, `speaking()`, `readiness()`, `voices()`; widgets decode `SpeechEvent::from_event(&ev)`: `Ready`, `NoVoice`, `Started`, `Range`, `Finished`, `Stopped`, `Failed`. macOS, Windows and Linux; elsewhere `NoVoice`. Tests: `Speaker::fake(voices, sink)`. See [Read aloud](site/read-aloud.md) |
| Build an own app for browsers | `platform::web::main(env!("CARGO_MANIFEST_DIR"), "Title")` in `src/bin/web.rs`, then `cargo run --bin web -- --serve`. See [mount an application](PORTABLE.md#mount-an-application) |
| Wake a window from any thread | `let h = WindowHandle::new(); run_window(config.with_handle(h.clone()), w)`; then `h.wake()`, `h.request_redraw()`, `h.post_user_event(tag, data)`, `h.post_event(ev)`, `h.waker()` (an `Arc<dyn Fn() + Send + Sync>`); widgets receive `Event::Wake` / `Event::User`. Headless: `host.handle()` + `host.pump_wakes()` |
| Non-blocking file dialogs | `FileDialog::new().pick_file_async(&handle)` -> `DialogRequestId`; result arrives as `Event::FileDialog(FileDialogEvent { request, outcome })`; `pick_*_channel(Some(&handle))` returns a `Receiver` instead |
| Animation discovered in layout | `fn wants_tick(&self) -> bool` on `Widget` (default `false`); hosts poll it after every layout pass; containers forward to children |
| Pointer timestamp and kind | `event.pointer_info()` inside `handle_event` -> `PointerInfo { time_ms, kind: Mouse \| Touch \| Pen }`; tests: `HeadlessHost::dispatch_pointer(&ev, info)` |
| Clipboard images | `clipboard.read_image()` / `write_image(&png_bytes)` |
| Own hit-testing and selection on styled text | `TextLayout::styled(text, size, weight, wrap, limit, &[StyleRun::new(range, weight)])`, `hit_test`, `caret_rect`, `selection_rects`, `selection_on_lines`, `pieces`. For the handles, magnifier and menu of a phone: `TextLayout::mark(selection, origin, clip, editable)` or `text::mark_selection(anchor, head, clip, editable)` while painting. See [scripts from right to left](#hebrew-arabic-and-other-scripts-from-the-right) |
| Search highlights / external selection | `RichText::with_highlights([Highlight::new(range).active()])`, `set_selection(range)`, `plain_text()`, `text_layout()` |

### Pictures in a backdrop shader

Between `begin_backdrop` and `begin_foreground`, offer one scene with
`canvas.backdrop_textured_scene(&scene, rect, seconds, &[&painting, &map])`.
Use a stable id per program. Append one `texture2d<float>` after `time` in
`scene_pixel` for each input, in order. RGBA is straight, row zero at the top.
The window keeps the current inputs on Metal until replacement or resource release.
Use the same immutable images each frame. At most two fit, each up to 8192 pixels per
side and together up to 64 MiB. Test with `GpuScene::render_textured_rgba`.
If the canvas returns false, draw the software image there. Browser recording takes
that path too. Stop the clock on loss of visibility and show a still for reduced motion.

On X11 and Windows use
`canvas.backdrop_gl_scene(source, rect, seconds, dark, (inputs, overlay), (strength, panes))`.
Supply a trusted static GLSL 3.30 fragment body without the version line. It writes an
opaque picture using `vec2 extent`, `float moment`, `bool dark` and optional
`sampler2D pigment, strokes`. Pass a full-window rect and a list of logical
`(Rect, CornerRadii)` pairs for widgets that show frosted glass. One pair of small
texture passes softens the same frame for all panes at a strength from 0 to 100.
Use an empty slice to skip the blur. The host loads EGL or WGL on demand and
reads back one finished backdrop for the existing compositor. Missing functions,
software drivers or rejected programs return false for immediate software paint.
An unchanged scene is reused while typing or scrolling.

### Overlays & Native Desktop

| Need | Widget / API | Notes |
|---|---|---|
| Anchored popover | `Popover<T, C>` | Collision flipping/clamping + `LayerStack` |
| Modal dialog / sheet | `Dialog`, `Sheet`, `PromptCard`, `Overlay` | Dirty-guard support, Escape/outside dismiss via `LayerStack`, smooth `open_animated(ctx)` entrances. As high as its words; `with_body_height(128.0)` keeps room for content you draw at `body_bounds()` |
| Dialog with custom actions | `Dialog::with_fitted_content` | Pass a row or column of buttons and the initial focus ID. The sheet fits the content. Use `close_dialog()` after a choice. |
| Editable modal | [`Dialog::with_form`](../examples/gallery/form_modal.rs) | Give the child and initial field ID to `with_form`. Share a layer stack with pickers. In `WindowRoot`, read `take_answer`, validate, then `close_dialog()`. Set `set_dialog_dirty(true)` to confirm discard. |
| Passive tooltip | `Tooltip` | Desktop hover + `:focus-visible`, never blocks clicks |
| Files in a desktop app and in a browser | `FileDialog::new().choose_files()` -> `Reply<Vec<PickedFile>>`, `PickedFile::read(offset, len)`, `DropPayload::into_files()`, `SaveFile::in_downloads(name, size)`, `Transfer` for parts at once, progress, cancel and another try after a lost connection |
| Native file picker | `FileDialog::new().pick_file()` / `save_file()` | macOS `NSOpenPanel`/`NSSavePanel` FFI |
| Title bar drawn by the app | `TitleBar` | `TitleBar::new("Title", WindowChrome::custom(40.), handle)`. It moves the window and leaves room for the window buttons |
| Native menu bar & tray | `install_menu_bar(&bar)`, `install_tray(&cfg)` | macOS `NSMenu`/`NSStatusItem` FFI |
| Standard menu roles, Dock menu, quit guard | `NativeMenuItem::role(MenuRole::Copy, app)`, `install_dock_menu(&menu)`, `MacWindowExecutor::set_close_guard(id, true)` | Roles go to AppKit or the focused editor; a guarded window receives `MenuAction(CLOSE_REQUESTED)` / `MenuAction(QUIT_REQUESTED)` instead of closing or terminating |

---

> Code views use `FontRole::Mono`, which defaults to a fixed-pitch system face when available. To override it, call `font::set_family(FontRole::Mono, Some("Menlo"))` with an installed fixed-pitch family at startup.

## 3. Design Token Cheatsheet (Never Hardcode Values!)

Always pull colors, radii, spacing, heights, and type sizes from `ctx.theme`:

```rust
use rusty_gui::prelude::*;

fn paint_title(canvas: &mut Canvas<'_>, area: Rect, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    let (p, s) = (&t.palette, t.spacing);
    canvas.fill_rounded_rect(area, CornerRadii::all(t.radii.lg), p.surface);
    let at = Point::new(area.x + s.s4, area.y + s.s3);
    canvas.draw_text("Title", at, t.type_scale.heading, FontWeight::SemiBold, p.text);
}
```

### Surfaces and ink

- Choose `p.bg` for the canvas, `p.surface` for a panel, `p.surface_sunken` for an inset, `p.surface_raised` or `p.surface_control` for raised details and controls, and `p.surface_overlay` for floating layers. Light mode shares two resting neutral fills. Use spacing to group nearby controls.
- Draw structural frames with `p.border` or `p.control_border(hovered)` and dividers with `p.border_subtle`. When an edge identifies an input, use `p.field_border(hovered)`. Both use `t.border_width()` at rest and on hover. Use `t.input_border_width()` and `p.focus` or `p.danger` for editing and error states.
- Use `p.text` for ordinary copy and `p.muted` for secondary copy. Use `p.accent_text` on `p.accent` and `p.accent_ink` for colored text on neutral surfaces. Back status colors (`success`, `warning`, `danger`, `info`) with an icon or a label. Use `data_color(t, index)` for data series.
- Call `theme.check_contrast()` after building or modifying a theme. Verify the final composite in `hover`, `press`, `selected` and `accent_soft` states. Keep text at 4.5:1 or better and necessary edges and focus cues at 3:1 or better.

### Layout and typography

1. Choose `t.type_scale.meta` or `label` for 12px supporting text, `copy` for 14px interface copy, `copy_lg` for 16px reading text, `heading` for 20px section titles and `display` for 26px page titles. Measure with the same weight and size used for paint.
2. Read the [spacing scale](UI-DESIGN.md#spacing-and-geometry). A dense workspace can use smaller panel insets. The separate `ctx.compact` flag calls for 44px targets and at least `s.touch_gap` (8px) between actions. Use `ctx.control_height()` for standard controls.
3. Reserve insets, end controls, badges and `count.saturating_sub(1)` gaps before measuring text. Use the same row plan for measure, layout, hit testing and paint. Wrap actions as a group. Preserve the full accessible label when a preview becomes a pill or a single-line name needs an ellipsis. See [component regressions](../tests/component_spacing.rs).
4. Use `t.radii.control()` for one-line controls so the Circle option produces full pills. Choose a panel radius from the `xs` through `xxl` scale. For inset children, use `outer_radii.inner(inset)`.
5. Expose keyboard focus with `ctx.is_focus_visible(self.id())`. Allow room for the outer ring and offset. Move focus and reveal the destination immediately. In a scrollable selector, include its group title when both fit.

### Motion and scheduling

Use `Pace::Fast.duration(&t.motion)` for local feedback or the standard wrappers for 120/180/240ms transitions. Check `t.motion.is_lively()` before extra effects. Merge system and application reductions without overwriting a saved preference. Do the same for `platform::more_contrast()` with `theme.with_more_contrast()`. Snap in-flight work to its destination for reduced motion. On reversal resume from the current sample, keep the target fixed and request ticks only for visible, unfinished work. Browser [task wakes](PORTABLE-RUNTIME.md) remain independent of animation frames.

---

## 4. Copy-Paste App Recipes

### Recipe 1: A window and its test

[`examples/hello.rs`](../examples/hello.rs) is this app with a switch for the dark theme.

```rust,no_run
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn hello() -> WindowRoot<Column> {
    let name = shared(TextBox::new().with_placeholder("Ada Lovelace"));
    let greet = shared(Button::new("Say hello").with_variant(ButtonVariant::Primary));
    let status = shared(Text::new("Type your name and press Enter."));
    let page = Column::new()
        .push(FormRow::new("Your name", name.clone()))
        .push(greet.clone())
        .push(status.clone());
    // Runs after every event: ask the controls what happened, and change what should change.
    WindowRoot::new(page).on_event(move |_, _| {
        if greet.borrow_mut().was_clicked() | name.borrow_mut().was_submitted() {
            let words = format!("Hello, {}!", name.borrow().value());
            status.borrow_mut().set_text(words);
        }
    })
}

fn main() -> Result<(), String> {
    let config = WindowConfig::desktop("Hello", 600, 320, Theme::default_dark());
    run_window(config, hello())
}

#[test]
fn it_greets() {
    let mut host = HeadlessHost::new(hello(), Theme::default_dark(), 600, 320, 2.0, false);
    host.click_on("Your name").unwrap();
    host.type_text("Ada");
    host.click_on("Say hello").unwrap();
    assert!(host.accessibility_tree().find_by_name("Hello, Ada!").is_some());
    assert!(host.audit().is_empty());
    host.render_to_png("hello.png").unwrap(); // look at it
}
```

### Recipe 2: Let people choose the theme

```rust
use rusty_gui::prelude::*;

let selector = shared(ThemeSelector::new());
let _screen = WindowRoot::new(selector.clone()).on_event(move |screen, _| {
    if selector.borrow_mut().take_changed() {
        screen.set_theme(selector.borrow().active_theme());
    }
});
```

### Recipe 3: Messages, tasks and ready controls

The controls send messages, `update` alone changes the state, and one function shows the state in the controls. It needs no widget of your own.

```rust,no_run
use rusty_gui::{platform::WindowHandle, prelude::*, runtime::{ReactiveApp, RuntimeDriver, Task}};

struct Notes { text: String, busy: bool }
enum Message { Load, Loaded(String) }

impl ReactiveApp for Notes {
    type Message = Message;
    fn new() -> (Self, Task<Message>) {
        (Self { text: "Nothing is open.".into(), busy: false }, Task::none())
    }
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Load => {
                self.busy = true;
                // Runs on another thread. What it returns is the next message.
                Task::blocking(|| {
                    let text = std::fs::read_to_string("notes.txt");
                    Message::Loaded(text.unwrap_or_else(|error| error.to_string()))
                })
            }
            Message::Loaded(text) => {
                *self = Self { text, busy: false };
                Task::none()
            }
        }
    }
}

fn main() -> Result<(), String> {
    let load = shared(Button::new("Load"));
    let text = shared(Text::new(""));
    let page = Column::new().push(load.clone()).push(text.clone());

    let button = load.clone();
    let show = move |notes: &Notes| {
        button.borrow_mut().set_disabled(notes.busy);
        text.borrow_mut().set_text(notes.text.clone());
    };
    let mut app = RuntimeDriver::<Notes>::new();
    show(app.app()); // the first picture

    let handle = WindowHandle::new();
    let waker = handle.waker();
    app.mailbox().set_wake_hook(move || waker()); // a task that is done wakes the window
    let screen = WindowRoot::new(page).on_event(move |_, event| {
        if load.borrow_mut().was_clicked() {
            app.send(Message::Load);
        }
        app.dispatch_event(event); // keys for `subscription`
        if app.drain_until_idle(16) > 0 {
            show(app.app());
        }
    });
    let config = WindowConfig::desktop("Notes", 600, 320, Theme::default_dark());
    run_window(config.with_handle(handle), screen)
}
```

[`examples/message_driven.rs`](../examples/message_driven.rs) has a field, a list and tests that wait for nothing: `RuntimeDriver::deterministic_seeded(1)` runs the tasks in the thread of the test. For an interface drawn from the state see [`examples/reactive.rs`](../examples/reactive.rs) and `src/runtime/application.rs`. In both:
- Return `Task::perform(future, Message::Loaded)` or chain sequential work with `Task::then`.
- Subscribe to timers (`Subscription::every`) or background workers (`Subscription::worker`) with automatic cancellation when the subscription leaves `subscription()`.
- Test async workflows deterministically with zero sleeps using `FakeClock` + `TestDriver`.

### Recipe 4: Pure-`std` Local AI / Daemon IPC

```rust
use rusty_gui::ipc::{HttpMethod, HttpRequest, http_request_tcp, parse_json};
use std::time::Duration;

fn health() -> Result<bool, Box<dyn std::error::Error>> {
    let req = HttpRequest::new(HttpMethod::Get, "/health");
    let res = http_request_tcp("127.0.0.1:8080", &req, Duration::from_secs(5))?;
    let json = parse_json(res.body_str()?)?;
    Ok(json.get("ready").is_some())
}
```

Also available: `WsConnection::connect_tcp` (RFC 6455 WebSocket), `http_request_unix` (Unix sockets), and `RpcClient` (NDJSON JSON-RPC integrated with `Task`).

### Recipe 5: Pure-`std` Cryptography (`rusty_gui::crypto`)

```rust
use rusty_gui::crypto::*;

fn sign_and_seal() -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut rng = OsRandom; // unix and windows; use TestRandom in tests
    let key = P256SecretKey::generate(&mut rng)?;
    let sig = key.sign(b"message"); // RFC 6979, 64-byte r||s
    assert!(key.public_key().verify(b"message", &sig));
    Ok(aes256_gcm_seal(&[0; 32], &[0; 12], b"aad", b"plaintext")?)
}
```

Provides SHA-256/512, HMAC-SHA-256, HKDF, AES-256-GCM, P-256 (ECDSA, ECDH, SPKI/raw/JWK), Ed25519 verification, base64url, hex, DEFLATE/gzip/zlib and OS randomness. Secret-dependent paths are constant time by construction; see the module docs for the exact posture. `OsRandom` uses `/dev/urandom` on Unix and `BCryptGenRandom` on Windows. Never invent a protocol on top of these without review.

### Recipe 6: HTTPS, Server-Sent Events and `wss://` (`rusty_gui::net`)

```rust
use rusty_gui::net::{HttpsClient, RedirectPolicy, Request, SseStream, WsClientConfig, connect_ws};
use rusty_gui::ipc::WsMessage;

fn talk(token: &str) -> Result<(), Box<dyn std::error::Error>> {
    let follow = RedirectPolicy::Follow { max: 5, same_host_only: false };
    let client = HttpsClient::new().with_redirects(follow);
    // The token never leaves that origin.
    let me = Request::get("https://api.example.com/v1/me")?.with_bearer(token);
    let _answer = client.send(&me)?;
    let feed = Request::get("https://db.example.com/feed.json")?;
    let mut events = SseStream::open(&client, feed, None)?;
    while let Some(event) = events.next_event()? {
        println!("{:?} {}", event.event, event.data);
    }
    let mut ws = connect_ws("wss://relay.example.com/v1/host", &WsClientConfig::default())?;
    ws.send(&WsMessage::Text("hello".into()))?;
    Ok(())
}
```

TLS comes from the operating system (Network.framework on macOS, SChannel on Windows, the system OpenSSL loaded with `dlopen` elsewhere), always verifies the chain and the host name, and fails with `TlsError::Unavailable` rather than falling back to plaintext. Everything blocks: run it on a worker. `TlsConfig::with_root_pem` adds a trust anchor for private PKI and local fakes. See `src/net/tls/mod.rs` for the backend table and failure semantics.

---

### Recipe 7: Where state lives — `Component` vs app state vs `Lazy`

| Need | Use | Why |
| --- | --- | --- |
| Data the rest of the app, other windows, tasks, persistence or tests care about | **App-level state** (`ReactiveApp` model, changed only in `update`) | Single source of truth; every change flows through a message. |
| State owned by one piece of UI and invisible to the app: expanded/collapsed, draft text, selected tab, hover preview | **`Component<S>`** (`widgets::Component`) | The child emits *local* messages `L`; `Component::view(child, \|s, l\| ..)` applies them to `S` and returns `Some(parent_msg)` to notify the app or `None` to stay local. Local updates repaint the child and bump `component.revision()`. |
| An expensive, *pure* subtree whose inputs are cheap to compare | **`Lazy<K, M>`** (`widgets::Lazy`) | Key hit ⇒ shared description **and** skipped reconcile, layout and paint (the recorded scene fragment is re-inserted). |

Rules of thumb:

- Start with app state. Reach for `Component` only when promoting the state to the model would add messages nobody else reads.
- `Lazy` is an optimization, never a state container. The key must contain *everything the subtree reads* (model fields, `Component::revision()` of local state it displays, theme-independent data). Theme, scale, compact mode, constraints, focus and pending animation are tracked by the framework and need not be in the key.
- Combine them as `component.view(lazy.view(key, build), update)`: a local update dirties the cached subtree so it repaints even though the key did not change. If the *description* shows component state, put `component.revision()` in the key instead.
- Stateful widgets inside a `Lazy` must keep the existing declarative contract: report visual change with `tree.mark_dirty(..)` (or by returning `EventStatus::Captured`) and animation with `tree.request_tick(..)`. Anything that does not is considered clean and will be reused.
- `ApplicationHost::refresh()` forces one frame that ignores all caches; `ApplicationHost::set_frame_reuse(false)` disables reuse; `reuse_stats()` / `last_frame_reuse_stats()` report reused vs recomputed subtrees (`tree::ReuseStats`).

- **Moved subtrees are reused too.** Declarative layout is origin-relative, so a `Lazy` whose siblings above it grew or shrank keeps its cached layout; when only its origin changed the recorded fragment is re-inserted *translated* (`SceneBuilder::insert_fragment_translated`; counter `ReuseStats::paints_moved`). Cached layouts are also keyed on paint invalidation, because `LayoutNode::contrast` is paint-derived data the probes read: hovering a control inside a `Lazy` re-lays out that subtree (a repaint happens anyway), an untouched subtree does neither.
- **Focus registrations and key scopes are spliced.** A reused `Lazy` hands the host its recorded focusable ids (`ReuseStats::registrations_spliced`) and replays its recorded key-scope discovery for read-only operations (`WidgetOperation::replayable`, `ReuseStats::operations_reused`). Hit testing walks the assembled layout path and needs no cache.
- **Catch silent appearance changes with verification mode.** `host.set_reuse_verification(true)` makes every `Lazy` recompute layout, paint, key scopes and focus registrations *and* compare them with what reuse would have served; differences are returned by `host.take_reuse_mismatches()` as `tree::reuse::ReuseMismatch { id, label, kind, detail }`. A mismatch means a widget changed appearance without `mark_dirty`, a tick request or a captured event. Run it in tests (see `tests/reuse_verify.rs`, which drives every gallery section); it costs a full frame, so keep it off in production.
- Paint into a recording canvas with fills, not `Canvas::clear`: a group containing a surface clear cannot be captured as a reusable fragment.

```rust,ignore
// A sketch. `tests/reuse_verify.rs` and `examples/reactive.rs` have whole ones.
let expanded = Component::new(false);          // lives beside the model
// in Application::view:
let body = self.lazy.view((self.doc_rev, expanded.revision()), || build_body());
let body = expanded.view(body, |open, local| match local {
    Local::Toggle => { *open = !*open; None }     // purely local
    Local::Save(text) => Some(Msg::Save(text)),   // forwarded to the app
});
```

### Kept panels of a window you draw yourself

`Lazy` needs a declarative tree. A host that owns its widgets and lays all of them out for every frame wraps the large ones in `Kept`:

```rust
use rusty_gui::prelude::*;

/// For every frame. `changes` counts what the panel reads from outside.
fn frame(
    panel: &mut Kept<Box<dyn Widget>>,
    changes: u64,
    place: Rect,
    canvas: &mut Canvas<'_>,
    ctx: &UiContext<'_>,
) -> LayoutNode {
    panel.set_revision(changes);
    let node = panel.layout(place, ctx); // the kept one, if nothing changed
    panel.paint(canvas, ctx); // the same drawing again, moved if it moved
    node
}
```

- It notices theme, scale, compact mode, size, visibility, focus, fonts, language, what a phone draws over the window and animations itself. Every event makes the panel anew, except ticks and pointer moves that it answered without `needs_repaint`.
- While a panel has an open overlay it lays out and draws afresh so the popup follows its trigger and fits above the keyboard.
- The revision must change with **everything the panel reads from outside**: a shared model, a channel, a clock. If you cannot name it all, let one number change with every unknown cause, so that the panel is made anew once too often and never too rarely.
- Change the widget through `edit()`, which also makes the next frame anew.
- Work that `layout` does on the side, such as reading a channel, does not happen while the layout is kept. Wake the panel with a new revision when there is something to read.
- Enter `ReuseMode { verify: true, .. }` with `reuse::ModeGuard` in the tests of your screens and check that `reuse::take_mismatches()` stays empty. See `tests/kept.rs`.

## 5. Golden Rules & Common AI Anti-Patterns

| Do This | Never Do This |
|---|---|
| `ctx.is_focus_visible(self.id())` for outer focus rings | Drawing a focus box around buttons, tabs, or charts on mouse click |
| `parent_radii.inner(inset)` for nested fills/thumbs | Using the same radius on both parent and inset child (creates uneven seams) |
| `Rect::contains_half_open(pos)` for adjacent targets | Closed `contains` on touching rows/cells (shared edge matches two targets) |
| `ctx.control_height()` & `theme.spacing.touch_gap` | Hardcoding `32.0` height (fails `compact = true` 44px touch audits!) |
| `theme.palette.*` & `data_color(theme, idx)` | Hardcoding `Color::rgb(...)` literals inside widgets |
| `font::measure_text` for vertical & horizontal centering | Guessing `+ 6.0` pixel offsets for text placement |
| `canvas.push_clip(rect)` / `pop_clip()` around text & lists | Letting long strings bleed across borders or adjacent cards |
| `EventResponse.request_tick = animating` | Polling 60fps ticks when idle |
| Return `Result` / handle `Option` safely | Calling `.unwrap()` or `.expect()` in `src/` |

---

## 5a. Developer Tools: Debug Overlay & Inspector (`rusty_gui::devtools`)

Both tools are opt-in, painted **directly into the scene after the frame** (layer `devtools::LAYER`, above every app layer) and never take part in layout, reuse or invalidation. They are styled only from theme tokens and are themselves accessible: each panel is a real `LayoutNode` tree (readable text lines, `Status` live region for the inspector) that appears in `host.accessibility_tree()` and passes `probe::audit_tree`.

| Tool | API | Keyboard |
|---|---|---|
| Debug overlay: frame time p50/p95/p99 over a rolling 120-frame window, primitives, draw calls, reuse counters (painted/reused/moved subtrees, layouts, skipped reconciles) | `host.set_debug_overlay(bool)`, `toggle_debug_overlay()`, `frame_times()`, `devtools_layout()` | `devtools::TOGGLE_DEBUG_OVERLAY` (`ctrl-shift-d`) |
| Inspector: hover/click picks the element under the pointer; shows id, role, accessible name/role/states, bounds, padding, layout constraints, reuse status and live `probe::audit_tree` findings of that subtree with each offending rect outlined and numbered | `host.set_inspector(bool)`, `toggle_inspector()`, `inspect(id)`, `inspector()`, `inspector_report() -> InspectorReport` | `devtools::TOGGLE_INSPECTOR` (`ctrl-shift-i`); while active: `↑` parent, `↓` first child, `←`/`→` sibling, `Esc` clears the selection then leaves |

Install the two default bindings with `host.install_devtools_bindings()` (it extends any bindings you already set via `set_keybindings`; `devtools::default_bindings()` returns them for custom keymaps). While the inspector is active, pointer events and the walking keys are consumed by it, so clicking never triggers the app. Findings name nodes by label, so the outlines mark every node in the subtree carrying that label. See `examples/inspector.rs` (`--snapshot out.png [--light] [--overlay]`, or run the live window) and `tests/devtools.rs`.

## 6. Verify a UI change

1. **Reproduce the failure first.** Write an interaction test and run the relevant focused checks. Keep the [UI checklist](UI-CHECKLIST.md) beside the test.

   | Concern | Test targets for `./scripts/dev.sh test` |
   | --- | --- |
   | Semantic contrast, field edges and dense spacing | `--test ui_foundations --test theme_contrast --test widget_borders` |
   | Selection, clipping, wrapping and readable labels | `--test theme_presets --test component_spacing --test gallery` |
   | Staged model selection and gallery dismissal | `--test model_picker --test gallery --example model_picker` |
   | Reversal, idle behavior and system preference changes | `--test transition --example animations` |
   | Static HTML and generated CSS | `--test site` plus the [browser checks](PORTABLE.md#site-delivery-and-validation) |

2. **Audit all four input and theme combinations.** Adapt this loop to your widget. Add independent gap and content assertions for wrapped controls, intentional overlays and clipped scroll regions.

   ```rust
   use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

   let my_view = || WindowRoot::new(Column::new().push(Button::new("Save")));
   for theme in [Theme::default_dark(), Theme::default_light()] {
       for (compact, width) in [(false, 960), (true, 320), (true, 390)] {
           let mut host = HeadlessHost::new(my_view(), theme.clone(), width, 640, 2.0, compact);
           let findings = host.audit();
           assert!(findings.is_empty(), "{width} compact={compact}: {findings:#?}");
       }
   }
   ```

3. **Render both themes at 2×.** Substitute the affected example and section. For the gallery, repeat with `--compact` and distinct output paths.

   ```sh
   ./scripts/dev.sh snapshot gallery --section themes --snapshot .private/evidence/themes-dark.png
   ./scripts/dev.sh snapshot gallery --section themes --snapshot .private/evidence/themes-light.png --light
   ```

4. **Inspect every image and exercise the interaction.** Check focus rings, scroll edges, spacing, centering, text wrapping and contrast. Verify the actual host for browser or device behavior. Run `./scripts/dev.sh check-all` before integration for formatting, lint and tests.

## Video and sound files (`rusty_gui::media`)

macOS decodes most codecs, and its player (AVFoundation) refuses many of the files they come in. Before opening one, ask `media::plan(&mut file, Decoders::of_this_computer())`. On `Plan::Rewrap`, write a playable copy with `media::rewrap` on a worker thread, pass a `stop` closure that tells when the person closed the view, and delete the copy with the player. `MediaError` displays words for the person, such as "this computer has no decoder for Theora", and `Rewrapped::left_out` names tracks that are missing in the copy. VP8, and AV1 on a Mac without a processor for it, are decoded and coded again on the way. A minute of 720p takes a few seconds, so for a view that shows how far it is use `media::rewrap_telling`. The module documentation has the table of formats. `MediaPlayer` does all of this by itself.

## Editing and the clipboard

Both `TextBox` and `TextEditor` take directional UTF-8 byte offsets in `select_bytes`
and `replace_bytes`. For replacement, pass a range in the old text and the anchor
and moving end in the new text. Equal ends leave a caret. Undo restores the original
selection and redo restores the new one. Check `EditError` for disabled fields,
composition, split characters or graphemes and single-line restrictions.
`caret()` and `set_caret()` still count characters.

For a plain message body, use `richtext::plain::render(doc, Default::default())`.
The result keeps list numbering, quotes, task states, picture descriptions and
safe destinations. Set `Options { include_links: false }` to omit destinations.
Use `Doc::plain_text()` for editor offsets. Try the `rich_editor` example with `--plain`.

For a bottom-aligned prompt use `fit_within(width, available_height, ctx)` to reserve
room for the surrounding page. Save the inner height from `take_height_change()` after
a drag or key press and restore it with `set_height_override`. A reset returns
`Some(None)`. The handle, attachments and toolbar are measured separately.

For a rich selection, `Editor::formatting_state(mark)` reports `On`, `Off` or `Mixed`.
`clear_formatting(ClearScope::Inline)` removes styles and links in one undo step.
Use `ClearScope::All` to reset text blocks too. Mentions and images survive.
With just a caret the inline command changes the style of the next word.

A separate `FormatBar` can follow a document with `sync(&editor)` and return
`take_command()` to a host. A solid underline means active, a broken one means
mixed. The paired editor disables commands while composing or reading.

Cut leaves the selection in place if the clipboard reports a failed write. In the code editor, Cut with selected text leaves unselected text at other carets alone. With no selection it cuts the current line. Pasting a single bracket or quote inserts it literally. Undo removes the paste separately from the preceding typing. What a held Backspace or Delete removed comes back with one undo.

Code editor clicks, vertical navigation and soft wraps keep accents and joined emoji together. Enter in the replacement field replaces the current match and selects the next one. All replaces every match in one undo step, even when the counter shows `10000+`. The limit applies to highlights.

## Spelling (`rusty_gui::spelling`)

A field for sentences underlines a misspelled word once the person has finished it. Say what a field is for, the rest is done by the widget and the window:

| Field | Checked |
| --- | --- |
| `TextEditor`, `RichTextEditor` | Yes, without its code blocks, inline code, links and mentions |
| `TextBox` | Only as `TextKind::Prose` (a title, a comment) or `TextKind::Message` |
| `TextKind::Code`, `Plain`, `Email`, `Address`, `Secret`, `CodeEditor`, terminals | Never |

In a checked field, paths, addresses, names of files and functions, words with digits and words in capitals are left alone. Checking starts when a field gets the keyboard, so a page of filled-in fields stays calm. The menu belongs to the window: a right click on a marked word never reaches your widget, one beside it does.

- `set_enabled(false)` turns it off for every window. Offer that in your settings.
- **macOS** and **Windows** use the checker, the languages and the learned words of the system. **Linux** uses Enchant or Hunspell when they are installed with a dictionary. Without one nothing is underlined, and `is_available()` is `Some(false)`, so that you can say how to get one.
- **Web pages and phones** have no underline. A browser does not tell a page which words are wrong, and underlines only text that it draws itself. The keyboard of a phone corrects what is typed in a field for sentences.
- Headless hosts check nothing, so a picture is the same everywhere. In a test give a checker of your own with `use_checker`, which answers at once. See `tests/spelling.rs`.
- A text widget of your own reports its words with `Semantics::with_misspelled`, and the window adds the menu.

## Input methods

In a `RichTextEditor`, composing over a selection leaves the saved document and
`take_changed()` alone until confirmation. Undo restores the original selection
and formatting together. Cancelling keeps any available Redo.

For an external completion list, leave `RichTextEditor` people empty and anchor it at
`Widget::ime_cursor_rect`. Let the input method handle Enter while `is_composing()`.
Keep the selection and `editor().revision()` with a delayed result. Check the selection
and call `try_edit_committed` with that revision. It skips stale, composing and read-only
documents. The existing `editor_mut()` still provides direct model access.

A text widget of your own handles `Event::Ime` and returns the caret from `Widget::ime_cursor_rect`. Draw `ImeEvent::Preedit` in the line, not in the document, and put the caret at `selection.end` inside it, or at the end of the text without one: the candidate window opens there. When the person clicks elsewhere or the window loses the keyboard, the host sends the marked text as a `Commit` first, so nothing half typed is lost. Do the same on `Event::FocusLost`, which also comes when Tab goes on. Only `ImeEvent::Cancel` takes the text back. For a password, call `input::set_ime_secret()` before returning the caret, so no input method sees the keys. The same code runs with `NSTextInputClient` on macOS and with IBus, Fcitx, dead keys and Compose on Linux. Try it in the `typing` example.

## Hebrew, Arabic and other scripts from the right

Every widget that shows or edits text orders mixed directions, joins Arabic letters and places vowel marks. There is nothing to switch on. A paragraph begins on the side of its first letter: `שלום Ada` on the right, `Ada שלום` on the left. Labels of buttons, tabs and rows stay where the widget puts them, and code and terminals always begin on the left. The layout of the interface is not mirrored. See `examples/right_to_left.rs`.

A string always holds the text in the order it is read and written. That is what you store, search, copy and give to a screen reader. Only the drawing has another order, so three things are different in a widget of your own:

- **Draw a line whole.** `Canvas::draw_text` and `draw_text_wrapped` do the rest. Do not cut a text and draw the parts next to each other. For parts in several colors, take `layout.pieces(line, range)`: each piece has its own `text` to draw, its `x` and its `width`.
- **A range can be seen in several places.** `selection_rects`, `selection_on_lines` and `pieces` return all of them. Do not calculate one box from the `x` of two bytes.
- **Two places for one caret.** Between two directions the caret stands at the end of one word or at the beginning of the other. Keep the whole `TextPosition` with its `affinity`, as `EditorState` does. Its `Movement::Left` and `Right` follow the eyes. Undo, Redo and cancelling composition restore the caret on the same side of the word.

`TextLayout::aligned()` puts the lines of a wrapped text on the side of their paragraph, and `align_to(width)` does it for another width. Draw such a line with `Canvas::draw_text_line`. `rusty_gui::text::bidi` has the algorithm itself.

## Desktop services (`rusty_gui::platform`)

On Linux, call `WindowHandle::open_without_focus()` before opening a window after an automatic restart. Desktops that honor the request leave the keyboard in the current app. Ordinary launches need no change. A press may arrive before the first focus event. Test that order on a new window as well as one that has lost focus.

`tray::Tray`, `badge::AppBadge`, `notify::Notifier`, `keystore::KeyStore`, `single_instance::acquire`, `opened::on_open_address` ([links to your app](site/platforms.md#links-to-your-app)), `safe_open::open_or_reveal`, `process::{kill_process_group, ExitWatch}` and the in-crate `dbus` client are std-only. Services report through an `events::EventSink<T>`; use `events::window_sink(&handle)` to receive them as `Event::User` and decode with `T::from_event(&event)` (tags `0x5247_0001` tray, `0x5247_0002` notifications, `0x5247_0003` launch requests, `0x5247_0004` watched files, `0x5247_0005` speech). Keystore and notification calls block: run them off the UI thread. On macOS keep an app's secrets in `keystore::AppSecrets`: a plain Keychain item belongs to one exact build when the app has no Apple team identifier, so every update would ask for the password again for each item (`./scripts/check-keystore-update.sh` shows it). `Tray::spawn` on macOS must run on the main thread. `AppBadge::set(count)` puts a number on the icon of the app in the Dock, the Windows taskbar or a Linux launcher that counts. Keep one for the life of the app. Tests use `Tray::fake`, `AppBadge::fake`, `Notifier::fake`, `MemoryKeyStore` and `dbus::fake::FakeBus`; tests that touch the real desktop are `#[ignore]`.

After `NotificationEvent::Activated`, immediately call `notifier.take_activation_context(&token)` with the event’s unique route token. On supporting desktops it returns the server’s one-use startup token. Give it directly to a compatible window backend. Keep it out of logs. A Wayland compositor and window backend must both support activation.

Call `platform::notify::quiet_state()` on a worker before playing an incoming alert. Apply the person’s mute choice separately. Linux services exposing the optional `Inhibited` property can report quiet mode. Reuse a connection with `quiet_state_on_bus`. Treat `Unknown` separately from `Inactive`. This observation neither requests permission nor changes an explicit sound preview.

Windows uses the current user’s [notification mode](https://learn.microsoft.com/en-us/uwp/api/windows.ui.notifications.toastnotificationmode) and [active focus session](https://learn.microsoft.com/en-us/uwp/api/windows.ui.shell.focussessionmanager). Either can report suppression. On systems missing one of the observations, an inconclusive reading is `Unknown`. See [the desktop example](../examples/desktop_services.rs).

Notifications in a macOS app bundle need the person's permission. The first `Notifier::notify` asks once and waits for the answer; read, request or open the settings for it with `permissions` and `Permission::Notifications`. Treat `NotifyError::Denied` as final and keep an in-app list. Create the `Notifier` in the app process only, on or after the window's first frame: a daemon or tool from the same bundle gets `Unavailable`. macOS lets no app in a temporary folder notify, so test one elsewhere with `scripts/check-macos-notifications.sh`. Use `with_banner_in_front(true)` for a banner while the app is in front, `with_tag` to replace, and `withdraw(token)` once the person has read the message in the app.

Use `platform::helper::run` on a worker for a Unix tool that may wait for a person. A normal quit ends it even during launch. If the application is killed, the tool keeps its own time limit. To check that a tool ended, arm `process::ExitWatch` before asking the application to quit. Signal zero can still find an exited process until it is reaped.

System services (`platform::power`, `idle`, `metrics`, `permissions`) are std-only and blocking: call them from a worker thread, never the UI thread. Hold a `power::KeepAwake` for as long as the machine must stay up and drop it to release. `KeepAwake::acquire_lid` is the separate hold for a closed lid, which only Linux grants. `power::supply()` tells whether the computer runs on its battery and what is left in it, `power::saving()` whether it is asked to save energy. `power::wait_through_sleep` is over when the computer wakes, if its time has passed: every other wait stands still during the sleep. `idle::idle_time()` is a point query. `metrics::Sampler` keeps the previous sample, so CPU, network, disk and per-process rates are `None` on its first call; a reading the OS cannot give is `None`, never zero, and `Machine::unavailable` says why. `permissions::status` never prompts; `request` shows the system prompt once and blocks for Microphone and Automation until the user answers. `crypto::{sha1, hmac_sha1, hotp, totp, TotpSecret}` exist for one-time passwords and legacy protocols only. `net::tls::upgrade` finishes an IMAP or SMTP `STARTTLS` exchange the caller already did on a `TcpStream`. See `examples/system_services.rs`.
---

## Deterministic async tests (`TestScheduler`)

`rusty_gui::runtime::TestScheduler` runs tasks, blocking jobs and timers on the calling thread. A
seeded generator chooses which ready unit runs next, so one seed always replays the same
interleaving and different seeds explore different orders. Virtual time never moves on its own: it
advances through `advance(dur)` or, in `run_to_quiescence` / `block_on`, by jumping to the next
timer once everything is parked. Work that is parked with no timer left is reported as
`SchedulerError::Deadlock`; a runaway loop hits `StepLimit`.

```rust
use rusty_gui::runtime::with_scheduler;
use std::time::Duration;

with_scheduler(|s| {                       // runs once per seed
    let s2 = s.clone();
    s.spawn(async move { s2.sleep(Duration::from_secs(5)).await; /* ... */ });
    s.run_to_completion().unwrap();        // virtual time jumps, no real sleeping
});
```

- **Seeds:** `seeds()` returns 16 fixed seeds by default. `SEED=<n>` replays one seed,
  `ITERATIONS=<k>` runs seeds `0..k`, both give `SEED..SEED+k`. `for_each_seed` / `with_scheduler`
  name the failing seed and print `replay with SEED=<n>`.
- **Driver:** `RuntimeDriver::deterministic_seeded(seed)` returns `(driver, scheduler)`; `Task`s,
  blocking work, `Task::after` and subscriptions all run on the scheduler. Use `advance_time` for
  virtual time and `scheduler.trace_string()` / `trace_hash()` to compare schedules.
- **Races:** `TestScheduler::fifo()` imitates a plain executor and hides ordering bugs.
  `failing_seeds(0..64, body)` lists the seeds whose interleaving breaks a fixture (see
  `tests/deterministic.rs`). Use `scheduler.yield_now()` to mark interleaving points.
- **Panics in tasks** are contained by the executor; record a flag and assert after the run.

## SVG (`rusty_gui::svg`, `Svg` widget)

For [diagram labels](../examples/diagram_layers.rs) above all shapes, pass
`SvgLabels::parse(source, max_bytes)?` to `Svg::with_labels`. Supply equivalent alt text.
Horizontal text and simple inline spans share the SVG tint and view transform.
Check `warnings()` for unsupported positions. The shape parser still reports skipped text.

For local pictures between shapes and labels use `SvgRasterLayer::parse(source, max_bytes, max_pixels)`.
Map approved images to fragment IDs such as `#station`, call `resolve("station", pixels)` and pass
the layer to `Svg::with_rasters`. External references stay inert. Inspect `warnings()` for omissions.

`SvgDocument::parse(src)` handles `svg`, `g`, `path` (full `d` grammar, arcs to cubics), `rect`
(`rx`/`ry`), `circle`, `ellipse`, `line`, `polyline`, `polygon`, `use` (local `href`), `transform`,
presentation attributes and inline `style` (fill, stroke, widths, caps, joins, opacities,
fill-rule). Gradients, filters, masks, clip paths, markers, text, `<style>` sheets and dash arrays
are skipped and listed in `doc.warnings()`. `currentColor` is resolved to a theme token through
`SvgTint` (`Text`, `Muted`, `Accent`, `Success`, `Warning`, `Danger`, `Info`). Build widgets with
`Svg::new(doc, "alt text")` or `Svg::decorative(doc)`; rasters are cached per size, scale and tint.

## A panel supplied as data

Use [`DataPanel::read`](../src/widgets/data_panel.rs) when the layout arrives as JSON.
It builds a regular `Column` and returns handles alongside it. Give it only the
decoded pictures this panel may show and a map of saved field values keyed by
control ID. Empty maps work. For instance, a short form can arrive as

```json
[
  {"type":"input","id":"title","label":"Title"},
  {"type":"choice","id":"size","label":"Paper","items":["Small","Large"]},
  {"type":"button","id":"preview","label":"Preview"}
]
```

After input, ask `take_action()` which button or list was activated. Match that
ID against the actions allowed for this panel. Treat every ID and value as outside
data. Keep approval, permissions and navigation in the host. Read `values()` on
submit, check required fields even if the description omitted them, and call
`set_error(id, message)` to explain a mistake beside the field. It returns the
control ID for `WindowRoot::focus`. Pass an empty message to clear an error.

See the **Extensions** screens in [Workplace](WORKPLACE.md) for the complete flow.
