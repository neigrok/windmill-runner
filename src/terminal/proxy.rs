use std::io::{self, Write};
use std::process::ExitStatus;
use std::time::{self, Duration};

use pty_process::Command;
use rustix::process::{Pid, Signal, kill_process_group};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Child;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use crate::domain::agent::{Agent, AgentState, Report};
use crate::domain::roadmap::NodeId;
use crate::feeder::News;
use crate::terminal::draft::Draft;
use crate::terminal::screen::{Screen, Size};
use crate::terminal::status::{Handover, Link, Status};
use crate::terminal::tty::Input;

// A node on its way to the agent. It has arrived once the agent starts to work after it was typed.
struct Message {
    node: NodeId,
    text: String,
    typed_at: Option<Instant>,
    tries: usize,
}

impl Message {
    const BEFORE_REPEAT: Duration = Duration::from_secs(10);
    const MOST_TRIES: usize = 3;

    fn was_just_typed(&self) -> bool {
        self.typed_at.is_some_and(|at| at.elapsed() < Self::BEFORE_REPEAT)
    }

    fn has_failed(&self) -> bool {
        self.tries == Self::MOST_TRIES && !self.was_just_typed()
    }
}

// The agent in a terminal of its own, joined to the real one. The runner adds the status line and types the nodes in.
pub struct Proxy<W> {
    out: W,
    screen: Screen,
    status: Status,
    draft: Draft,
    message: Option<Message>,
    reminder: Option<String>,
    // The command for a fresh conversation, once it was typed and until a node is.
    command: Option<&'static str>,
    // Since when the agent has written nothing, and when it last got something new to draw: a state or a return.
    quiet_since: Instant,
    stirred_at: Instant,
    agent: watch::Sender<Agent>,
}

impl<W: Write> Proxy<W> {
    const TICK: Duration = Duration::from_millis(100);
    // An agent takes a return that comes with a paste for a part of it.
    const BEFORE_RETURN: Duration = Duration::from_millis(400);
    const ERASE: &'static [u8] = b"\x7f";
    // On Ctrl-Z an agent suspends itself, for the shell above it to bring it back. Here that is the runner.
    const SUSPEND: [&'static [u8]; 2] = [b"\x1a", b"\x1b[122;5u"];
    const SUSPENDED: Duration = Duration::from_millis(500);
    // An agent says it is ready before it takes any text, while it still draws: when it has just started, and in a
    // fresh conversation.
    const STILL: Duration = Duration::from_secs(1);
    const LONGEST_DRAWING: Duration = Duration::from_secs(5);

    pub fn new(
        out: W,
        size: Size,
        is_in_herdr: bool,
        roadmap: &str,
        agent: watch::Sender<Agent>,
    ) -> Proxy<W> {
        Proxy {
            out,
            screen: Screen::new(size, is_in_herdr),
            status: Status::new(roadmap),
            draft: Draft::default(),
            message: None,
            reminder: None,
            command: None,
            quiet_since: Instant::now(),
            stirred_at: Instant::now(),
            agent,
        }
    }

    // Until the agent ends. However that goes, the terminal is given back whole.
    pub async fn run(
        mut self,
        command: Command,
        person: &mut Input,
        news: UnboundedReceiver<News>,
    ) -> io::Result<ExitStatus> {
        let entered = self.screen.enter();
        self.show(&entered)?;

        let ended = self.join(command, person, news).await;

        let left = self.screen.leave();
        self.show(&left)?;
        ended
    }

    async fn join(
        &mut self,
        command: Command,
        person: &mut Input,
        mut news: UnboundedReceiver<News>,
    ) -> io::Result<ExitStatus> {
        let (pty, pts) = pty_process::open().map_err(io::Error::other)?;
        let inner = self.screen.inner();
        pty.resize(pty_process::Size::new(inner.rows, inner.columns)).map_err(io::Error::other)?;
        let mut child = command.spawn(pts).map_err(io::Error::other)?;
        let (mut output, mut input) = pty.into_split();

        let mut buffer = vec![0; 65536];
        let mut to_agent: Vec<u8> = Vec::new();
        let mut return_at: Option<Instant> = None;
        let mut wake_at: Option<Instant> = None;

        loop {
            if return_at.is_none()
                && let Some(typed) = self.type_message()
            {
                to_agent.extend(typed);
                return_at = Some(Instant::now() + Self::BEFORE_RETURN);
            }
            self.draw()?;

            tokio::select! {
                read = output.read(&mut buffer) => match read {
                    Ok(count @ 1..) => to_agent.extend(self.pass(&buffer[..count])?),
                    Ok(_) | Err(_) => return child.wait().await,
                },
                ended = child.wait() => {
                    // Its last words may still be on their way.
                    while let Ok(Ok(count @ 1..)) =
                        timeout(Self::TICK, output.read(&mut buffer)).await
                    {
                        self.pass(&buffer[..count])?;
                    }
                    return ended;
                }
                written = input.write(&to_agent), if !to_agent.is_empty() => match written {
                    Ok(count) => drop(to_agent.drain(..count)),
                    Err(_) => return child.wait().await,
                },
                // Keys wait while a node is being typed, or they would end up inside it.
                Some(pressed) = person.keys.recv(), if return_at.is_none() => {
                    if Self::SUSPEND.contains(&pressed.as_slice()) {
                        wake_at = Some(Instant::now() + Self::SUSPENDED);
                    }
                    if self.draft.note(&pressed) {
                        self.agent.send_if_modified(|agent| {
                            agent.attend(time::Instant::now());
                            // The feeder sees it at its next look, and need not look for it.
                            false
                        });
                    }
                    if self.status.agent == AgentState::Working {
                        self.draft.note_work();
                    }
                    to_agent.extend(pressed);
                }
                Ok(()) = person.size.changed() => {
                    let size = *person.size.borrow_and_update();
                    let resized = self.screen.resize(size);
                    self.show(&resized)?;
                    let inner = self.screen.inner();
                    input
                        .resize(pty_process::Size::new(inner.rows, inner.columns))
                        .map_err(io::Error::other)?;
                }
                Some(news) = news.recv() => self.hear(news),
                () = sleep_until(return_at.unwrap_or_else(Instant::now)), if return_at.is_some() => {
                    to_agent.push(b'\r');
                    return_at = None;
                    self.draft.clear();
                    self.quiet_since = Instant::now();
                    self.stirred_at = Instant::now();
                }
                () = sleep_until(wake_at.unwrap_or_else(Instant::now)), if wake_at.is_some() => {
                    Self::wake(&child);
                    wake_at = None;
                }
                () = sleep(Self::TICK), if self.screen.is_due() || self.message.is_some() => {}
            }
        }
    }

    fn wake(child: &Child) {
        let id = child.id().and_then(|id| i32::try_from(id).ok());
        if let Some(id) = id.and_then(Pid::from_raw) {
            let _ = kill_process_group(id, Signal::CONT);
        }
    }

    // Answers what the agent is to be told in return.
    fn pass(&mut self, output: &[u8]) -> io::Result<Vec<u8>> {
        let passed = self.screen.pass(output);
        self.show(&passed.shown)?;
        self.quiet_since = Instant::now();
        for report in passed.reported {
            self.note_report(report);
        }

        Ok(passed.answered)
    }

    fn note_report(&mut self, report: Report) {
        if !self.agent.send_if_modified(|agent| agent.hear(report, time::Instant::now())) {
            return;
        }
        self.status.agent = report.state;
        self.stirred_at = Instant::now();

        if report.state == AgentState::Working {
            self.draft.note_work();
            if let Some(message) = self.message.take_if(|message| message.typed_at.is_some()) {
                self.agent.send_modify(|agent| agent.start(message.node));
            }
        }
    }

    fn hear(&mut self, news: News) {
        self.status.is_checking = matches!(news, News::Checking);
        match news {
            News::Checking => {}
            News::Handed {
                node,
                label,
                message,
            } => {
                self.status.current = Some(label);
                self.message = Some(Message {
                    node,
                    text: message,
                    typed_at: None,
                    tries: 0,
                });
            }
            // The person or the agent may have moved since the roadmap was read.
            News::Reminder { message } => {
                let is_needed = self.agent.borrow().needs_reminder(time::Instant::now());
                let is_free = self.message.is_none() && !self.draft.may_hold_text();
                self.reminder = (is_needed && is_free).then_some(message);
            }
            News::Checked { ready, has_current } => {
                self.status.link = Link::Connected { ready };
                if !has_current {
                    self.status.current = None;
                }
            }
            News::Lost { reason } => self.status.link = Link::Lost { reason },
        }
    }

    // What to type now, once the agent is ready and nobody is in the middle of a line.
    fn type_message(&mut self) -> Option<Vec<u8>> {
        // Typed as soon as it comes and never again, so nothing can make it needless any more.
        if let Some(reminder) = self.reminder.take() {
            self.agent.send_modify(Agent::remind);
            return Some(self.screen.paste(&reminder));
        }

        self.status.handover = match &self.message {
            None => Handover::Done,
            Some(_) if !self.draft.is_empty() => Handover::HeldByDraft,
            Some(message) if message.has_failed() => Handover::Failed,
            Some(_) => Handover::Coming,
        };
        let is_still = self.quiet_since.elapsed() >= Self::STILL
            || self.stirred_at.elapsed() >= Self::LONGEST_DRAWING;
        if self.status.agent != AgentState::Ready || !self.draft.is_empty() || !is_still {
            return None;
        }

        let message = self.message.as_mut()?;
        if message.tries == Message::MOST_TRIES || message.was_just_typed() {
            return None;
        }

        // From here on the agent counts as having forgotten, so this is tried once and the node follows all the same.
        let command = self.agent.borrow().clear_command(&message.node);
        if let Some(command) = command {
            self.agent.send_modify(Agent::forget);
            self.command = Some(command);
            return Some(self.screen.paste(command));
        }

        // A command that did not run still stands in the agent's input, with its return, and would swallow the node.
        let leftover = self.command.take().map_or(0, |command| command.len() + 1);
        let erased = Self::ERASE.repeat(leftover);
        message.typed_at = Some(Instant::now());
        message.tries += 1;

        Some([erased, self.screen.paste(&message.text)].concat())
    }

    fn draw(&mut self) -> io::Result<()> {
        self.screen.set_line(self.status.line(self.screen.line_columns()));
        let drawn = self.screen.draw(std::time::Instant::now());

        self.show(&drawn)
    }

    fn show(&mut self, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }

        self.out.write_all(bytes)?;
        self.out.flush()
    }
}
