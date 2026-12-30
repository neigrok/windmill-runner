use std::io::{self, Read};
use std::thread;

use rustix::stdio::{stdin, stdout};
use rustix::termios::{OptionalActions, Termios, tcgetattr, tcgetwinsize, tcsetattr};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::terminal::screen::Size;

// While it lives, every key goes to the agent as it is pressed.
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
    fn drop(&mut self) {
        let _ = tcsetattr(stdin(), OptionalActions::Now, &self.before);
    }
}

pub fn size() -> io::Result<Size> {
    let size = tcgetwinsize(stdout())?;

    Ok(Size {
        rows: size.ws_row,
        columns: size.ws_col,
    })
}

// One reader for the whole run: a second one would take keys that are meant for the first.
pub fn read_keys() -> UnboundedReceiver<Vec<u8>> {
    let (sender, receiver) = unbounded_channel();
    thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(count @ 1..) = io::stdin().read(&mut buffer) {
            if sender.send(buffer[..count].to_vec()).is_err() {
                return;
            }
        }
    });

    receiver
}
