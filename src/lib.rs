pub mod agents;
pub mod catalogue_reader;
pub mod credentials;
pub mod domain;
pub mod feeder;
pub mod last_page;
pub mod login;
pub mod menu;
pub mod oauth;
pub mod places;
pub mod roadmaps;
pub mod session;
pub mod sign_in;
pub mod terminal;
pub mod windmill;

use std::env;
use std::error::Error;
use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::time::Duration;

use crate::agents::Agents;
use crate::credentials::CredentialStore;
use crate::menu::console::Console;
use crate::menu::steps::Steps;
use crate::places::Places;
use crate::sign_in::SignIn;
use crate::terminal::tty::{Input, RawMode};
use crate::windmill::Windmill;

const WINDMILL: &str = "https://windmill.works/mcp";
const PATIENCE: Duration = Duration::from_secs(30);

pub async fn run() -> Result<(), Box<dyn Error>> {
    if env::args_os().len() > 1 {
        return Err(
            "it takes no arguments. Start `windmill-runner` and choose from its menu".into(),
        );
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("it shows a menu, so it has to be started in a terminal".into());
    }

    let data = match env::var_os("XDG_DATA_HOME").filter(|folder| !folder.is_empty()) {
        Some(folder) => PathBuf::from(folder),
        None => env::home_dir().ok_or("the home folder is unknown")?.join(".local/share"),
    };
    let own_folder = data.join("windmill-runner");
    let endpoint = env::var("WINDMILL_ENDPOINT").unwrap_or_else(|_| WINDMILL.to_owned());

    let http = reqwest::Client::builder().timeout(PATIENCE).build()?;
    let credentials = CredentialStore::new(&own_folder.join("credentials.json"));
    let sign_in = SignIn::new(http.clone(), &endpoint, credentials);
    let windmill = Windmill::new(http, &endpoint, sign_in.clone());

    // It outlives the menu, which gives back what it changed while keys still come as they are pressed.
    let _raw_mode = RawMode::new()?;
    let steps = Steps::new(
        Console::new(io::stdout(), Input::new()?),
        sign_in,
        windmill,
        Places::new(&own_folder.join("places.json")),
        Agents::new(&env::var_os("PATH").unwrap_or_default()),
        env::current_dir()?,
    );
    steps.run().await?;
    Ok(())
}
