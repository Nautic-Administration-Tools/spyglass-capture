//! What Spyglass is, how to support it and what is new. The news is the changelog of this build,
//! so nothing is asked from the internet.
use crate::{
    page::{Notice, Page, Wish},
    services::Services,
    theme::{
        self, color, controls,
        widgets::{Action, Look},
    },
};
use eframe::egui::{self, vec2, CentralPanel, ScrollArea, Ui, Vec2};
use spyglass_core::release;
use spyglass_ui_model::{icons::Icon, studio::View};
use std::sync::Arc;

const SIZE: Vec2 = vec2(620.0, 640.0);
/// The same address as in the settings.
pub const TIPS: &str = "https://ko-fi.com/mimocode";
const CHANGES: &str = include_str!("../../../CHANGELOG.md");

const STORY: [&str; 3] = [
    "Every button here was paid for twice: once in evenings, and once in tokens. The AI that \
     helps build Spyglass reads the code, thinks, writes, breaks a test, apologises and reads \
     the code again. It is very polite about it, and it sends the bill for every word.",
    "A screenshot takes you one second. Teaching a program to take it properly took a small \
     mountain of tokens, and the mountain is still growing.",
    "Spyglass is free while it is in beta. If it saved you some time, a coffee keeps the captain \
     awake and the robot fed. The robot does not drink coffee, but it enjoys the thought.",
];

#[derive(Default)]
pub struct AboutPage {
    notice: Notice,
}

/// A line of the changelog without the marks of Markdown.
fn plain(line: &str) -> String {
    let mut text = line.replace("**", "").replace('`', "");
    // `[words](address)` keeps the words.
    while let Some(middle) = text.find("](") {
        let end = text[middle..].find(')').map(|at| middle + at);
        let start = text[..middle].rfind('[');
        let (Some(start), Some(end)) = (start, end) else {
            break;
        };
        text.replace_range(middle..=end, "");
        text.remove(start);
    }
    text
}

fn news(ui: &mut Ui) {
    let releases = CHANGES.find("\n## ").map_or("", |at| &CHANGES[at..]);
    for line in releases.lines().filter(|l| !l.trim().is_empty()) {
        if let Some(release) = line.strip_prefix("## ") {
            ui.add_space(10.0);
            controls::title(ui, &plain(release));
        } else if let Some(item) = line.strip_prefix("- ") {
            controls::text(ui, &format!("• {}", plain(item)));
        } else {
            controls::muted(ui, &plain(line.trim_start_matches('#').trim()));
        }
    }
}

impl Page for AboutPage {
    fn title(&self) -> String {
        "About - Spyglass Capture".into()
    }
    fn size(&self) -> Vec2 {
        SIZE
    }
    fn shows(&self, view: &View) -> bool {
        *view == View::About
    }

    fn show(&mut self, ui: &mut Ui, services: &Arc<Services>) -> Vec<Wish> {
        let p = theme::current(ui.ctx());
        let frame = egui::Frame::new()
            .fill(color(p.base))
            .inner_margin(egui::Margin::symmetric(20, 14));
        CentralPanel::default().frame(frame).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                controls::heading(ui, "Spyglass Capture");
                controls::muted(ui, release::label());
                for part in STORY {
                    ui.add_space(8.0);
                    controls::text(ui, part);
                }
                ui.add_space(10.0);
                let coffee = Action::new(Icon::Share, "Buy me a coffee on Ko-fi");
                if coffee.look(Look::Main).show(ui).clicked() {
                    // The file manager hands a web address to the browser.
                    if let Err(error) = services.desktop.open_file(TIPS.as_ref()) {
                        self.notice.set(error.to_string());
                    }
                }
                controls::muted(ui, TIPS);
                if let Some(text) = self.notice.text(ui.ctx()) {
                    controls::announce(&controls::one_line(ui, &text, false));
                }
                ui.add_space(14.0);
                controls::heading(ui, "What is new");
                news(ui);
            });
        });
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{views, wants_shots, World};

    #[test]
    fn pictures_of_the_about_page() {
        if !wants_shots() {
            return;
        }
        for (view, end) in views() {
            let world = World::new();
            let mut stage = world.open_as(AboutPage::default(), view);
            stage.settle();
            stage.shot(&format!("about-{end}"));
        }
    }

    /// A release without news in the About page must not be made.
    #[test]
    fn the_news_tells_about_this_version() {
        let version = release::number();
        assert!(CHANGES.contains(&format!("\n## {version}")), "{version}");
        // The manual names the version too.
        let guide = include_str!("../../../docs/user-guide.md");
        assert!(guide.contains(&format!("version {}.", release::label())));
        assert_eq!(plain("- **A** [link](docs/a.md) `x`"), "- A link x");
    }
}
