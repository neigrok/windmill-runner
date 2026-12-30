use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use windmill_runner::credentials::CredentialStore;
use windmill_runner::last_page::LastPage;
use windmill_runner::login::{Login, LoginError};
use windmill_runner::sign_in::{SignIn, SignInError};

use crate::stand_in::StandIn;

const HOUR: Duration = Duration::from_secs(3600);

#[tokio::test]
async fn a_person_who_says_yes_in_the_browser_is_signed_in() {
    let windmill = StandIn::new().await;
    let folder = tempfile::tempdir().unwrap();
    let store = CredentialStore::new(&folder.path().join("own/credentials.json"));
    let sign_in = SignIn::new(reqwest::Client::new(), &windmill.endpoint, store);
    assert!(!sign_in.is_there());

    let login = sign_in.begin().await.unwrap();
    let browser = reqwest::get(login.url().clone());
    let (page, finished) = tokio::join!(browser, sign_in.finish(login));

    finished.unwrap();
    assert_eq!(
        page.unwrap().text().await.unwrap(),
        LastPage::SignedIn.html()
    );
    assert!(sign_in.is_there());
    assert!(sign_in.token().await.is_ok_and(|token| token.as_str() == "access-1"));
}

#[tokio::test]
async fn an_address_that_is_not_the_answer_is_turned_away_and_none_of_it_is_repeated() {
    let windmill = StandIn::new().await;
    let folder = tempfile::tempdir().unwrap();
    let store = CredentialStore::new(&folder.path().join("own/credentials.json"));
    let login = Login::new(reqwest::Client::new(), &windmill.endpoint).await.unwrap();
    let sent = |name: &str| {
        let (_, value) = login.url().query_pairs().find(|(key, _)| key == name).unwrap();
        value.into_owned()
    };
    let (back, state) = (sent("redirect_uri"), sent("state"));
    let open = async |address: String| {
        let page = reqwest::get(address).await.unwrap();
        (page.status().as_u16(), page.text().await.unwrap())
    };
    let browser = async {
        [
            open(format!("{back}/<b>else</b>?state={state}")).await,
            open(format!("{back}?code=<b>forged</b>&state=<b>forged</b>")).await,
            open(format!(
                "{back}?error=access_denied&error_description=<b>words</b>&state={state}"
            ))
            .await,
        ]
    };

    let (pages, ended) = tokio::join!(browser, login.finish(&store));

    assert_eq!(
        pages,
        [
            (404, LastPage::Unknown.html()),
            (404, LastPage::Unknown.html()),
            (200, LastPage::Declined.html()),
        ]
    );
    assert!(matches!(ended, Err(LoginError::Declined)));
}

#[tokio::test]
async fn a_sign_in_that_could_not_be_kept_is_not_called_one() {
    let windmill = StandIn::new().await;
    let folder = tempfile::tempdir().unwrap();
    fs::write(
        folder.path().join("own"),
        "a file where the folder should be",
    )
    .unwrap();
    let store = CredentialStore::new(&folder.path().join("own/credentials.json"));
    let login = Login::new(reqwest::Client::new(), &windmill.endpoint).await.unwrap();

    let browser = reqwest::get(login.url().clone());
    let (page, ended) = tokio::join!(browser, login.finish(&store));

    assert_eq!(page.unwrap().text().await.unwrap(), LastPage::Failed.html());
    assert!(matches!(ended, Err(LoginError::Unkept(_))));
}

#[tokio::test]
async fn a_token_that_ran_out_is_renewed_once_for_all_runners() {
    let windmill = StandIn::new().await;
    let folder = tempfile::tempdir().unwrap();
    let store = windmill.sign_in(folder.path(), Duration::ZERO).await;
    let runner = || SignIn::new(reqwest::Client::new(), &windmill.endpoint, store.clone());
    let (one, two) = (runner(), runner());

    let (first, second) = tokio::join!(one.token(), two.token());

    assert!(first.is_ok_and(|token| token.as_str() == "access-1"));
    assert!(second.is_ok_and(|token| token.as_str() == "access-1"));
    assert_eq!(windmill.turns(), 1);
}

#[tokio::test]
async fn a_renewal_that_nobody_waits_for_any_more_still_reaches_the_disk() {
    let windmill = StandIn::new().await;
    let folder = tempfile::tempdir().unwrap();
    let store = windmill.sign_in(folder.path(), Duration::ZERO).await;
    let sign_in = SignIn::new(reqwest::Client::new(), &windmill.endpoint, store);
    let renewed_at_windmill = async {
        while windmill.turns() == 0 {
            tokio::task::yield_now().await;
        }
    };

    tokio::select! {
        _ = sign_in.token() => panic!("nobody turned away"),
        () = renewed_at_windmill => {}
    }
    sign_in.settle().await;

    assert!(sign_in.token().await.is_ok_and(|token| token.as_str() == "access-1"));
    assert_eq!(windmill.turns(), 1);
}

#[tokio::test]
async fn a_sign_in_that_ended_is_told_apart() {
    let windmill = StandIn::new().await;
    let folder = tempfile::tempdir().unwrap();
    let store = windmill.sign_in(folder.path(), Duration::ZERO).await;
    windmill.end();

    let ended = SignIn::new(reqwest::Client::new(), &windmill.endpoint, store).token().await;

    assert!(matches!(ended, Err(SignInError::SignedOut)));
}

#[tokio::test]
async fn only_the_user_can_read_the_sign_in() {
    let windmill = StandIn::new().await;
    let folder = tempfile::tempdir().unwrap();
    windmill.sign_in(folder.path(), HOUR).await;
    let mode =
        |path: &str| fs::metadata(folder.path().join(path)).unwrap().permissions().mode() & 0o777;

    assert_eq!((mode("own"), mode("own/credentials.json")), (0o700, 0o600));
}
