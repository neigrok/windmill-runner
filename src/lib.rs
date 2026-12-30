pub mod credentials;
pub mod domain;
pub mod feeder;
pub mod login;
pub mod oauth;
pub mod places;
pub mod roadmaps;
pub mod shell;
pub mod sign_in;
pub mod terminal;
pub mod windmill;

use std::env;
use std::error::Error;
use std::path::PathBuf;
use std::time::Duration;

use crate::credentials::CredentialStore;
use crate::places::Places;
use crate::shell::Shell;
use crate::sign_in::SignIn;
use crate::terminal::tty;
use crate::windmill::Windmill;

const WINDMILL: &str = "https://windmill.works/mcp";
const PATIENCE: Duration = Duration::from_secs(30);

pub async fn run() -> Result<(), Box<dyn Error>> {
    if env::args_os().len() > 1 {
        return Err("it takes no arguments. Start `windmill-runner`, then type `help`".into());
    }

    let data = match env::var_os("XDG_DATA_HOME").filter(|folder| !folder.is_empty()) {
        Some(folder) => PathBuf::from(folder),
        None => env::home_dir().ok_or("the home folder is unknown")?.join(".local/share"),
    };
    let own_folder = data.join("windmill-runner");
    let endpoint = env::var("WINDMILL_ENDPOINT").unwrap_or_else(|_| WINDMILL.to_owned());

    let http = reqwest::Client::builder().timeout(PATIENCE).build()?;
    let credentials = CredentialStore::new(&own_folder.join("credentials.json"));
    let sign_in = SignIn::new(http.clone(), &endpoint, credentials.clone());
    let shell = Shell::new(
        http.clone(),
        &endpoint,
        credentials,
        Windmill::new(http, &endpoint, sign_in),
        Places::new(&own_folder.join("places.json")),
        env::current_dir()?,
        tty::read_keys(),
    );

    shell.run().await?;
    Ok(())
}
