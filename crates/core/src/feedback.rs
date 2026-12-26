//! Where people can tell what's wrong or missing.

use crate::update::CURRENT;

const PAGE: &str = "https://github.com/Sebbev/hubbub/issues/new";

/// Opens a report with what is nearly always asked for already written. Whoever
/// reports sees all of it, and nothing is sent until they say so on the page.
pub fn link(system: &str) -> String {
    let text = format!(
        "**What happened, or what is missing?**\n\n\n\n\
         **What did you do right before?** (if something went wrong)\n\n\n\n\
         ---\nEveryone can read this page, so leave out anything private.\n\
         Hubbub {CURRENT} on {system}"
    );
    let url = reqwest::Url::parse_with_params(PAGE, [("body", text)]);
    url.map_or(PAGE.into(), Into::into)
}

#[cfg(test)]
mod tests {
    #[test]
    fn fills_in_the_versions() {
        let link = super::link("Windows 10.0.26100 & more");
        let url = reqwest::Url::parse(&link).unwrap();
        assert_eq!((url.host_str(), url.path()), (Some("github.com"), "/Sebbev/hubbub/issues/new"));
        let fields: Vec<_> = url.query_pairs().collect();
        assert_eq!(fields.len(), 1);
        let end = format!("Hubbub {} on Windows 10.0.26100 & more", super::CURRENT);
        assert!(fields[0].1.ends_with(&end));
    }
}
