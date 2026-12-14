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
            ("/sessions/1/parent_id", json!("absent")),
            ("/sessions/0/parent_id", json!("s1")),
            ("/sessions/1/title", json!(" ")),
            ("/sessions/1/activity", json!("x\ny")),
            ("/sessions/0/progress", json!(1.01)),
            ("/sessions/0/progress", json!(-0.1)),
            ("/visits/0/session_id", json!("absent")),
        ] {
            let mut bad = req.clone();
            let (base, field) = path.rsplit_once('/').unwrap();
            bad["params"].pointer_mut(base).unwrap()[field] = value;
            assert!(send(&mut r, FIRST, &bad)["error"].is_string(), "{bad}");
            assert_eq!(r.rows().count(), 2);
        }
        let mut cycle = req.clone();
        cycle["params"]["sessions"][0]["parent_id"] = json!("s2");
        cycle["params"]["sessions"][1]["parent_id"] = json!("s1");
        assert!(send(&mut r, FIRST, &cycle)["error"].is_string());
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
    reg["params"]["version"] = json!(2);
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
fn bounded_deep_tree_accepts_the_limit_and_rejects_a_cycle() {
    let mut r = Registry::default();
    let mut req = load(&mut r, FIRST, T3);
    let rows: Vec<_> = (0..MAX_SESSIONS)
        .map(|i| {
            let parent = (i + 1 < MAX_SESSIONS).then(|| format!("s{}", i + 1));
            json!({"id":format!("s{i}"),"state":"idle","title":"task","parent_id":parent})
        })
        .collect();
    req["params"]["sessions"] = json!(rows);
    req["params"]["revision"] = json!(2);
    assert_eq!(send(&mut r, FIRST, &req)["result"]["revision"], 2);
    req["params"]["revision"] = json!(3);
    req["params"]["sessions"][MAX_SESSIONS - 1]["parent_id"] = json!("s0");
    assert_eq!(send(&mut r, FIRST, &req)["error"], "parent cycle");
    assert_eq!(r.rows().count(), MAX_SESSIONS);
}
