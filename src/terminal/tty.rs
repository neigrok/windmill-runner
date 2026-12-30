use std::io::{self, Read};
use std::thread;

use rustix::stdio::{stdin, stdout};
use rustix::termios::{OptionalActions, Termios, tcgetattr, tcgetwinsize, tcsetattr};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::watch;

use crate::terminal::screen::Size;

// While it lives, every key comes as it is pressed. Then the terminal is as it was.
pub struct RawMode {
    before: Termios,
}

impl RawMode {
    pub fn new() -> io::Result<RawMode> {
        let before = tcgetattr(stdin())?;
        let mut raw = before.clone();
        raw.make_raw();
        tcsetattr(stdin(), OptionalActions::Now, &raw)?;

        Ok(RawMode { before })
    }
}

impl Drop for RawMode {
    // A key that nobody read was meant for the runner, so the shell does not get it.
    fn drop(&mut self) {
        let _ = tcsetattr(stdin(), OptionalActions::Flush, &self.before);
    }
}

// What comes from the person's side of the terminal: the keys they press and the size of their window.
pub struct Input {
    pub keys: UnboundedReceiver<Vec<u8>>,
    pub size: watch::Receiver<Size>,
}

impl Input {
    // One for the whole run: a second reader would take keys that are meant for the first.
    pub fn new() -> io::Result<Input> {
        let (key_sender, keys) = unbounded_channel();
        thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(count @ 1..) = io::stdin().read(&mut buffer) {
                if key_sender.send(buffer[..count].to_vec()).is_err() {
                    return;
                }
            }
        });

        let mut resized = signal(SignalKind::window_change())?;
        let (size_sender, size) = watch::channel(Self::window_size()?);
        tokio::spawn(async move {
            while resized.recv().await.is_some() {
                if Self::window_size().is_ok_and(|size| size_sender.send(size).is_err()) {
                    return;
                }
            }
        });

        Ok(Input { keys, size })
    }

    fn window_size() -> io::Result<Size> {
        let size = tcgetwinsize(stdout())?;

        Ok(Size {
            rows: size.ws_row,
            columns: size.ws_col,
        })
    }
}
