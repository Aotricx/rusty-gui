//! A chat reply with nested lists, fences in list items, quotes and bare links.
use rusty_gui::{
    Theme, WindowConfig, platform::headless::HeadlessHost, run_window,
    widgets::markdown::MarkdownView,
};

const REPLY: &str = r#"## Move the backup job
Run ```cargo run -- --check``` first. It reads the settings and changes nothing, so it is safe on a live server.

1. Stop the old job.
   - Look for it in the schedule.
   - Wait for a running copy to finish. A large archive can take ten minutes or more to close.
     1. Note the last file it wrote.
     2. Compare its size with the source.

   The next step fails while the old job holds the lock.
2. Install the new one:
   ```sh
   mkdir -p ~/backup
   cp job.toml ~/backup/
   ```
3. Start it and read the log.
   > The first run copies everything.
   >
   > - Later runs copy changes.
   > - Both write a summary.

Details are at https://example.com/guide/backup_(nightly). The old page (https://example.com/v1) stays up.

> Is a restart needed?
>
> > Only when the lock is still there.
>
> ~~~toml
> [lock]
> path = "/tmp/backup.lock"
> ~~~

- [x] Read the settings
- [ ] Move the job
  - [ ] Copy the schedule
  - [ ] Tell the team at https://example.com/team
- Archive the old logs

| Step | Time |
| --- | ---: |
| Check | 5 s |
| First run | 12 min |

9. Ninth
10. Tenth, with text long enough to wrap onto a second line on a phone
"#;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let theme = if has("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let view = MarkdownView::new(REPLY);
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let path = args.get(i + 1).ok_or("missing snapshot path")?;
        let compact = has("--compact");
        let (width, height) = if compact { (390, 1790) } else { (720, 1240) };
        let mut host = HeadlessHost::new(view, theme, width, height, 2., compact);
        let findings = host.audit();
        assert!(findings.is_empty(), "{findings:#?}");
        host.render_to_png(path)?;
    } else {
        run_window(
            WindowConfig::desktop("Markdown reply", 720, 760, theme),
            view,
        )?;
    }
    Ok(())
}
