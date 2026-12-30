use base64::Engine;
use base64::prelude::BASE64_STANDARD;

// What the browser shows when the sign-in is over. The runner serves it once and stops listening,
// so its pictures are inside it. It holds nothing from the address, where any website can put its own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastPage {
    SignedIn,
    Declined,
    Failed,
    // For an address that is not this sign-in's answer.
    Unknown,
}

impl LastPage {
    const TEMPLATE: &'static str = include_str!("../assets/last-page.html");
    const MARK: &'static [u8] = include_bytes!("../assets/brand-mark.svg");
    const NIGHT_MARK: &'static [u8] = include_bytes!("../assets/brand-mark-night.svg");
    const ICON: &'static [u8] = include_bytes!("../assets/favicon-32.png");

    pub fn html(self) -> String {
        let (heading, next) = match self {
            LastPage::SignedIn => (
                "You’re signed in",
                "Go back to your terminal. You can close this page.",
            ),
            LastPage::Declined => (
                "No changes made",
                "To sign in, start again from your terminal.",
            ),
            LastPage::Failed => (
                "That didn’t work",
                "Your terminal says why. You can try again there.",
            ),
            LastPage::Unknown => (
                "That page isn’t here",
                "To sign in, go back to your terminal.",
            ),
        };

        Self::TEMPLATE
            .replace("{{heading}}", heading)
            .replace("{{next}}", next)
            .replace("{{mark}}", &BASE64_STANDARD.encode(Self::MARK))
            .replace("{{night-mark}}", &BASE64_STANDARD.encode(Self::NIGHT_MARK))
            .replace("{{icon}}", &BASE64_STANDARD.encode(Self::ICON))
    }

    // The policy lets the browser use what is inside the page and fetch nothing.
    pub fn response(self) -> String {
        let status = match self {
            LastPage::SignedIn | LastPage::Declined | LastPage::Failed => "200 OK",
            LastPage::Unknown => "404 Not Found",
        };
        let html = self.html();

        format!(
            "HTTP/1.1 {status}\r\n\
             Content-Type: text/html; charset=utf-8\r\n\
             Content-Length: {}\r\n\
             Content-Security-Policy: default-src 'none'; img-src data:; style-src 'unsafe-inline'\r\n\
             Connection: close\r\n\r\n{html}",
            html.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> [LastPage; 4] {
        [
            LastPage::SignedIn,
            LastPage::Declined,
            LastPage::Failed,
            LastPage::Unknown,
        ]
    }

    // Everything that stands between the two, wherever they come.
    fn find_between<'a>(html: &'a str, start: &str, end: &str) -> Vec<&'a str> {
        let after = html.split(start).skip(1);

        after.filter_map(|rest| rest.split(end).next()).collect()
    }

    #[test]
    fn each_page_says_what_happened_and_what_to_do_next() {
        let words = all().map(|page| {
            let html = page.html();
            let title = find_between(&html, "<title>", "</title>").concat();
            let heading = find_between(&html, "<h1>", "</h1>").concat();
            let next = find_between(&html, "<p>", "</p>").concat();
            format!("{title} | {heading} | {next}")
        });

        assert_eq!(
            words,
            [
                "You’re signed in — Windmill | You’re signed in | Go back to your terminal. You can close this page.",
                "No changes made — Windmill | No changes made | To sign in, start again from your terminal.",
                "That didn’t work — Windmill | That didn’t work | Your terminal says why. You can try again there.",
                "That page isn’t here — Windmill | That page isn’t here | To sign in, go back to your terminal.",
            ]
        );
    }

    #[test]
    fn a_page_has_the_mark_inside_it_and_asks_for_nothing() {
        for page in all() {
            let html = page.html();
            let icon = find_between(&html, "href=\"data:image/png;base64,", "\"");
            let night_mark = find_between(&html, "srcset=\"data:image/svg+xml;base64,", "\"");
            let mark = find_between(&html, "src=\"data:image/svg+xml;base64,", "\"");
            let pictures = [icon, night_mark, mark].concat();
            let pictures: Vec<Vec<u8>> =
                pictures.iter().map(|picture| BASE64_STANDARD.decode(picture).unwrap()).collect();

            assert_eq!(
                pictures,
                [LastPage::ICON, LastPage::NIGHT_MARK, LastPage::MARK]
            );
            assert_eq!(html.matches("href=").count(), 1);
            assert_eq!(html.matches("src=").count(), 1);
            assert_eq!(html.matches("srcset=").count(), 1);
            for asking in ["//", "url(", "@import", "<script", "<iframe", "<form", "{{"] {
                assert!(!html.contains(asking), "{page:?} has {asking}");
            }
        }
    }
}
