//! The place of a menu or small window on sway. sway puts every floating window in the middle of
//! the screen, whatever place the program asks for, and only its command socket moves it.

use super::Xid;
use std::cell::Cell;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

/// Where a window belongs that sway puts somewhere else.
pub(super) struct Berth {
    socket: PathBuf,
    /// `None` once it was brought there. From then on the person may move it.
    at: Cell<Option<(i32, i32)>>,
}

impl Berth {
    /// `None` when this is not sway, or it told the program no socket.
    pub(super) fn new(manager: &str, at: (i32, i32)) -> Option<Self> {
        let socket = std::env::var_os("SWAYSOCK").filter(|v| !v.is_empty())?;
        (manager == "wlroots wm").then(|| Self {
            socket: socket.into(),
            at: Cell::new(Some(at)),
        })
    }

    /// The window is at `now`. The first time that is somewhere else, sway has just placed it.
    pub(super) fn placed(&self, window: Xid, now: (i32, i32)) {
        if let Some(at) = self.at.get().filter(|at| *at != now) {
            self.at.set(None);
            self.send(window, at);
        }
    }

    /// The program moves the window. Asking the X server would put it in the middle again.
    pub(super) fn go(&self, window: Xid, at: (i32, i32)) {
        if self.at.get().is_some() {
            self.at.set(Some(at));
        }
        self.send(window, at);
    }

    /// On a thread, so a busy sway holds up no window.
    fn send(&self, window: Xid, at: (i32, i32)) {
        let socket = self.socket.clone();
        let ask = move || {
            // Without an answer it stays in the middle, as before.
            let _ = UnixStream::connect(socket).and_then(|s| ask(s, window, at));
        };
        let _ = std::thread::Builder::new()
            .name("rusty-gui-sway".into())
            .spawn(ask);
    }
}

/// Sends the command and waits for the answer: sway drops what a closed connection asked for.
fn ask(mut socket: UnixStream, window: Xid, (x, y): (i32, i32)) -> io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    let command = format!("[id={window}] move absolute position {x} {y}");
    let mut message = b"i3-ipc".to_vec();
    message.extend((command.len() as u32).to_ne_bytes());
    message.extend(0_u32.to_ne_bytes()); // RUN_COMMAND
    message.extend(command.as_bytes());
    socket.write_all(&message)?;
    socket.read_exact(&mut [0; 14])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    /// The menu of an overlay opened in the middle of the screen, far from the overlay.
    #[test]
    fn a_menu_goes_where_the_program_put_it_and_then_stays_where_the_person_puts_it()
    -> io::Result<()> {
        let socket = std::env::temp_dir().join(format!("rg-sway-{}", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let sway = UnixListener::bind(&socket)?;
        let heard = || -> io::Result<String> {
            let (mut asked, _) = sway.accept()?;
            let mut head = [0; 14];
            asked.read_exact(&mut head)?;
            let mut command = vec![0; usize::from(head[6])];
            asked.read_exact(&mut command)?;
            asked.write_all(&head)?;
            Ok(String::from_utf8_lossy(&command).into_owned())
        };
        let menu = Berth {
            socket: socket.clone(),
            at: Cell::new(Some((900, -20))),
        };
        menu.placed(7, (900, -20)); // its own place, before sway knows the window
        menu.placed(7, (676, 359));
        assert_eq!(heard()?, "[id=7] move absolute position 900 -20");
        menu.placed(7, (100, 100)); // the person moved it: nothing is asked
        menu.go(7, (30, 40));
        assert_eq!(heard()?, "[id=7] move absolute position 30 40");
        std::fs::remove_file(socket)
    }
}
