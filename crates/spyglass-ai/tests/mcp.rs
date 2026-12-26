//! The protocol and the switches.
mod mcp_common;
use mcp_common::World;
use serde_json::json;

#[test]
fn old_and_new_clients_can_talk() {
    let world = World::new();
    let mut a = world.start();
    for (asked, given) in [("2025-06-18", "2025-06-18"), ("1999-01-01", "2025-11-25")] {
        let answer = a.ask(
            "initialize",
            json!({ "protocolVersion": asked, "capabilities": {},
                    "clientInfo": { "name": "tester", "version": "1" } }),
        );
        assert_eq!(answer["result"]["protocolVersion"], given);
        assert_eq!(answer["result"]["serverInfo"]["name"], "spyglass");
    }
    a.send(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!(a.ask("ping", json!({}))["result"], json!({}));

    let meta = |v: &str| json!({ "_meta": { "io.modelcontextprotocol/protocolVersion": v } });
    let answer = a.ask("server/discover", meta("2026-07-28"));
    assert_eq!(answer["result"]["supportedVersions"][0], "2026-07-28");
    assert_eq!(answer["result"]["resultType"], "complete");
    let answer = a.ask("tools/list", meta("2026-07-28"));
    assert_eq!(answer["result"]["cacheScope"], "private");
    let answer = a.ask("tools/list", meta("1900-01-01"));
    assert_eq!(answer["error"]["code"], -32022);
    assert!(answer["error"]["data"]["supported"].is_array());
    assert_eq!(a.ask("nothing/here", json!({}))["error"]["code"], -32601);
    a.leave();
}

#[test]
fn a_bad_message_never_ends_the_server() {
    let world = World::new();
    world.all_rights();
    let mut a = world.start();
    for (line, code) in [
        (&b"{not json"[..], -32700),
        (b"\xff\xfe", -32700),
        (b"[]", -32600),
        (b"5", -32600),
        (br#"{"jsonrpc":"2.0","id":{},"method":"ping"}"#, -32600),
    ] {
        a.send(line);
        assert_eq!(a.hear()["error"]["code"], code);
    }
    let deep = "[".repeat(100_000);
    a.send(deep.as_bytes());
    assert_eq!(a.hear()["error"]["code"], -32700);
    a.send("x".repeat(9 * 1024 * 1024).as_bytes());
    assert_eq!(a.hear()["error"]["code"], -32600);
    // Neither blank lines nor answers of the client are answered.
    a.send(b"");
    a.send(br#"{"jsonrpc":"2.0","id":7,"result":{}}"#);
    a.send(br#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#);
    assert_eq!(a.hear()[0]["id"], 1);
    let answer = a.ask("tools/call", json!({ "name": "nothing", "arguments": {} }));
    assert_eq!(answer["error"]["code"], -32602);
    let answer = a.ask("tools/call", json!({ "name": "get_job", "arguments": 3 }));
    assert_eq!(answer["error"]["code"], -32602);
    assert!(a.tool("get_capture", json!({ "id": "one" })).is_err());
    assert!(a
        .tool("search_captures", json!({ "from_date": "soon" }))
        .is_err());
    a.leave();
}

#[test]
fn every_switch_decides_and_is_read_for_every_call() {
    let world = World::new();
    let (id, _) = world.capture("plan.png");
    let mut a = world.start();
    // Off: nothing is listed, and a call says what to turn on.
    assert!(a.tool_names().is_empty());
    let why = a.tool("search_captures", json!({})).unwrap_err();
    assert!(why.contains("Let AI assistants use Spyglass"), "{why}");
    assert!(why.contains("Settings > Text and AI > Assistants"), "{why}");

    let each = [
        ("may look at captures", "search_captures", json!({})),
        ("may read and transcribe", "list_jobs", json!({})),
        ("may capture and record", "recording_status", json!({})),
        ("may change and delete", "pin_capture", json!({ "id": id })),
    ];
    for on in 0..each.len() {
        world.rights(|r| {
            r.on = true;
            (r.look, r.work) = (on == 0, on == 1);
            (r.capture, r.change) = (on == 2, on == 3);
        });
        let names = a.tool_names();
        for (i, (label, tool, arguments)) in each.iter().enumerate() {
            assert_eq!(names.iter().any(|n| n == tool), i == on, "{tool}");
            let done = a.tool(tool, arguments.clone());
            let refused = done.as_ref().err().is_some_and(|e| e.contains(label));
            assert_eq!(refused, i != on, "{tool}: {done:?}");
        }
    }

    std::fs::write(world.paths.settings_file(), "{ broken").unwrap();
    assert!(a.tool_names().is_empty());
    let why = a.tool("search_captures", json!({})).unwrap_err();
    assert!(why.contains("cannot be read"), "{why}");
}

#[test]
fn commands_follow_the_same_switches() {
    let world = World::new();
    world.rights(|r| r.on = true);
    let mut a = world.start();
    let listed = a.tool("list_commands", json!({})).unwrap().to_string();
    assert!(listed.contains("app.history"));
    for name in ["capture.region", "result.share", "app.quit"] {
        assert!(!listed.contains(name), "{name}");
        assert!(a.tool("run_command", json!({ "name": name })).is_err());
    }
    world.all_rights();
    for name in ["result.share", "result.save-as", "app.quit"] {
        let why = a.tool("run_command", json!({ "name": name })).unwrap_err();
        assert!(why.contains("cannot"), "{why}");
    }
    let prompts = a.ask("prompts/list", json!({}));
    assert_eq!(prompts["result"]["prompts"].as_array().unwrap().len(), 2);
    let prompt = a.ask("prompts/get", json!({ "name": "read_waiting_captures" }));
    let words = prompt["result"]["messages"][0]["content"]["text"].as_str();
    assert!(words.unwrap().contains("save_reading"));
}
