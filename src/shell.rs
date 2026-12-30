use std::env;
use std::error::Error;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::watch;
use tokio::task::LocalSet;
use tokio::time::timeout;

use crate::credentials::CredentialStore;
use crate::domain::feed::AgentState;
use crate::domain::roadmap::{KindLabel, TreeId};
use crate::feeder::Feeder;
use crate::login::Login;
use crate::places::{Place, Places};
use crate::roadmaps::Roadmaps;
use crate::terminal::proxy::Proxy;
use crate::terminal::tty::{self, RawMode};
use crate::windmill::Windmill;

// What a person sees before and after an agent runs: sign in, choose a roadmap, start an agent.
pub struct Shell {
    http: reqwest::Client,
    endpoint: String,
    credentials: CredentialStore,
    windmill: Windmill,
    places: Places,
    folder: PathBuf,
    keys: UnboundedReceiver<Vec<u8>>,
    typed: Vec<u8>,
}

impl Shell {
    const EVERY: Duration = Duration::from_secs(30);
    const LAST_CALL: Duration = Duration::from_secs(10);
    const HELP: &'static str = "\
login            sign in to Windmill in the browser
roadmap          choose the roadmap and the kind of node, for this folder
roadmap <id>     the same, for a roadmap by its id, such as one inside a node
exit             leave
anything else    is started as your agent, such as `claude` or `opencode`, with its arguments";

    pub fn new(
        http: reqwest::Client,
        endpoint: &str,
        credentials: CredentialStore,
        windmill: Windmill,
        places: Places,
        folder: PathBuf,
        keys: UnboundedReceiver<Vec<u8>>,
    ) -> Shell {
        Shell {
            http,
            endpoint: endpoint.to_owned(),
            credentials,
            windmill,
            places,
            folder,
            keys,
            typed: Vec::new(),
        }
    }

    pub async fn run(mut self) -> io::Result<()> {
        println!("windmill-runner · `help` lists what it can do");

        loop {
            let is_signed_in = matches!(self.credentials.find(&self.endpoint), Ok(Some(_)));
            let place = self.places.find(&self.folder);
            match (is_signed_in, &place) {
                (false, _) => println!("Sign in first: `login`"),
                (true, None) => println!("Choose a roadmap: `roadmap`"),
                (true, Some(place)) => println!(
                    "{} · {} nodes. Start your agent, such as `claude` or `opencode`",
                    place.title,
                    place.kind.as_str()
                ),
            }

            let Some(line) = self.ask("windmill> ").await? else {
                return Ok(());
            };
            let done = match (
                line.split_whitespace().collect::<Vec<_>>().as_slice(),
                place,
            ) {
                ([], _) => Ok(()),
                (["exit" | "quit"], _) => return Ok(()),
                (["help"], _) => {
                    println!("{}", Self::HELP);
                    Ok(())
                }
                (["login"], _) => self.login().await,
                (_, _) if !is_signed_in => Ok(()),
                (["roadmap"], _) => self.choose_roadmap(None).await,
                (["roadmap", id], _) => self.choose_roadmap(Some(id)).await,
                (_, None) => Ok(()),
                (_, Some(place)) => self.start(&line, &place).await,
            };
            if let Err(error) = done {
                println!("{error}");
            }
        }
    }

    // Nothing once the terminal is closed.
    async fn ask(&mut self, question: &str) -> io::Result<Option<String>> {
        print!("{question}");
        io::stdout().flush()?;

        loop {
            if let Some(end) = self.typed.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.typed.drain(..=end).collect();
                return Ok(Some(String::from_utf8_lossy(&line).trim().to_owned()));
            }
            let Some(keys) = self.keys.recv().await else {
                return Ok(None);
            };
            self.typed.extend(keys);
        }
    }

    async fn login(&self) -> Result<(), Box<dyn Error>> {
        let login = Login::new(self.http.clone(), &self.endpoint).await?;
        let url = login.url().as_str();
        println!("Say yes in your browser. If it did not open, go to\n\n{url}\n");
        let usual = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let browser = env::var_os("BROWSER").unwrap_or_else(|| usual.into());
        let _ = Command::new(browser)
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();

        let credentials = login.finish().await?;
        let lock = self.credentials.lock().await?;
        self.credentials.save(&lock, &self.endpoint, &credentials)?;
        println!("Signed in.");
        Ok(())
    }

    async fn choose_roadmap(&mut self, id: Option<&str>) -> Result<(), Box<dyn Error>> {
        let answer = match id {
            Some(id) => id.to_owned(),
            None => {
                let roadmaps = self.windmill.list_roadmaps().await?;
                for (index, roadmap) in roadmaps.iter().enumerate() {
                    let (done, total) = (roadmap.done, roadmap.total);
                    println!(
                        "{:4}  {} ({done} of {total} done)",
                        index + 1,
                        roadmap.title
                    );
                }
                let Some(answer) = self.ask("Which one, by number or id? ").await? else {
                    return Ok(());
                };
                let number = answer.parse::<usize>().ok().and_then(|number| number.checked_sub(1));
                match number.and_then(|index| roadmaps.get(index)) {
                    Some(roadmap) => roadmap.id.as_str().to_owned(),
                    None => answer,
                }
            }
        };
        let tree = TreeId::new(&answer)?;
        let roadmap = self.windmill.read_roadmap(&tree).await?;

        println!("{}", roadmap.title());
        for (index, kind) in roadmap.kinds().iter().enumerate() {
            let ready = roadmap.count_workable(kind);
            println!("{:4}  {} ({ready} ready)", index + 1, kind.as_str());
        }
        let Some(answer) = self.ask("Which kind of node is for your agent? ").await? else {
            return Ok(());
        };
        let number = answer.parse::<usize>().ok().and_then(|number| number.checked_sub(1));
        let kind = number
            .and_then(|index| roadmap.kinds().get(index).cloned())
            .or_else(|| KindLabel::new(&answer))
            .filter(|kind| roadmap.kinds().contains(kind))
            .ok_or("There is no such kind in this roadmap.")?;

        let title = roadmap.title().to_owned();
        self.places.save(&self.folder, &Place { tree, title, kind })?;
        Ok(())
    }

    // The agent takes the terminal over until it ends. The feeder works beside it.
    async fn start(&mut self, line: &str, place: &Place) -> Result<(), Box<dyn Error>> {
        let command = pty_process::Command::new("/bin/sh").args(["-c", line]);
        let is_in_herdr = env::var_os("HC_TERMINAL_ID").is_some();

        let (agent, agent_seen) = watch::channel(AgentState::default());
        let (news_sender, news) = unbounded_channel();
        let (size_sender, sizes) = unbounded_channel();
        let feeder = Feeder::new(
            self.windmill.clone(),
            place.tree.clone(),
            place.kind.clone(),
            Self::EVERY,
        );
        let proxy = Proxy::new(io::stdout(), tty::size()?, is_in_herdr, &place.title, agent);

        let tasks = LocalSet::new();
        let feeding = tasks.spawn_local(feeder.run(agent_seen, news_sender));
        let mut resized = signal(SignalKind::window_change())?;
        tasks.spawn_local(async move {
            while resized.recv().await.is_some() {
                if tty::size().is_ok_and(|size| size_sender.send(size).is_err()) {
                    return;
                }
            }
        });

        let raw_mode = RawMode::new()?;
        let ended = tasks.run_until(proxy.run(command, &mut self.keys, sizes, news)).await;
        drop(raw_mode);
        // What the terminal still answered to the agent is no command.
        while self.keys.try_recv().is_ok() {}
        self.typed.clear();

        // A call that is under way may be renewing the sign-in, and that has to reach the disk.
        let _ = tasks.run_until(timeout(Self::LAST_CALL, feeding)).await;

        let ended = ended?;
        if !ended.success() {
            println!("`{line}` ended with {ended}");
        }
        Ok(())
    }
}
