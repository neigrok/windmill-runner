use std::env;
use std::io::{self, Stdout};
use std::path::PathBuf;
use std::process::Stdio;

use tokio::process::Command;

use crate::agents::Agents;
use crate::domain::roadmap::TreeId;
use crate::menu::console::{Answer, Console};
use crate::menu::list::{Choice, List};
use crate::places::{Place, Places};
use crate::roadmaps::{Roadmaps, RoadmapsError};
use crate::session::Session;
use crate::sign_in::SignIn;
use crate::windmill::Windmill;

// Where the person is on the way from signing in to a running agent.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    SignIn,
    Browser,
    Roadmap,
    RoadmapId,
    Kind(TreeId),
    Agent(Place),
    Command(Place),
    Run(Place, String),
    Leave,
}

impl Answer<Step> {
    fn or_back_to(self, before: Step) -> Step {
        match self {
            Answer::Given(step) => step,
            Answer::Back => before,
            Answer::Leave => Step::Leave,
        }
    }
}

// What a person sees before and after an agent runs. Each step ends in the one that comes next.
pub struct Steps {
    console: Console<Stdout>,
    sign_in: SignIn,
    windmill: Windmill,
    places: Places,
    agents: Agents,
    folder: PathBuf,
}

impl Steps {
    pub fn new(
        console: Console<Stdout>,
        sign_in: SignIn,
        windmill: Windmill,
        places: Places,
        agents: Agents,
        folder: PathBuf,
    ) -> Steps {
        Steps {
            console,
            sign_in,
            windmill,
            places,
            agents,
            folder,
        }
    }

    pub async fn run(mut self) -> io::Result<()> {
        let mut step = self.next_step();

        loop {
            step = match step {
                Step::SignIn => self.offer_sign_in().await?,
                Step::Browser => self.sign_in().await?,
                Step::Roadmap => self.choose_roadmap().await?,
                Step::RoadmapId => self.type_roadmap_id().await?,
                Step::Kind(tree) => self.choose_kind(tree).await?,
                Step::Agent(place) => self.choose_agent(place).await?,
                Step::Command(place) => self.type_command(place).await?,
                Step::Run(place, command) => self.run_agent(place, &command).await?,
                Step::Leave => break,
            };
        }

        drop(self.console);
        self.sign_in.settle().await;
        Ok(())
    }

    // The first one whose answer is not known yet.
    fn next_step(&self) -> Step {
        if !self.sign_in.is_there() {
            return Step::SignIn;
        }

        match self.places.find(&self.folder) {
            Some(place) => Step::Agent(place),
            None => Step::Roadmap,
        }
    }

    async fn offer_sign_in(&mut self) -> io::Result<Step> {
        let leave = Choice::new("Leave", Step::Leave);
        let list = match self.sign_in.is_there() {
            true => List::new(
                "You are signed in to Windmill",
                vec![
                    Choice::new("Choose a roadmap", Step::Roadmap),
                    Choice::new("Sign in again", Step::Browser),
                    leave,
                ],
            ),
            false => List::new(
                "Welcome to windmill-runner",
                vec![
                    Choice::new("Sign in to Windmill in the browser", Step::Browser),
                    leave,
                ],
            ),
        };

        // Before the first step there is only the way out.
        let answer = self.console.choose(list).await?;
        Ok(answer.or_back_to(Step::Leave))
    }

    async fn sign_in(&mut self) -> io::Result<Step> {
        let beginning = self.sign_in.begin();
        let login = match self.console.wait("Asking Windmill for a sign-in", beginning).await? {
            Answer::Given(Ok(login)) => login,
            Answer::Given(Err(error)) => {
                self.console.say(&format!("✗ {error}"))?;
                return Ok(Step::SignIn);
            }
            Answer::Back => return Ok(Step::SignIn),
            Answer::Leave => return Ok(Step::Leave),
        };

        let url = login.url().as_str();
        self.console.say(&format!(
            "Say yes in your browser. If it did not open, go to\n\n{url}\n"
        ))?;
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

        let finishing = self.sign_in.finish(login);
        match self.console.wait("Waiting for your browser", finishing).await? {
            Answer::Given(Ok(())) => Ok(self.next_step()),
            Answer::Given(Err(error)) => {
                self.console.say(&format!("✗ {error}"))?;
                Ok(Step::SignIn)
            }
            Answer::Back => Ok(Step::SignIn),
            Answer::Leave => Ok(Step::Leave),
        }
    }

    async fn choose_roadmap(&mut self) -> io::Result<Step> {
        let reading = self.windmill.list_roadmaps();
        let roadmaps = match self.console.wait("Reading your roadmaps", reading).await? {
            Answer::Given(Ok(roadmaps)) => roadmaps,
            Answer::Given(Err(error)) => {
                return self.offer_retry(&error, Step::Roadmap, Step::SignIn).await;
            }
            Answer::Back => return Ok(Step::SignIn),
            Answer::Leave => return Ok(Step::Leave),
        };

        let mut choices: Vec<Choice<Step>> = roadmaps
            .into_iter()
            .map(|roadmap| {
                let detail = format!("{} of {} done", roadmap.done, roadmap.total);
                Choice::new(&roadmap.title, Step::Kind(roadmap.id)).with_detail(&detail)
            })
            .collect();
        choices.push(Choice::new("Another one, by its id", Step::RoadmapId));

        let mut list = List::new("Choose a roadmap", choices);
        if let Some(place) = self.places.find(&self.folder) {
            list = list.marking(&Step::Kind(place.tree));
        }
        let answer = self.console.choose(list).await?;
        Ok(answer.or_back_to(Step::SignIn))
    }

    // For a roadmap that the list leaves out, such as one inside a node.
    async fn type_roadmap_id(&mut self) -> io::Result<Step> {
        let id = match self.console.ask("Type the roadmap's id").await? {
            Answer::Given(id) => id,
            Answer::Back => return Ok(Step::Roadmap),
            Answer::Leave => return Ok(Step::Leave),
        };

        match TreeId::new(&id) {
            Ok(tree) => Ok(Step::Kind(tree)),
            Err(error) => {
                self.console.say(&format!("✗ {error}"))?;
                Ok(Step::RoadmapId)
            }
        }
    }

    async fn choose_kind(&mut self, tree: TreeId) -> io::Result<Step> {
        let reading = self.windmill.read_roadmap(&tree);
        let roadmap = match self.console.wait("Reading the roadmap", reading).await? {
            Answer::Given(Ok(roadmap)) => roadmap,
            Answer::Given(Err(error)) => {
                return self.offer_retry(&error, Step::Kind(tree), Step::Roadmap).await;
            }
            Answer::Back => return Ok(Step::Roadmap),
            Answer::Leave => return Ok(Step::Leave),
        };
        if roadmap.kinds().is_empty() {
            self.console.say(&format!("✗ {} has no kinds of node", roadmap.title()))?;
            return Ok(Step::Roadmap);
        }

        let choices = roadmap.kinds().iter().map(|kind| {
            let detail = format!("{} ready", roadmap.count_workable(kind));
            Choice::new(kind.as_str(), kind.clone()).with_detail(&detail)
        });
        let title = format!("Choose your agent's kind of node in {}", roadmap.title());
        let mut list = List::new(&title, choices.collect());
        let before = self.places.find(&self.folder);
        if let Some(place) = &before {
            list = list.marking(&place.kind);
        }
        let kind = match self.console.choose(list).await? {
            Answer::Given(kind) => kind,
            Answer::Back => return Ok(Step::Roadmap),
            Answer::Leave => return Ok(Step::Leave),
        };

        let place = Place {
            tree,
            title: roadmap.title().to_owned(),
            kind,
            agent: before.and_then(|place| place.agent),
        };
        if let Err(error) = self.places.save(&self.folder, &place) {
            self.console.say(&format!("✗ your choice will not be remembered: {error}"))?;
        }
        Ok(Step::Agent(place))
    }

    async fn choose_agent(&mut self, place: Place) -> io::Result<Step> {
        let commands = self.agents.offer(place.agent.as_deref());
        let mut choices: Vec<Choice<Step>> = commands
            .into_iter()
            .map(|command| Choice::new(&command, Step::Run(place.clone(), command.clone())))
            .collect();
        choices.extend([
            Choice::new("Another command", Step::Command(place.clone())),
            Choice::new("Another roadmap", Step::Roadmap),
            Choice::new("Sign in again", Step::Browser),
            Choice::new("Leave", Step::Leave),
        ]);

        let title = format!(
            "Start your agent on {} nodes of {}",
            place.kind.as_str(),
            place.title
        );
        let answer = self.console.choose(List::new(&title, choices)).await?;
        Ok(answer.or_back_to(Step::Kind(place.tree)))
    }

    async fn type_command(&mut self, place: Place) -> io::Result<Step> {
        let question = "Type the command that starts your agent, with its arguments";

        match self.console.ask(question).await? {
            Answer::Given(command) => Ok(Step::Run(place, command)),
            Answer::Back => Ok(Step::Agent(place)),
            Answer::Leave => Ok(Step::Leave),
        }
    }

    async fn run_agent(&mut self, place: Place, command: &str) -> io::Result<Step> {
        let place = Place {
            agent: Some(command.to_owned()),
            ..place
        };
        if let Err(error) = self.places.save(&self.folder, &place) {
            self.console.say(&format!("✗ your choice will not be remembered: {error}"))?;
        }

        let session = Session::new(self.windmill.clone(), &place, command);
        let ended = session.run(self.console.lend()?).await;

        // The menu starts on a line of its own, under the agent's last words.
        self.console.say("")?;
        match ended {
            Ok(status) if status.success() => {}
            Ok(status) => self.console.say(&format!("✗ `{command}` ended with {status}"))?,
            Err(error) => self.console.say(&format!("✗ `{command}` broke off: {error}"))?,
        }
        Ok(Step::Agent(place))
    }

    async fn offer_retry(
        &mut self,
        error: &RoadmapsError,
        again: Step,
        before: Step,
    ) -> io::Result<Step> {
        let sign_in = Choice::new("Sign in again", Step::Browser);
        let leave = Choice::new("Leave", Step::Leave);
        let list = match error {
            RoadmapsError::SignedOut => List::new("Your sign-in has ended", vec![sign_in, leave]),
            RoadmapsError::Unanswered { .. }
            | RoadmapsError::Refused { .. }
            | RoadmapsError::Unreadable { .. } => {
                self.console.say(&format!("✗ {error}"))?;
                let again = Choice::new("Try again", again);
                List::new("Windmill could not be read", vec![again, sign_in, leave])
            }
        };

        let answer = self.console.choose(list).await?;
        Ok(answer.or_back_to(before))
    }
}
