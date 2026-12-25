//! Following devices and programs, and the list of what can be recorded. No Windows calls.
mod common;

use common::*;
use spyglass_core::{
    audio::{AudioSource, FoundSource},
    recording::{line, Report, Request},
};
use spyglass_platform::recording::{Clock, Session};
use spyglass_recorder::{
    listing::Listing,
    serve,
    sources::{level, roots, Sources},
};
use std::{io::Write, rc::Rc, time::Duration};

/// Steps through `ms` and returns how many packets each source gave.
fn run(sources: &mut Sources, time: &Time, ms: i64) -> Vec<usize> {
    let mut packets = vec![0; sources.len()];
    for _ in 0..ms / 10 {
        time.pass(10);
        sources.look(time.now());
        sources.read(time.now(), |source, _, _| packets[source] += 1);
    }
    packets
}

fn world(list: &[AudioSource]) -> (Time, System, Sources) {
    let time = Time::default();
    let system = System::new(Rc::new(time.clone()));
    let sources = Sources::new(Rc::new(system.clone()), list, 0);
    (time, system, sources)
}

#[test]
fn the_default_devices_are_followed_and_come_back() {
    let list = [AudioSource::DefaultSpeakers, AudioSource::DefaultMicrophone];
    let (time, system, mut sources) = world(&list);
    run(&mut sources, &time, 2000);
    assert_eq!(sources.missing(), None);
    assert_eq!(system.world.borrow().opened, ["speakers", "mic"]);

    let mut world = system.world.borrow_mut();
    world.plug("headset", 100);
    world.default_speakers = Some("headset".into());
    world.plugged.remove("mic");
    drop(world);
    let packets = run(&mut sources, &time, 3000);
    assert_eq!(system.world.borrow().opened[2], "headset");
    assert!(packets[0] > 280 && packets[1] == 0, "{packets:?}");
    assert_eq!(sources.missing().unwrap(), "No sound from your microphone");

    system.world.borrow_mut().plug("mic", 2_000);
    let packets = run(&mut sources, &time, 3000);
    assert!(packets[1] > 180, "{packets:?}");
    assert_eq!(sources.missing(), None);
}

#[test]
fn a_chosen_device_is_picked_up_when_it_returns() {
    let list = [AudioSource::Microphone {
        id: "mic usb".into(),
        name: "USB mic".into(),
    }];
    let (time, system, mut sources) = world(&list);
    assert_eq!(sources.missing().unwrap(), "No sound from USB mic");
    system.world.borrow_mut().plug("mic usb", 500);
    let packets = run(&mut sources, &time, 2000);
    assert!(packets[0] > 80, "{packets:?}");
    assert_eq!(sources.missing(), None);
}

#[test]
fn an_app_may_start_later_and_restart() {
    let list = [AudioSource::App {
        program: "Talk.exe".into(),
        name: "Talk".into(),
    }];
    let (time, system, mut sources) = world(&list);
    assert_eq!(sources.missing().unwrap(), "Waiting for Talk to start");
    {
        let mut world = system.world.borrow_mut();
        world.run(10, 1, "talk.exe");
        world.run(11, 10, "msedgewebview2.exe");
        world.run(12, 11, "talk.exe");
        world.run(20, 1, "talk.exe");
    }
    let packets = run(&mut sources, &time, 3000);
    assert_eq!(system.world.borrow().opened, ["app 10", "app 20"]);
    assert!(packets[0] > 100, "{packets:?}");
    assert_eq!(sources.missing(), None);
    // It restarts with other numbers.
    system.world.borrow_mut().programs.clear();
    run(&mut sources, &time, 3000);
    assert!(sources.missing().is_some());
    system.world.borrow_mut().run(30, 1, "talk.exe");
    run(&mut sources, &time, 3000);
    assert_eq!(system.world.borrow().opened.last().unwrap(), "app 30");
    assert_eq!(sources.missing(), None);
}

#[test]
fn a_watched_app_needs_few_lists_and_its_end_is_seen_at_once() {
    let list = [AudioSource::App {
        program: "talk.exe".into(),
        name: "Talk".into(),
    }];
    let (time, system, mut sources) = world(&list);
    {
        let mut world = system.world.borrow_mut();
        world.watches = true;
        world.run(10, 1, "talk.exe");
    }
    run(&mut sources, &time, 3000);
    let before = system.world.borrow().listed;
    run(&mut sources, &time, 30_000);
    let listed = system.world.borrow().listed - before;
    assert!(listed <= 3, "{listed}");
    system.world.borrow_mut().programs.clear();
    run(&mut sources, &time, 20);
    assert_eq!(sources.missing().unwrap(), "Waiting for Talk to start");
}

#[test]
fn only_the_topmost_process_of_each_tree_counts_and_loops_end() {
    let (_, system, _) = world(&[]);
    let mut world = system.world.borrow_mut();
    world.run(1, 9, "a.exe");
    world.run(2, 1, "b.exe");
    world.run(3, 2, "b.exe");
    world.run(5, 5, "a.exe");
    world.run(6, 7, "c.exe");
    world.run(7, 6, "d.exe");
    assert_eq!(roots(&world.programs, "b.exe"), [2]);
    assert_eq!(roots(&world.programs, "A.exe"), [1, 5]);
    assert_eq!(roots(&world.programs, "c.exe"), [6]);
}

#[test]
fn levels_show_speech_and_silence() {
    assert_eq!((level(0), level(20), level(32_767)), (0, 0, 100));
    assert!((45..55).contains(&level(1_000)), "{}", level(1_000));
}

fn names(found: &[FoundSource]) -> Vec<(String, bool)> {
    found
        .iter()
        .map(|f| (f.source.label().to_string(), f.active))
        .collect()
}

#[test]
fn devices_come_first_and_then_the_apps_that_play() {
    let (_, system, _) = world(&[]);
    {
        let mut world = system.world.borrow_mut();
        world.run(100, 1, "notes.exe");
        world.run(200, 1, "talk.exe");
        world.run(201, 200, "msedgewebview2.exe");
        world.run(202, 201, "msedgewebview2.exe");
        world.run(300, 1, "explorer.exe");
        world.run(400, 1, "spyglass-studio.exe");
        world.run(500, 1, "music.exe");
        world.windowed = vec![100, 200, 300, 400];
        world.sessions = vec![
            Session {
                process: 202,
                active: true,
            },
            Session {
                process: 500,
                active: false,
            },
        ];
        world.titles.insert(200, "Talk".into());
        world.titles.insert(100, "Notes".into());
    }
    let found = Listing::default().found(&system);
    let expected = [
        ("All sound of this computer", true),
        ("My microphone", true),
        ("Test speakers", true),
        ("Test mic", true),
        ("Talk", true),
        ("music", false),
        ("Notes", false),
    ];
    assert_eq!(names(&found), expected.map(|(n, a)| (n.to_string(), a)));
    assert!(matches!(&found[4].source, AudioSource::App { program, .. } if program == "talk.exe"));
}

#[test]
#[cfg(windows)]
fn listening_reports_the_list_and_levels_and_writes_nothing() {
    let mut fake = Fake::new();
    let text = line(&Request::Listen {
        sources: vec![AudioSource::DefaultSpeakers],
    });
    let (read, mut write) = std::io::pipe().unwrap();
    write.write_all(text.as_bytes()).unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        drop(write);
    });
    let mut output = Vec::new();
    let report = serve(std::io::BufReader::new(read), &mut output, &mut fake);
    assert_eq!(report, None);
    let reports: Vec<Report> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(matches!(reports[0], Report::Sources { .. }));
    let heard = reports
        .iter()
        .filter(|r| matches!(r, Report::Levels { levels } if levels == &[85]))
        .count();
    assert!(heard >= 2, "{reports:?}");
    assert_eq!(fake.system.world.borrow().opened, ["speakers"]);
}
