//! Notifications of a phone, shown as those of Punch. Their words come from
//! other apps and from whoever writes to them, so they are text and nothing else.

use notify_rust::Notification;

/// What the system knows Punch by.
#[cfg(not(target_os = "linux"))]
const APP: &str = "io.github.mannansaood.punch";

/// Blocks for a moment.
pub fn show(title: &str, text: &str) -> anyhow::Result<()> {
    let mut it = Notification::new();
    it.appname("Punch").summary(title);
    #[cfg(windows)]
    {
        // Only the installer makes it known to Windows, which shows nothing for
        // an app that it does not know.
        if !cfg!(debug_assertions) {
            it.app_id(APP);
        }
        // The first line below the title. The other one would be after a gap.
        it.subtitle(text);
    }
    #[cfg(target_os = "macos")]
    {
        // Only the first call counts.
        let _ = notify_rust::set_application(APP);
        it.body(text);
    }
    #[cfg(target_os = "linux")]
    {
        let known = notify_rust::get_capabilities();
        // If nobody knows, rather `&lt;` than a link.
        match known.map_or(true, |all| all.iter().any(|it| it == "body-markup")) {
            true => it.body(&without_markup(text)),
            false => it.body(text),
        };
        it.icon("punch-app");
    }
    it.show()?;
    Ok(())
}

/// Linux desktops may read the text as HTML, with links and pictures.
#[cfg(any(target_os = "linux", test))]
fn without_markup(text: &str) -> String {
    let text = text.replace('&', "&amp;");
    text.replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_stays_text() {
        let odd = r#"<a href="x">1 & 2</a>"#;
        let safe = r#"&lt;a href="x"&gt;1 &amp; 2&lt;/a&gt;"#;
        assert_eq!(without_markup(odd), safe);
    }

    /// Shows one on this computer.
    #[test]
    #[ignore = "somebody has to look"]
    fn one_is_shown() {
        show("Pixel, Chat: Anna", "<b>Lunch</b> at one & a walk?").unwrap();
    }
}
