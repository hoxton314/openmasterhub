//! Real MCP stdio against an isolated daemon without any hardware.
#![cfg(target_os = "linux")]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Processes(std::path::PathBuf, Vec<Child>);
impl Drop for Processes {
    fn drop(&mut self) {
        for child in self.1.iter_mut().rev() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn no_modules_falls_back_to_chat_and_ping_works_during_form() {
    let dir = std::env::temp_dir().join(format!("omh-ask-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let mut processes = Processes(dir.clone(), vec![]);
    let command = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_masterhubd"));
        cmd.env_clear()
            .env("HOME", &dir)
            .env("XDG_RUNTIME_DIR", &dir);
        cmd
    };
    let config = dir.join("config.toml");
    std::fs::write(&config, "[app]\nmcp=true\n").unwrap();
    processes.1.push(
        command()
            .args(["--no-modules", "--config"])
            .arg(config)
            .spawn()
            .unwrap(),
    );
    let socket = dir.join("openmasterhub.sock");
    for _ in 0..200 {
        if socket.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(socket.exists());
    for action in [None, Some("cancel"), Some("accept")] {
        processes.1.push(
            command()
                .arg("mcp")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let client = processes.1.last_mut().unwrap();
        let stdout = client.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let recv = || -> Value {
            serde_json::from_str(&rx.recv_timeout(Duration::from_secs(5)).unwrap()).unwrap()
        };
        let mut send = |msg: Value| writeln!(client.stdin.as_mut().unwrap(), "{msg}").unwrap();
        let caps = if action.is_some() {
            json!({"elicitation":{"form":{}}})
        } else {
            json!({})
        };
        send(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":caps}}));
        assert_eq!(recv()["id"], 1);
        send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        send(
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
            "name":"ask","arguments":{"question":"Continue?","choices":["Yes","No"]}}}),
        );
        if let Some(action) = action {
            let request = recv();
            assert_eq!(request["method"], "elicitation/create");
            send(json!({"jsonrpc":"2.0","id":3,"method":"ping"}));
            assert_eq!(recv(), json!({"jsonrpc":"2.0","id":3,"result":{}}));
            send(
                json!({"jsonrpc":"2.0","id":request["id"],"result":{"action":action,"content":{"choice":"Yes"}}}),
            );
        }
        let answer = recv();
        assert_eq!(answer["id"], 2);
        let expected = if action == Some("accept") {
            "Yes"
        } else {
            "chat"
        };
        assert!(answer["result"].to_string().contains(expected), "{answer}");
        let mut stream = std::os::unix::net::UnixStream::connect(&socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        writeln!(stream, "{}", json!({"id":1,"method":"get_claims"})).unwrap();
        // Release is queued on the controller. Its broadcast may follow the snapshot.
        let released = BufReader::new(stream)
            .lines()
            .map_while(Result::ok)
            .map(|line| serde_json::from_str::<Value>(&line).unwrap())
            .any(|msg| {
                (msg["id"] == 1 && msg["result"] == json!([]))
                    || (msg["event"] == "claims" && msg["data"] == json!([]))
            });
        assert!(released);
    }
}
