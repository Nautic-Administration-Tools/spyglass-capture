use super::*;
use crate::page::Leave;
use crate::testing::{hidden, net::Server, planner, views, wants_shots, Stage, World};
use spyglass_core::{
    history::{History, Query},
    Bitmap,
};
use std::{io::Write, path::Path, time::Duration};

const KEY: &str = "fictional-key-4711";

/// A destination file as people get it, for the server on this computer.
fn sxcu(world: &World, name: &str, host: &str) -> PathBuf {
    let text = format!(
        r#"{{"Version":"15.0.0","Name":"{name}","DestinationType":"ImageUploader",
        "RequestMethod":"POST","RequestURL":"http://{host}/upload","Body":"MultipartFormData",
        "FileFormName":"file","Headers":{{"Authorization":"Bearer {KEY}"}},"URL":"{{response}}"}}"#
    );
    let file = world.folder.path().join(format!("{name}.sxcu"));
    std::fs::write(&file, text).unwrap();
    file
}

fn add(stage: &mut Stage, world: &World, file: &Path) {
    *world.desktop.file.lock().unwrap() = Some(file.into());
    stage.click("Add from file");
    stage.click("Add");
}

fn asks(stage: &Stage) -> bool {
    stage.has("Send it outside this computer?")
}

#[test]
fn from_a_destination_file_to_a_link_with_one_question() {
    let server = Server::answering("200 OK", "", "https://img.example/1.png");
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    world.leave(&file, 0, "Berths");
    let history = History::open(&world.services.paths.history_file()).unwrap();
    let inbox = spyglass_core::inbox::Inbox::new(world.services.paths.inbox());
    history.take_in(&inbox).unwrap();

    let mut stage = world.open(SharePage::of_file(file.clone()));
    stage.wait_for("Choose where your pictures may go");
    let destination = sxcu(&world, "Example Images", &server.host());
    *world.desktop.file.lock().unwrap() = Some(destination);
    stage.click("Add from file");
    // The window shows what is really in the file.
    stage.wait_for("Add \"Example Images\"?");
    assert!(stage.has(&format!(
        "Sends the captures you choose to {}",
        server.host()
    )));
    assert!(stage.has("already contains a key"));
    assert!(stage.has("not verified"));
    stage.click("Add");
    stage.wait_for(&format!("Goes to the server {}", server.host()));
    stage.settle();
    assert_eq!(server.connections(), 0, "adding sends nothing");

    stage.click("Share to Example Images");
    assert!(asks(&stage));
    assert_eq!(server.connections(), 0, "the question comes first");
    stage.click(&format!("Yes, send to {}", server.host()));
    stage.wait_for("Your picture is shared");
    let request = server.only_request();
    assert_eq!(request.header("authorization"), format!("Bearer {KEY}"));
    stage.click("Copy link");
    stage.wait_for("Copied. You can paste it now.");
    let copied = world.clipboard.text.lock().unwrap().clone();
    assert_eq!(copied.as_deref(), Some("https://img.example/1.png"));
    let entries = history.page(&Query::default(), 0, 5).unwrap().entries;
    assert_eq!(entries[0].link, copied);

    // The second time there is no question.
    let mut stage = world.open(SharePage::of_file(file.clone()));
    stage.wait_for("Goes to the server");
    stage.settle();
    stage.click("Share to Example Images");
    assert!(!asks(&stage));
    stage.wait_for("Your picture is shared");
    assert_eq!(server.requests().len(), 2);
    assert!(file.exists());
    // The key is in the store, and in no file.
    assert_eq!(world.keys.len(), 1);
    let state = std::fs::read(world.services.paths.data().join("sharing.json")).unwrap();
    assert!(!String::from_utf8(state).unwrap().contains(KEY));
}

/// Everything that a server gets, decoded again.
fn picture_in(body: &[u8]) -> Bitmap {
    let start = body.windows(4).position(|w| w == b"\x89PNG").unwrap();
    spyglass_render::decode(&body[start..]).unwrap()
}

#[test]
fn a_hidden_area_does_not_reach_the_server() {
    let server = Server::answering("200 OK", "", "https://img.example/1.png");
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut edit = world.services.library.open(&file).unwrap();
    edit.document = hidden();
    // Still waiting in the autosaver, as when somebody shares right after hiding something.
    world.services.saver.changed(edit);
    let mut stage = world.open(SharePage::of_file(file.clone()));
    let destination = sxcu(&world, "Example Images", &server.host());
    add(&mut stage, &world, &destination);
    stage.wait_for("Goes to the server");
    stage.settle();
    share_now(&mut stage, &server);
    stage.wait_for("Your picture is shared");
    let sent = picture_in(&server.only_request().body);
    assert_eq!(sent, spyglass_render::render(&planner(0), &hidden()));
    assert_ne!(sent, planner(0));
}

fn share_now(stage: &mut Stage, server: &Server) {
    stage.click("Share to Example Images");
    stage.click(&format!("Yes, send to {}", server.host()));
}

#[test]
fn a_failure_keeps_the_capture_and_waits_for_the_user() {
    let server = Server::answering("500 Internal Server Error", "", "no");
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(SharePage::of_file(file.clone()));
    let destination = sxcu(&world, "Example Images", &server.host());
    add(&mut stage, &world, &destination);
    stage.wait_for("Goes to the server");
    stage.settle();
    share_now(&mut stage, &server);
    stage.wait_for("The picture was not shared");
    assert!(stage.has("Your capture is safe"));
    stage.settle();
    assert_eq!(server.requests().len(), 1, "it never tries again by itself");
    stage.click("Try again");
    stage.until("the second try", |_| server.requests().len() == 2);
    stage.wait_for("The picture was not shared");
    stage.click("Choose another destination");
    stage.wait_for("Where to?");
    assert!(file.exists());
}

#[test]
fn sending_can_be_cancelled() {
    let server = Server::start(|_, stream| {
        std::thread::sleep(Duration::from_secs(4));
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
    });
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(SharePage::of_file(file));
    let destination = sxcu(&world, "Example Images", &server.host());
    add(&mut stage, &world, &destination);
    stage.wait_for("Goes to the server");
    stage.settle();
    share_now(&mut stage, &server);
    stage.wait_for("Sending to Example Images");
    stage.click("Cancel");
    stage.wait_for("The picture was not shared");
    assert!(stage.has("cancelled"));
}

#[test]
fn a_folder_needs_no_question() {
    let world = World::new();
    let target = world.folder.path().join("team");
    std::fs::create_dir(&target).unwrap();
    let file = world.capture("Berths", &planner(0));
    *world.desktop.folder.lock().unwrap() = Some(target.clone());
    let mut stage = world.open(SharePage::of_file(file.clone()));
    stage.click("Choose folder");
    stage.wait_for("Goes to the folder");
    stage.settle();
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
    stage.click("Save a copy there");
    stage.wait_for("The copy is in the folder");
    let copy = target.join("Berths.png");
    assert_eq!(std::fs::read(&copy).unwrap(), std::fs::read(&file).unwrap());
    stage.click("Show in folder");
    stage.until("the folder", |_| world.shown() == [copy.clone()]);
    stage.click("Close");
    assert!(matches!(stage.wishes()[..], [Wish::Close]));
}

/// Most people want to send it to somebody, and have no server.
#[test]
fn who_has_no_destination_can_copy_and_paste() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(SharePage::of_file(file));
    stage.click("Copy the picture");
    stage.wait_for("Copied. You can paste it now.");
    let copied = world.clipboard.image.lock().unwrap().take();
    assert_eq!(copied, Some(planner(0)));
}

#[test]
fn escape_means_no_and_enter_does_not_send() {
    let server = Server::answering("200 OK", "", "https://img.example/1.png");
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(SharePage::of_file(file));
    let destination = sxcu(&world, "Example Images", &server.host());
    add(&mut stage, &world, &destination);
    stage.wait_for("Goes to the server");
    stage.settle();
    for key in [egui::Key::Escape, egui::Key::Enter] {
        stage.click("Share to Example Images");
        assert!(asks(&stage) && stage.is_announced("Send it outside"));
        stage.steps(3);
        stage.key(egui::Modifiers::NONE, key);
        stage.steps(3);
        assert!(!asks(&stage), "{key:?} goes back");
    }
    assert_eq!(server.connections(), 0);
}

/// The user chose another destination just before pressing Share, and it was read a moment later.
#[test]
fn a_yes_never_counts_for_another_destination() {
    let named = Server::answering("200 OK", "", "https://img.example/1.png");
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let team = world.folder.path().join("team");
    std::fs::create_dir(&team).unwrap();
    let mut stage = world.open(SharePage::of_file(file.clone()));
    let destination = sxcu(&world, "Example Images", &named.host());
    add(&mut stage, &world, &destination);
    stage.wait_for("Goes to the server");
    stage.settle();
    // The dialog for the folder is still open while the user goes on.
    let mut slow = world.desktop.folder.lock().unwrap();
    stage.click("Use a folder");
    stage.click("Share to Example Images");
    assert!(asks(&stage));
    *slow = Some(team.clone());
    drop(slow);
    stage.settle();
    stage.click(&format!("Yes, send to {}", named.host()));
    stage.wait_for("Your picture is shared");
    assert_eq!(named.requests().len(), 1);
    assert_eq!(std::fs::read_dir(&team).unwrap().count(), 0);
}

/// The user turned it off in the settings while this window was open.
#[test]
fn nothing_goes_to_a_plugin_that_was_turned_off() {
    let server = Server::answering("200 OK", "", "https://img.example/1.png");
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(SharePage::of_file(file));
    let destination = sxcu(&world, "Example Images", &server.host());
    add(&mut stage, &world, &destination);
    stage.wait_for("Goes to the server");
    stage.settle();
    stage.click("Share to Example Images");
    let plugins = &world.services.plugins;
    let id = plugins.list().unwrap().remove(0).id;
    plugins.set_enabled(&id, false).unwrap();
    world.services.reload_tools();
    stage.click(&format!("Yes, send to {}", server.host()));
    stage.wait_for("Its plugin was turned off or removed");
    stage.settle();
    assert_eq!(server.connections(), 0);
}

/// Without this, the upload stopped halfway and nothing told about it.
#[test]
fn a_new_destination_does_not_stop_a_picture_that_is_on_its_way() {
    let server = Server::start(|_, stream| {
        std::thread::sleep(Duration::from_millis(1500));
        let body = "https://img.example/1.png";
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
        let _ = stream.write_all((head + body).as_bytes());
    });
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(SharePage::of_file(file));
    let first = sxcu(&world, "Example Images", &server.host());
    add(&mut stage, &world, &first);
    stage.wait_for("Goes to the server");
    stage.settle();
    // The dialog is still open when the user presses Share.
    let second = sxcu(&world, "Other Images", "127.0.0.1:9");
    let mut slow = world.desktop.file.lock().unwrap();
    stage.click("Add from file");
    share_now(&mut stage, &server);
    stage.wait_for("Sending to Example Images");
    *slow = Some(second);
    drop(slow);
    stage.click("Add");
    stage.wait_for("Your picture is shared");
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn closing_while_sending_waits_until_it_stopped() {
    let server = Server::start(|_, stream| {
        std::thread::sleep(Duration::from_secs(4));
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
    });
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let mut stage = world.open(SharePage::of_file(file));
    let destination = sxcu(&world, "Example Images", &server.host());
    add(&mut stage, &world, &destination);
    stage.wait_for("Goes to the server");
    stage.settle();
    share_now(&mut stage, &server);
    stage.wait_for("Sending to Example Images");
    let (ctx, services) = (stage.h.ctx.clone(), world.services.clone());
    let page = &mut stage.h.state_mut().page;
    assert_eq!(page.may_close(&ctx, &services), Leave::Wait);
    let start = std::time::Instant::now();
    while page.may_close(&ctx, &services) != Leave::Yes {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(start.elapsed() < Duration::from_secs(3), "it was cancelled");
}

#[test]
fn a_file_that_is_no_destination_is_refused() {
    let world = World::new();
    let file = world.capture("Berths", &planner(0));
    let bad = world.folder.path().join("bad.sxcu");
    std::fs::write(&bad, "{}").unwrap();
    *world.desktop.file.lock().unwrap() = Some(bad);
    let mut stage = world.open(SharePage::of_file(file));
    stage.click("Add from file");
    stage.wait_for("This file was not added");
    stage.shot("share-bad-file-light");
    stage.click("Close");
    stage.wait_for("Choose where your pictures may go");
}

/// Sets a fictional public server without sending anything to it.
fn example(world: &World, stage: &mut Stage, name: &str, host: &str) {
    let file = sxcu(world, name, host);
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("http://", "https://")).unwrap();
    *world.desktop.file.lock().unwrap() = Some(file);
    stage.click("Add from file");
    stage.wait_for("not verified");
}

#[test]
fn pictures_of_sharing() {
    if !wants_shots() {
        return;
    }
    for (view, end) in views() {
        let world = World::new();
        let file = world.capture("2026-12-24 10.14.00 Planner", &planner(0));
        let mut stage = world.open_as(SharePage::of_file(file.clone()), view);
        stage.wait_for("Choose where your pictures may go");
        stage.settle();
        stage.shot(&format!("share-first-{end}"));
        example(&world, &mut stage, "Example Images", "api.images.example");
        stage.shot(&format!("share-permission-{end}"));
        stage.click("Add");
        stage.wait_for("Goes to the server");
        stage.settle();
        stage.shot(&format!("share-choose-{end}"));
        stage.click("Share to Example Images");
        assert!(asks(&stage));
        stage.shot(&format!("share-question-{end}"));

        let shot = |step: Step, name: &str| {
            let mut page = SharePage::of_file(file.clone());
            page.step = step;
            let mut stage = world.open_as(page, view);
            stage.settle();
            stage.shot(&format!("share-{name}-{end}"));
        };
        shot(
            Step::Done(Shared {
                link: Some("https://images.example/i/8f3k2/harbour-week-52.png".into()),
                delete_link: Some("https://images.example/delete/8f3k2".into()),
            }),
            "done",
        );
        let why = "The server api.images.example did not answer in time. Check your connection";
        shot(Step::Failed(Problem::new(why, "timeout")), "failed");
        let mut work = Work::default();
        let ctx = egui::Context::default();
        work.start(&ctx, |job| {
            job.progress(40);
            std::thread::sleep(Duration::from_secs(20));
            Err(Problem::new("", ""))
        });
        shot(Step::Sending(work), "sending");
    }
}
