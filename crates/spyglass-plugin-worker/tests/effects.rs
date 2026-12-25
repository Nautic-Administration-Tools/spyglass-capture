//! The whole path: registry, client, worker, WebAssembly and back.
mod common;
use common::*;
use spyglass_core::{
    job::{Job, JobContext},
    registry::{Origin, Registry, Value, Values},
};
use spyglass_plugin_client::{FailureKind, PluginHost, WorkerConfig};
use std::{
    process::Command,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

fn job() -> JobContext {
    JobContext::default()
}

#[test]
fn results_equal_the_native_versions() {
    let host = PluginHost::new(config());
    let mut registry = Registry::default();
    for (fixture, effects) in [
        ("invert.wat", &["invert*"]),
        ("tint.wat", &["tint*"]),
        ("blur.wat", &["blur*"]),
    ] {
        load(&host, fixture, effects).register(&mut registry).ok();
    }
    assert_eq!(registry.effects().len(), 3);
    let values = Values::from([
        ("strength".into(), Value::Number(25.0)),
        ("radius".into(), Value::Number(3.0)),
        ("color".into(), Value::Color([10, 200, 30, 255])),
    ]);
    // More than two bands, a small last band, and images smaller than the radius.
    for (width, height) in [(97, 150), (1, 1), (2, 65), (300, 1)] {
        let input = picture(width, height);
        let original = input.clone();
        for (id, expected) in [
            ("invert", invert(&input)),
            ("tint", tint(&input, [10, 200, 30], 25)),
            ("blur", blur(&input, 3)),
        ] {
            let effect = registry.effect(&format!("com.example.test/{id}")).unwrap();
            assert!(matches!(effect.descriptor().origin, Origin::Plugin { .. }));
            let output = effect.apply(&input, &values, &job()).unwrap();
            assert!(output == expected, "{id} {width}x{height}");
        }
        assert!(input == original);
    }
}

#[test]
fn one_call_and_parallel_calls_agree() {
    let host = PluginHost::new(config());
    let input = picture(64, 200);
    let single = &load(&host, "blur.wat", &["blur"]).effects()[0];
    let parallel = &load(&host, "blur.wat", &["blur*"]).effects()[0];
    let values = Values::new();
    let a = single.run(&input, &values, &job()).unwrap();
    assert!(a == parallel.run(&input, &values, &job()).unwrap());
    assert!(a == blur(&input, 8));
}

#[test]
fn text_settings_arrive() {
    let host = PluginHost::new(config());
    let effect = &load(&host, "hostile.wat", &["text"]).effects()[0];
    let input = picture(4, 4);
    effect.run(&input, &Values::new(), &job()).unwrap();
    let other = Values::from([("note".into(), Value::Text("other".into()))]);
    assert!(effect.run(&input, &other, &job()).is_err());
}

#[test]
fn hostile_effects_end_with_a_clear_message_and_the_worker_survives() {
    let host = PluginHost::new(WorkerConfig {
        time_limit: Duration::from_millis(300),
        ..config()
    });
    let input = picture(16, 200);
    let original = input.clone();
    let good = &load(&host, "invert.wat", &["invert"]).effects()[0]
        .with_time_limit(Duration::from_secs(20));
    good.run(&input, &Values::new(), &job()).unwrap();
    let worker = host.worker_id().unwrap();
    use FailureKind::*;
    for (effect, kind, detail, message) in [
        (
            "loop",
            TookTooLong,
            "time limit",
            "Warm Tint took too long and was stopped. Your capture is safe.",
        ),
        (
            "hog",
            TooMuchMemory,
            "grow",
            "Warm Tint needed too much memory and was stopped. Your capture is safe.",
        ),
        (
            "outside",
            Crashed,
            "out of bounds",
            "Warm Tint could not finish. Your capture is safe.",
        ),
        ("buffer", Crashed, "outside the memory", ""),
        ("rows", Crashed, "do not exist", ""),
        ("foreign-rows", Crashed, "", ""),
        ("partial", Crashed, "were not written", ""),
        ("deep", Crashed, "stack", ""),
        ("report", Crashed, "reported by the plugin: missing ", ""),
    ] {
        for parallel in ["", "*"] {
            let effects = load(&host, "hostile.wat", &[&format!("{effect}{parallel}")]).effects();
            let effect_limit = match kind {
                TookTooLong => effects[0].clone(),
                _ => effects[0].with_time_limit(Duration::from_secs(20)),
            };
            let failure = effect_limit
                .run(&input, &Values::new(), &job())
                .unwrap_err();
            assert_eq!(failure.kind, kind, "{effect}: {failure:?}");
            assert!(failure.detail.contains(detail), "{effect}: {failure:?}");
            if !message.is_empty() {
                assert_eq!(failure.problem("Warm Tint").message, message);
            }
        }
    }
    assert!(input == original);
    assert_eq!(
        good.run(&input, &Values::new(), &job()).unwrap(),
        invert(&input)
    );
    assert_eq!(host.worker_id(), Some(worker), "no restart was needed");
}

#[test]
fn unsuitable_modules_are_refused_at_installation() {
    let host = PluginHost::new(config());
    let check = |text: &str| {
        let bytes = wat::parse_str(text).unwrap();
        host.check(&source(bytes), &["a".into()])
    };
    let good = r#"(memory (export "memory") 1) (func (export "effect_a") (param i32 i32))"#;
    check(&format!("(module {good})")).unwrap();
    use FailureKind::*;
    for (kind, detail, module) in [
        (
            Refused,
            "wasi_snapshot_preview1.fd_write",
            format!(r#"(module (import "wasi_snapshot_preview1" "fd_write" (func)) {good})"#),
        ),
        (
            Refused,
            "env.memory",
            format!(r#"(module (import "env" "memory" (func)) {good})"#),
        ),
        (
            NeedsNewer,
            "spyglass-0.2.send",
            format!(r#"(module (import "spyglass-0.2" "send" (func)) {good})"#),
        ),
        (
            Refused,
            "open_file",
            format!(r#"(module (import "spyglass-0.1" "open_file" (func)) {good})"#),
        ),
        (
            Refused,
            "",
            format!(r#"(module (import "spyglass-0.1" "width" (func)) {good})"#),
        ),
        (
            Refused,
            "",
            format!(r#"(module {good} (func $s) (start $s))"#),
        ),
        (
            Refused,
            "effect_a",
            r#"(module (memory (export "memory") 1))"#.into(),
        ),
        (
            Refused,
            "effect_a",
            r#"(module (memory (export "memory") 1) (func (export "effect_a")))"#.into(),
        ),
        (
            Refused,
            "no memory",
            r#"(module (func (export "effect_a") (param i32 i32)))"#.into(),
        ),
        (
            Refused,
            "",
            format!(r#"(module {good} (data (i32.const 65536) "x"))"#),
        ),
    ] {
        let failure = check(&module).unwrap_err();
        assert_eq!(failure.kind, kind, "{module}: {failure:?}");
        assert!(failure.detail.contains(detail), "{module}: {failure:?}");
    }
    for bytes in [vec![], b"MZ not wasm".to_vec()] {
        let failure = host.check(&source(bytes), &["a".into()]).unwrap_err();
        assert_eq!(failure.kind, Refused);
    }
    // More memory than allowed from the first moment.
    let bytes = wat::parse_str(
        r#"(module (memory (export "memory") 5000) (func (export "effect_a") (param i32 i32)))"#,
    )
    .unwrap();
    let effect = &host.load(plugin("Big", source(bytes), &["a"])).effects()[0];
    let failure = effect
        .run(&picture(1, 1), &Values::new(), &job())
        .unwrap_err();
    assert_eq!(failure.kind, TooMuchMemory, "{failure:?}");
}

#[test]
fn cancel_is_quick_and_does_not_count_as_a_failure() {
    let host = PluginHost::new(config());
    let plugin = load(&host, "hostile.wat", &["loop*"]);
    let mut worker = None;
    for _ in 0..4 {
        let effect = plugin.effects().remove(0);
        let context = job();
        let work = Job::start(
            context,
            || {},
            move |job| effect.run(&picture(64, 64), &Values::new(), job),
        );
        assert!(
            wait_until(Duration::from_secs(20), || work.percent() == 40),
            "no progress"
        );
        let start = Instant::now();
        work.cancel();
        let mut result = None;
        assert!(wait_until(Duration::from_secs(5), || {
            result = work.poll().unwrap();
            result.is_some()
        }));
        assert_eq!(result.unwrap().unwrap_err().kind, FailureKind::Stopped);
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        // The same process obeyed each time.
        let id = host.worker_id();
        assert!(id.is_some() && (worker.is_none() || worker == id));
        worker = id;
    }
    assert!(!plugin.paused());
    let cancelled = job();
    cancelled.cancel();
    let failure = plugin.effects()[0].run(&picture(1, 1), &Values::new(), &cancelled);
    assert_eq!(failure.unwrap_err().kind, FailureKind::Stopped);
}

#[test]
fn a_killed_worker_fails_one_request_and_is_replaced_for_the_next() {
    let host = PluginHost::new(config());
    let reads = Arc::new(AtomicU32::new(0));
    let (count, bytes) = (reads.clone(), wasm("hostile.wat"));
    let counted = Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
        Ok(bytes.clone())
    });
    let effect = host
        .load(plugin("Warm Tint", counted, &["loop"]))
        .effects()
        .remove(0);
    let work = Job::start(
        job(),
        || {},
        move |job| effect.run(&picture(64, 64), &Values::new(), job),
    );
    assert!(wait_until(Duration::from_secs(20), || work.percent() == 40));
    let first = host.worker_id().unwrap();
    kill(first);
    let mut result = None;
    assert!(wait_until(Duration::from_secs(10), || {
        result = work.poll().unwrap();
        result.is_some()
    }));
    let failure = result.unwrap().unwrap_err();
    assert_eq!(failure.kind, FailureKind::Crashed);
    assert_eq!(
        failure.problem("Warm Tint").message,
        "Warm Tint could not finish. Your capture is safe."
    );
    assert_eq!(
        reads.load(Ordering::Relaxed),
        1,
        "the failed request was repeated"
    );
    assert_eq!(host.worker_id(), None);
    let input = picture(8, 8);
    let good = &load(&host, "invert.wat", &["invert"]).effects()[0];
    assert!(good.run(&input, &Values::new(), &job()).unwrap() == invert(&input));
    assert_ne!(host.worker_id(), Some(first));
}

fn kill(id: u32) {
    let id = id.to_string();
    let status = if cfg!(windows) {
        Command::new("taskkill").args(["/F", "/PID", &id]).output()
    } else {
        Command::new("kill").args(["-9", &id]).output()
    };
    assert!(status.unwrap().status.success());
}

#[test]
fn three_failures_pause_the_plugin_until_the_user_continues() {
    let host = PluginHost::new(config());
    let plugin = load(&host, "hostile.wat", &["outside", "text"]);
    let effects = plugin.effects();
    let run = |i: usize| {
        effects[i]
            .run(&picture(2, 2), &Values::new(), &job())
            .map_err(|f| f.kind)
    };
    // A success in between starts the count again.
    for effect in [0, 0, 1, 0, 0] {
        let _ = run(effect);
    }
    assert!(!plugin.paused());
    assert_eq!(run(0), Err(FailureKind::Crashed));
    assert!(plugin.paused());
    assert_eq!(run(1), Err(FailureKind::Paused));
    // Another plugin keeps working.
    load(&host, "invert.wat", &["invert"]).effects()[0]
        .run(&picture(2, 2), &Values::new(), &job())
        .unwrap();
    plugin.keep_trying();
    run(1).unwrap();
}

#[test]
fn a_worker_exists_only_while_it_is_useful() {
    let host = PluginHost::new(WorkerConfig {
        idle: Duration::from_millis(300),
        ..config()
    });
    let effect = &load(&host, "invert.wat", &["invert"]).effects()[0];
    assert_eq!(host.worker_id(), None, "loading a plugin started a worker");
    let input = picture(2, 2);
    effect.run(&input, &Values::new(), &job()).unwrap();
    let first = host.worker_id().unwrap();
    assert!(wait_until(Duration::from_secs(10), || host
        .worker_id()
        .is_none()));
    // The next request starts another one and does not notice the difference.
    effect.run(&input, &Values::new(), &job()).unwrap();
    assert_ne!(host.worker_id(), Some(first));
    host.stop();
    assert_eq!(host.worker_id(), None);
}

#[test]
fn requests_around_the_idle_limit_never_fail() {
    let host = PluginHost::new(WorkerConfig {
        idle: Duration::from_millis(30),
        ..config()
    });
    let effect = &load(&host, "invert.wat", &["invert"]).effects()[0];
    let input = picture(2, 2);
    for i in 0..30 {
        effect.run(&input, &Values::new(), &job()).unwrap();
        std::thread::sleep(Duration::from_millis(24 + i % 10));
    }
}

#[test]
fn errors_hold_no_secrets_and_no_paths() {
    let host = PluginHost::new(config());
    let values = Values::from([
        ("api_key".into(), Value::Text("hunter2".into())),
        ("note".into(), Value::Text("private note".into())),
    ]);
    let effect = &load(&host, "hostile.wat", &["secret"]).effects()[0];
    let failure = effect.run(&picture(2, 2), &values, &job()).unwrap_err();
    assert_eq!(failure.detail, "setting api_key does not exist");

    let folder = tempfile::tempdir().unwrap();
    let missing = folder.path().join("secret-folder").join("worker.exe");
    let elsewhere = PluginHost::new(WorkerConfig::new(missing.clone()));
    let not_started = load(&elsewhere, "invert.wat", &["invert"]);
    let path = missing.clone();
    let unreadable = host.load(plugin(
        "Lost",
        Arc::new(move || {
            let text = format!("cannot open {}", path.display());
            Err(std::io::Error::other(text))
        }),
        &["a"],
    ));
    for (plugin, kind) in [
        (&not_started, FailureKind::Unavailable),
        (&unreadable, FailureKind::Damaged),
    ] {
        let failure = plugin.effects()[0]
            .run(&picture(2, 2), &values, &job())
            .unwrap_err();
        assert_eq!(failure.kind, kind);
        let problem = failure.problem("Lost");
        for text in [problem.message, problem.detail] {
            assert!(
                !text.contains("secret-folder") && !text.contains("hunter2"),
                "{text}"
            );
        }
    }
    for _ in 0..4 {
        let _ = not_started.effects()[0].run(&picture(2, 2), &values, &job());
    }
    assert!(
        !not_started.paused(),
        "a missing worker is not the fault of the plugin"
    );
}

/// The check at installation has the same limits as a real run. Otherwise a module could make the
/// worker reserve 4 GB for each of its effects before the user agreed to anything.
#[test]
fn a_greedy_module_is_refused_at_installation() {
    let host = PluginHost::new(config());
    let bytes = wat::parse_str(
        r#"(module (memory (export "memory") 65536) (func (export "effect_a") (param i32 i32)))"#,
    )
    .unwrap();
    let failure = host.check(&source(bytes), &["a".into()]).unwrap_err();
    assert_eq!(failure.kind, FailureKind::TooMuchMemory, "{failure:?}");
}
