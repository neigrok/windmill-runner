use std::env;
use std::io;
use std::process::ExitStatus;
use std::time::Duration;

use tokio::sync::mpsc::unbounded_channel;
use tokio::sync::watch;
use tokio::task::LocalSet;

use crate::domain::agent::Agent;
use crate::feeder::Feeder;
use crate::places::Place;
use crate::terminal::proxy::Proxy;
use crate::terminal::tty::Input;
use crate::windmill::Windmill;

// One agent from its start to its end. It takes the terminal over, and the feeder works beside it.
pub struct Session {
    windmill: Windmill,
    place: Place,
    command: String,
}

impl Session {
    const EVERY: Duration = Duration::from_secs(30);
    const REMIND_AFTER: Duration = Duration::from_mins(10);

    pub fn new(windmill: Windmill, place: &Place, command: &str) -> Session {
        Session {
            windmill,
            place: place.clone(),
            command: command.to_owned(),
        }
    }

    pub async fn run(self, person: &mut Input) -> io::Result<ExitStatus> {
        let command = pty_process::Command::new("/bin/sh").args(["-c", &self.command]);
        let is_in_herdr = env::var_os("HC_TERMINAL_ID").is_some();
        let size = *person.size.borrow_and_update();

        let (agent, agent_seen) = watch::channel(Agent::new(Self::REMIND_AFTER));
        let (news_sender, news) = unbounded_channel();
        let feeder = Feeder::new(self.windmill, self.place.tree, self.place.kind, Self::EVERY);
        let proxy = Proxy::new(io::stdout(), size, is_in_herdr, &self.place.title, agent);

        // The feeder is dropped with its agent.
        let tasks = LocalSet::new();
        tasks.spawn_local(feeder.run(agent_seen, news_sender));
        let ended = tasks.run_until(proxy.run(command, person, news)).await;

        // What the terminal still answered to the agent is no key of the person's.
        while person.keys.try_recv().is_ok() {}
        ended
    }
}
