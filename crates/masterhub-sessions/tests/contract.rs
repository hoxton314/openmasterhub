use masterhub_sessions::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
const OC: &str = include_str!("fixtures/opencode.jsonl");
const T3: &str = include_str!("fixtures/t3.jsonl");
const FIRST: Connection = Connection(11);
const OTHER: Connection = Connection(22);
fn send(r: &mut Registry, c: Connection, v: &Value) -> Value {
    let response = r.handle(c, v.to_string().as_bytes()).unwrap();
    assert_eq!(response["id"], v["id"]);
    response
}
fn messages(fixture: &str) -> [Value; 2] {
    fixture
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}
fn load(r: &mut Registry, c: Connection, f: &str) -> Value {
    let [reg, mut snap] = messages(f);
    let lease = send(r, c, &reg)["result"]["lease"].as_u64().unwrap();
    snap["params"]["lease"] = json!(lease);
    assert_eq!(send(r, c, &snap)["result"]["revision"], 1);
    snap
}
fn after(t: Instant) -> Instant {
    t + Duration::from_millis(180)
}
fn show(r: &Registry, t: Instant) -> Display {
    let mut d = Display::default();
    let ticket = d.begin(r.recent().remove(0).binding);
    d.written(&ticket, t);
    d
}

#[test]
fn colliding_ids_route_only_to_the_owner_and_visits_alone_control_recency() {
    let mut r = Registry::default();
    load(&mut r, FIRST, OC);
    let t = Instant::now();
    let oc = show(&r, t);
    load(&mut r, OTHER, T3);
    let t3 = show(&r, t);
    assert_eq!(r.rows().count(), 4);
    assert!(r.needs_attention(true));
    assert!(!r.needs_attention(false));
    let (a, x) = r.press(&oc, after(t)).unwrap();
    let (b, y) = r.press(&t3, after(t)).unwrap();
    assert_eq!((a, b), (FIRST, OTHER));
    assert_ne!(x.activation_id, y.activation_id);
    assert_eq!(x.session_id, y.session_id);
    assert_eq!(x.event()["event"], "activate_session");
    assert_eq!(
        r.recent().iter().map(|v| v.provider).collect::<Vec<_>>(),
        ["t3", "opencode"]
    );
    r.disconnect(FIRST);
    assert!(!r.needs_attention(true));
    assert!(r.press(&oc, after(t)).is_none());
    assert!(r.press(&t3, after(t)).is_some());
}

#[test]
fn invalid_snapshots_never_replace_the_last_good_state() {
    for fixture in [OC, T3] {
        let mut r = Registry::default();
        let mut req = load(&mut r, FIRST, fixture);
        assert!(send(&mut r, FIRST, &req)["error"].is_string());
        req["params"]["revision"] = json!(2);
        assert!(send(&mut r, OTHER, &req)["error"].is_string());
        for (path, value) in [
            ("/sessions/1/id", json!("s1")),
            ("/sessions/1/title", json!(" ")),
            ("/sessions/1/title", json!("x\ny")),
            ("/sessions/1/id", json!("a".repeat(129))),
            ("/visits/0/session_id", json!("absent")),
        ] {
            let mut bad = req.clone();
            let (base, field) = path.rsplit_once('/').unwrap();
            bad["params"].pointer_mut(base).unwrap()[field] = value;
            assert!(send(&mut r, FIRST, &bad)["error"].is_string(), "{bad}");
            assert_eq!(r.rows().count(), 2);
        }
        req["params"]["sessions"] = json!([]);
        req["params"]["visits"] = json!([]);
        assert_eq!(send(&mut r, FIRST, &req)["result"]["revision"], 2);
        assert!(r.recent().is_empty());
        assert!(!r.needs_attention(true));
    }
}

#[test]
fn stale_and_coalesced_transfers_do_not_activate() {
    let mut r = Registry::default();
    let mut req = load(&mut r, FIRST, T3);
    let t = Instant::now();
    let mut d = show(&r, t);
    let old = d.begin(r.recent().remove(0).binding);
    let new = d.begin(r.recent().remove(0).binding);
    d.written(&old, t);
    assert!(r.press(&d, after(t)).is_none());
    d.written(&new, t);
    assert!(r.press(&d, t - Duration::from_millis(1)).is_none());
    assert!(r.press(&d, t + Duration::from_millis(179)).is_none());
    assert!(r.press(&d, after(t)).is_some());
    req["params"]["revision"] = json!(2);
    req["params"]["sessions"].as_array_mut().unwrap().reverse();
    assert_eq!(send(&mut r, FIRST, &req)["result"]["revision"], 2);
    assert!(r.press(&d, after(t)).is_none());
    let fresh = show(&r, t);
    r.disconnect(FIRST);
    load(&mut r, OTHER, T3);
    assert!(r.press(&fresh, after(t)).is_none());
    assert!(send(&mut r, OTHER, &req)["error"].is_string());
}

#[test]
fn versions_instances_and_message_limits() {
    let mut r = Registry::default();
    let [mut reg, mut req] = messages(T3);
    reg["params"]["version"] = json!(3);
    assert!(send(&mut r, FIRST, &reg)["error"].is_string());
    load(&mut r, FIRST, T3);
    reg["params"]["version"] = json!(1);
    assert!(send(&mut r, OTHER, &reg)["error"].is_string());
    reg["params"]["instance"] = json!("remote");
    assert_eq!(send(&mut r, OTHER, &reg)["result"]["lease"], 2);
    req["params"]["lease"] = json!(2);
    assert_eq!(send(&mut r, OTHER, &req)["result"]["revision"], 1);
    assert_eq!(r.recent().len(), 2);
    req["params"]["revision"] = json!(2);
    req["params"]["sessions"] = json!(vec![
        json!({"id":"x","title":"x","state":"idle"});
        MAX_SESSIONS + 1
    ]);
    assert_eq!(send(&mut r, OTHER, &req)["error"], "too many sessions");
    assert!(r.handle(FIRST, &vec![b'x'; MAX_LINE + 1]).is_err());
    for method in ["activate_session", "approve", "answer", "set_status"] {
        reg["method"] = json!(method);
        assert!(r.handle(FIRST, reg.to_string().as_bytes()).is_err());
    }
}

#[test]
fn private_fields_and_bad_envelopes_are_rejected() {
    let mut r = Registry::default();
    let mut req = load(&mut r, FIRST, OC);
    req["params"]["revision"] = json!(2);
    for field in ["token", "url", "options", "transcript"] {
        let mut bad = req.clone();
        bad["params"]["sessions"][0][field] = json!("forbidden");
        assert!(r.handle(FIRST, bad.to_string().as_bytes()).is_err());
    }
    assert!(r.handle(FIRST, b"{").is_err());
    assert_eq!(send(&mut r, FIRST, &req)["result"]["revision"], 2);
}

#[test]
fn repeated_reconnections_cannot_revive_old_bindings() {
    let mut r = Registry::default();
    let mut stale = Vec::new();
    let t = Instant::now();
    for i in 0..128 {
        let owner = Connection(i);
        load(&mut r, owner, if i % 2 == 0 { OC } else { T3 });
        for old in &stale {
            assert!(r.press(old, after(t)).is_none());
        }
        let current = show(&r, t);
        assert_eq!(r.press(&current, after(t)).unwrap().0, owner);
        stale.push(current);
        r.disconnect(owner);
    }
}

#[test]
fn accept_the_limit_and_reject_one_extra_row() {
    let mut r = Registry::default();
    let mut req = load(&mut r, FIRST, T3);
    let rows: Vec<_> = (0..MAX_SESSIONS)
        .map(|i| json!({"id":format!("s{i}"),"state":"idle","title":"task"}))
        .collect();
    req["params"]["sessions"] = json!(rows);
    req["params"]["revision"] = json!(2);
    assert_eq!(send(&mut r, FIRST, &req)["result"]["revision"], 2);
    req["params"]["revision"] = json!(3);
    req["params"]["sessions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"extra","title":"Another","state":"idle"}));
    assert_eq!(send(&mut r, FIRST, &req)["error"], "too many sessions");
    assert_eq!(r.rows().count(), MAX_SESSIONS);
}

#[test]
fn full_depth_tree_is_iterative_and_failed_updates_do_not_rebind_a_key() {
    let mut r = Registry::default();
    let [mut reg, _] = messages(T3);
    reg["params"]["version"] = json!(TREE_VERSION);
    let lease = send(&mut r, FIRST, &reg)["result"]["lease"].clone();
    let rows: Vec<_> = (0..MAX_SESSIONS)
        .rev()
        .map(|n| {
            json!({
                "id": n.to_string(), "state":"running", "title":"Build", "project_id":"p",
                "parent_id": n.checked_sub(1).map(|v| v.to_string())
            })
        })
        .collect();
    let mut req = json!({"id":2,"method":"replace_session_tree","params":{
        "lease":lease,"revision":1,"sessions":rows
    }});
    assert_eq!(send(&mut r, FIRST, &req)["result"]["revision"], 1);
    assert_eq!(r.rows().count(), MAX_SESSIONS);
    for (n, row) in r.rows().enumerate() {
        assert_eq!(row.session.id, n.to_string());
        assert_eq!(row.depth, n);
    }
    let now = Instant::now();
    let mut display = Display::default();
    let ticket = display.begin(r.rows().last().unwrap().binding);
    display.written(&ticket, now);
    req["params"]["revision"] = json!(2);
    req["params"]["sessions"][MAX_SESSIONS - 1]["parent_id"] = json!("2");
    assert!(send(&mut r, FIRST, &req)["error"].is_string());
    assert_eq!(
        r.press(&display, after(now)).unwrap().1.session_id,
        (MAX_SESSIONS - 1).to_string()
    );
    req["params"]["sessions"] = json!([]);
    assert_eq!(send(&mut r, FIRST, &req)["result"]["revision"], 2);
    assert!(r.press(&display, after(now)).is_none());
}

#[test]
fn each_lease_selects_its_snapshot_format_even_on_a_shared_connection() {
    let mut r = Registry::default();
    let mut flat = load(&mut r, FIRST, OC);
    let [mut reg, mut tree] = messages(T3);
    reg["params"]["version"] = json!(TREE_VERSION);
    let registered = send(&mut r, FIRST, &reg);
    assert_eq!(registered["result"]["version"], TREE_VERSION);
    tree["params"]["lease"] = registered["result"]["lease"].clone();
    assert_eq!(
        send(&mut r, FIRST, &tree)["error"],
        "wrong snapshot version"
    );
    tree["method"] = json!("replace_session_tree");
    assert_eq!(send(&mut r, OTHER, &tree)["error"], "unknown lease");
    assert_eq!(send(&mut r, FIRST, &tree)["result"]["revision"], 1);

    flat["params"]["revision"] = json!(2);
    flat["method"] = json!("replace_session_tree");
    assert_eq!(
        send(&mut r, FIRST, &flat)["error"],
        "wrong snapshot version"
    );
    flat["method"] = json!("replace_sessions");
    for field in ["project_id", "parent_id", "activity"] {
        let mut bad = flat.clone();
        bad["params"]["sessions"][0][field] = json!("extra");
        assert!(r.handle(FIRST, bad.to_string().as_bytes()).is_err());
    }
    assert_eq!(send(&mut r, FIRST, &flat)["result"]["revision"], 2);
    r.disconnect(FIRST);
    assert_eq!(r.rows().count(), 0);
    assert_eq!(send(&mut r, FIRST, &tree)["error"], "unknown lease");
}

#[test]
fn tree_order_attention_and_visits_survive_rejected_replacements() {
    let mut r = Registry::default();
    let [mut reg, _] = messages(OC);
    reg["params"]["version"] = json!(TREE_VERSION);
    let lease = send(&mut r, FIRST, &reg)["result"]["lease"].clone();
    let mut req = json!({"id":2,"method":"replace_session_tree","params":{
        "lease":lease,"revision":1,"sessions":[
            {"id":"z","state":"running","title":"Other"},
            {"id":"b","state":"waiting","title":"Tests","project_id":"p","parent_id":"root","activity":"Needs input"},
            {"id":"a","state":"idle","title":"Docs","project_id":"p","parent_id":"root"},
            {"id":"root","state":"running","title":"Build","project_id":"p"}
        ],"visits":[{"session_id":"b","at_ms":42}]
    }});
    assert_eq!(send(&mut r, FIRST, &req)["result"]["revision"], 1);
    assert_eq!(send(&mut r, FIRST, &req)["error"], "stale revision");
    let order: Vec<_> = r
        .rows()
        .map(|row| (row.session.id.as_str(), row.depth))
        .collect();
    assert_eq!(order, [("root", 0), ("a", 1), ("b", 1), ("z", 0)]);
    let now = Instant::now();
    let display = show(&r, now);
    req["params"]["revision"] = json!(2);
    for (field, value) in [
        ("parent_id", "missing"),
        ("parent_id", "b"),
        ("project_id", "other"),
        ("project_id", " "),
        ("activity", "two\nlines"),
        ("id", "a"),
    ] {
        let mut bad = req.clone();
        bad["params"]["sessions"][1][field] = json!(value);
        assert!(send(&mut r, FIRST, &bad)["error"].is_string());
    }
    let mut oversized = req.clone();
    oversized["params"]["sessions"][1]["activity"] = json!("é".repeat(33));
    assert_eq!(send(&mut r, FIRST, &oversized)["error"], "invalid session");
    let mut invalid_visit = req.clone();
    invalid_visit["params"]["visits"][0]["session_id"] = json!("missing");
    assert_eq!(
        send(&mut r, FIRST, &invalid_visit)["error"],
        "invalid visit"
    );
    let recent = r.recent();
    assert_eq!(recent.len(), 1);
    let child = &recent[0];
    assert_eq!(child.project_id, Some("p"));
    assert_eq!(child.parent_id, Some("root"));
    assert_eq!(child.activity, Some("Needs input"));
    assert!(r.needs_attention(true));
    assert!(!r.needs_attention(false));
    let (owner, activation) = r.press(&display, after(now)).unwrap();
    assert_eq!(owner, FIRST);
    assert_eq!(activation.session_id, "b");
    assert_eq!(send(&mut r, FIRST, &req)["result"]["revision"], 2);
    assert!(r.press(&display, after(now)).is_none());
}
