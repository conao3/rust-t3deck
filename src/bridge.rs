//! The script injected into the T3 Code page.

/// Marks the injected element, so that tests and people can find it.
pub const MARKER: &str = "data-t3deck-bridge";

const SOURCE: &str = include_str!("bridge.js");

/// The deck page imports the same file as a module.
const INTERCEPTOR: &str = include_str!("../frontend/src/interceptor.js");

/// The tests of the frontend import the same file as a module.
const OBSERVER: &str = include_str!("../frontend/src/observer.js");

/// The bridge element for a deck at `deck_origin`.
pub fn element(deck_origin: &str) -> String {
    let origin = serde_json::to_string(deck_origin).expect("a JSON string");
    let inline = |module: &str| module.replacen("export function", "function", 1);
    let script = SOURCE
        .replace("\"__T3DECK_ORIGIN__\"", &origin)
        .replace("/* __T3DECK_INTERCEPTOR__ */", &inline(INTERCEPTOR))
        .replace("/* __T3DECK_OBSERVER__ */", &inline(OBSERVER));
    format!("<script {MARKER}>{script}</script>")
}

/// Puts `element` before every other script: at the start of `<head>`, or after the doctype when
/// the page has no `<head>`.
pub fn inject(html: &str, element: &str) -> String {
    let at = tag_end(html, "<head")
        .or_else(|| tag_end(html, "<html"))
        .or_else(|| tag_end(html, "<!doctype"))
        .unwrap_or(0);
    format!("{}{element}{}", &html[..at], &html[at..])
}

/// The position after the first `tag`, given without its `>`.
fn tag_end(html: &str, tag: &str) -> Option<usize> {
    let lower = html.to_ascii_lowercase();
    let start = lower.match_indices(tag).find_map(|(at, _)| {
        let after = at + tag.len();
        // `<head` also begins `<header`.
        lower[after..]
            .starts_with(|c: char| c == '>' || c.is_ascii_whitespace())
            .then_some(after)
    })?;
    Some(start + lower[start..].find('>')? + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bridge_comes_first_in_the_head() {
        for (html, expected) in [
            (
                "<!doctype html><html><head><script>1</script></head>",
                "<!doctype html><html><head>#<script>1</script></head>",
            ),
            (
                "<HTML lang=\"en\"><HEAD data-x>\n<title>é</title>",
                "<HTML lang=\"en\"><HEAD data-x>#\n<title>é</title>",
            ),
            (
                "<!doctype html><html><body><header>x</header>",
                "<!doctype html><html>#<body><header>x</header>",
            ),
            ("<!doctype html><p>x", "<!doctype html>#<p>x"),
            ("plain", "#plain"),
        ] {
            assert_eq!(inject(html, "#"), expected);
        }
    }

    #[test]
    fn the_element_names_the_deck_origin_and_ends_once() {
        let element = element("http://127.0.0.1:4000");
        assert!(element.contains("\"http://127.0.0.1:4000\""));
        assert!(!element.contains("__T3DECK_"));
        assert!(element.contains("function createInterceptor"));
        assert!(element.contains("function createHostObserver"));
        assert!(!element.contains("export "));
        assert_eq!(element.matches("</script>").count(), 1);
    }
}
