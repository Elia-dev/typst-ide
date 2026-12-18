#![allow(dead_code)]

use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use ide_core::protocol::Event;
use ide_core::{Engine, EngineOptions};
use serde_json::{Value, json};

pub struct Fixture {
    pub engine: Engine,
    pub events: Receiver<Event>,
    pub dir: tempfile::TempDir,
    _config: tempfile::TempDir,
}

/// Un motore con un progetto temporaneo fatto dei file indicati.
pub fn fixture(files: &[(&str, &str)]) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    for (path, content) in files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, content).unwrap();
    }
    let (sender, events) = channel();
    let config = tempfile::tempdir().unwrap();
    let options =
        EngineOptions { system_fonts: false, config_dir: Some(config.path().to_path_buf()) };
    let engine = Engine::new(options, move |event| {
        let _ = sender.send(event);
    });
    engine.request("project.open", json!({ "path": dir.path() })).unwrap();
    Fixture { engine, events, dir, _config: config }
}

impl Fixture {
    pub fn next(&self, name: &str) -> Value {
        loop {
            let event = self.events.recv_timeout(Duration::from_secs(30)).expect("evento atteso");
            if event.event == name {
                return event.data;
            }
        }
    }

    /// Attende la fine di una compilazione.
    pub fn compiled(&self) {
        loop {
            if self.next("compile.status")["state"] != "compiling" {
                return;
            }
        }
    }

    pub fn open(&self, path: &str) -> String {
        let doc = self.engine.request("doc.open", json!({ "path": path })).unwrap();
        doc["text"].as_str().unwrap().to_string()
    }
}
