use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use eframe::egui;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Stream, prelude::*};
use serde::{Deserialize, Serialize};

const SOCKET_NAME: &str = "doleunzip-instance-v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Command {
    Open(Vec<PathBuf>),
    Extract(Vec<PathBuf>),
    Compress(Vec<PathBuf>),
}

pub struct Instance {
    pub rx: Receiver<Command>,
    repaint: Arc<Mutex<Option<egui::Context>>>,
}

impl Instance {
    pub fn set_context(&self, ctx: &egui::Context) {
        if let Ok(mut slot) = self.repaint.lock() {
            *slot = Some(ctx.clone());
        }
    }

    pub fn into_rx(self) -> Receiver<Command> {
        self.rx
    }
}

pub enum Start {
    Primary(Instance),
    Forwarded,
}

pub fn start(command: Command) -> Result<Start, String> {
    let name = SOCKET_NAME
        .to_ns_name::<GenericNamespaced>()
        .map_err(|error| format!("단일 실행 소켓 이름을 만들지 못했습니다: {error}"))?;

    for _ in 0..20 {
        if let Ok(stream) = Stream::connect(name.clone()) {
            if send(stream, &command).is_ok() {
                return Ok(Start::Forwarded);
            }
        }

        match ListenerOptions::new().name(name.clone()).create_sync() {
            Ok(listener) => {
                let (tx, rx) = mpsc::channel();
                let repaint = Arc::new(Mutex::new(None));
                let repaint_thread = repaint.clone();
                thread::spawn(move || listen(listener, tx, repaint_thread));
                return Ok(Start::Primary(Instance { rx, repaint }));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => {
                return Err(format!("단일 실행 소켓을 만들지 못했습니다: {error}"));
            }
        }
    }

    Err("실행 중인 DoleunZip에 연결하지 못했습니다.".to_string())
}

fn send(mut stream: Stream, command: &Command) -> Result<(), String> {
    let text = serde_json::to_string(command)
        .map_err(|error| format!("명령을 만들지 못했습니다: {error}"))?;
    stream
        .write_all(text.as_bytes())
        .and_then(|()| stream.write_all(b"\n"))
        .map_err(|error| format!("실행 중인 DoleunZip에 명령을 보내지 못했습니다: {error}"))
}

fn listen(
    listener: LocalSocketListener,
    tx: mpsc::Sender<Command>,
    repaint: Arc<Mutex<Option<egui::Context>>>,
) {
    for connection in listener.incoming().flatten() {
        let mut reader = BufReader::new(connection);
        let mut line = String::new();
        if reader.read_line(&mut line).is_ok() {
            if let Ok(command) = serde_json::from_str::<Command>(line.trim()) {
                let _ = tx.send(command);
                if let Ok(slot) = repaint.lock() {
                    if let Some(ctx) = slot.as_ref() {
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_commands() {
        let command = Command::Compress(vec![
            PathBuf::from(r"C:\사진\1.jpg"),
            PathBuf::from(r"C:\사진\2.jpg"),
        ]);
        let text = serde_json::to_string(&command).unwrap();
        let decoded: Command = serde_json::from_str(&text).unwrap();
        match decoded {
            Command::Compress(paths) => assert_eq!(paths.len(), 2),
            _ => panic!("wrong command"),
        }
    }
}
