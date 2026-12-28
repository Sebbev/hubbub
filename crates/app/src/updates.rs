//! Tells the user about newer versions, and installs them on Windows. Nothing
//! is ever installed or restarted without a click, since they could be live.

use crate::{
    hub::Hub,
    ui::{self, Look},
};
use chat_core::{
    Command, Event,
    update::{CURRENT, Release},
};
use gpui::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::text::TextView;
use std::path::Path;

/// Longer notes are for the page.
const NOTES: usize = 1500;

/// As many whole lines of the notes as there is room for, since a cut inside
/// one could split its Markdown.
fn shorten(notes: &str) -> String {
    let mut end = 0;
    for line in notes.split_inclusive('\n') {
        if end + line.len() > NOTES {
            break;
        }
        end += line.len();
    }
    match notes[..end].trim_end() {
        all if end == notes.len() => all.to_owned(),
        "" => notes.chars().take(NOTES).chain(['…']).collect(),
        some => format!("{some}\n\n…"),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// How much has been downloaded, in percent.
    Downloading(u8),
    Failed(String),
}

#[derive(Default)]
pub struct Updates {
    pub release: Option<Release>,
    pub step: Step,
}

impl Updates {
    fn busy(&self) -> bool {
        matches!(self.step, Step::Checking | Step::Downloading(_))
    }
}

/// Whether the installer put this copy here. Replacing any other copy would
/// install a second one beside it.
pub fn installed() -> bool {
    let folder = std::env::current_exe().ok();
    cfg!(windows) && folder.is_some_and(|exe| exe.with_file_name("unins000.exe").exists())
}

/// Starts the installer, which waits for this copy to close and opens the new one.
fn install(installer: &Path) -> std::io::Result<()> {
    std::process::Command::new(installer)
        .args(["/SILENT", "/NORESTART", "/update=1"])
        .spawn()
        .map(drop)
}

impl Hub {
    /// `asked` is whether the user did, and so wants to hear how it went.
    pub fn check_for_update(&mut self, asked: bool, cx: &mut Context<Self>) {
        if self.updates.busy() || !(asked || self.settings.check_for_updates) {
            return;
        }
        if asked {
            self.updates.step = Step::Checking;
            cx.notify();
        }
        self.command(Command::CheckForUpdate);
    }

    /// Whether pressing the button installs the update, or only opens its page.
    fn installs(&self) -> bool {
        let has_installer = |r: &Release| r.installer.is_some();
        self.can_install && self.updates.release.as_ref().is_some_and(has_installer)
    }

    pub fn update_now(&mut self, cx: &mut Context<Self>) {
        let Some(release) = self.updates.release.clone().filter(|_| !self.updates.busy()) else {
            return;
        };
        if self.installs() {
            self.updates.step = Step::Downloading(0);
            self.command(Command::DownloadUpdate(release));
        } else {
            cx.open_url(&release.page);
        }
        cx.notify();
    }

    pub fn update_event(&mut self, event: Event, cx: &mut Context<Self>) {
        let asked = self.updates.step == Step::Checking;
        match event {
            // An automatic check that ends while something is downloaded.
            Event::UpdateChecked(_) if matches!(self.updates.step, Step::Downloading(_)) => {}
            Event::UpdateChecked(Ok(release)) => {
                self.updates.step =
                    if asked && release.is_none() { Step::UpToDate } else { Step::Idle };
                self.updates.release = release;
            }
            Event::UpdateChecked(Err(error)) if asked => {
                self.updates.step = Step::Failed(format!("{error:#}"));
            }
            Event::UpdateProgress(percent) => self.updates.step = Step::Downloading(percent),
            Event::UpdateDownloaded(result) => {
                let started = result.and_then(|installer| Ok(install(&installer)?));
                match started {
                    Ok(()) => cx.quit(),
                    Err(error) => self.updates.step = Step::Failed(format!("{error:#}")),
                }
            }
            _ => {}
        }
        cx.notify();
    }
}

/// The part of Settings about updates.
pub fn section(hub: &Entity<Hub>, automatic: impl IntoElement, cx: &App) -> AnyElement {
    let p = ui::palette(cx);
    let state = hub.read(cx);
    let updates = &state.updates;
    let click = |id: &'static str, label, look, act: fn(&mut Hub, &mut Context<Hub>)| {
        let hub = hub.clone();
        ui::button(id, label, look, &p)
            .debug_selector(move || id.into())
            .on_click(move |_, _, cx| hub.update(cx, act))
    };
    let status = match &updates.step {
        Step::Checking => "Checking…".to_owned(),
        Step::UpToDate => "This is the newest version".into(),
        Step::Downloading(percent) => format!("Downloading… {percent}%"),
        Step::Failed(why) => why.clone(),
        Step::Idle => String::new(),
    };
    let check = click("check-updates", "Check now", Look::Plain, |hub, cx| {
        hub.check_for_update(true, cx);
    });
    let busy = updates.busy();
    div()
        .child(ui::setting(
            format!("Hubbub {CURRENT}"),
            status,
            div().when(!busy, |d| d.child(check)),
            &p,
        ))
        .when_some(updates.release.as_ref(), |d, release| {
            let (label, hint) = if state.installs() {
                ("Update", "Hubbub closes, updates and opens again")
            } else {
                ("Open download page", "Download it there and install it over this version")
            };
            let notes = shorten(&release.notes);
            let page = release.page.clone();
            d.child(ui::setting(
                format!("Version {} is out", release.version),
                hint,
                div().when(!busy, |d| {
                    d.child(click("update-now", label, Look::Primary, |hub, cx| {
                        hub.update_now(cx);
                    }))
                }),
                &p,
            ))
            .when(!notes.is_empty(), |d| {
                d.child(
                    div()
                        .debug_selector(|| "update-notes".into())
                        .pt(px(10.))
                        .child(TextView::markdown("update-notes", notes).selectable(true)),
                )
            })
            .child(
                div()
                    .id("update-page")
                    .py(px(10.))
                    .text_color(p.accent)
                    .cursor_pointer()
                    .child("See this version on GitHub")
                    .on_click(move |_, _, cx| cx.open_url(&page)),
            )
        })
        .child(ui::setting(
            "Check for updates automatically",
            "Asks GitHub when Hubbub starts and once a day. Nothing is installed until you say so.",
            automatic,
            &p,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{NOTES, shorten};

    #[test]
    fn long_notes_end_after_a_whole_line() {
        assert_eq!(shorten("**New**\n- One"), "**New**\n- One");
        let line = "- **Something** new\n";
        let short = shorten(&line.repeat(200));
        assert!(short.len() <= NOTES + "\n\n…".len() && short.ends_with("new\n\n…"), "{short}");
        assert_eq!(short.matches("**").count() % 2, 0);
        assert_eq!(shorten(&"é".repeat(NOTES * 2)).chars().count(), NOTES + 1);
    }
}
