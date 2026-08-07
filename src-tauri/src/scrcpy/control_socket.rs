#![allow(dead_code)]
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::broadcast;

use crate::scrcpy::control_msg::ScrcpyControlMsg;

pub struct ControlSocket {
    pub tx: broadcast::Sender<ScrcpyControlMsg>,
    pub width: u32,
    pub height: u32,
    /// True when this socket was created by a headless scrcpy started for script use.
    /// On disconnect_control, a headless process should be killed; a mirror session should not.
    pub headless: bool,
    /// Unique id for this session; writer tasks check this before evicting so a stale
    /// task from a previous session cannot evict a newer session's socket.
    pub session_id: u64,
    /// Local TCP port used for adb forward; needed to remove the rule on cleanup.
    pub forward_port: u16,
    /// Path to adb binary used when creating this socket; needed to remove the forward rule.
    pub adb_path: String,
}

pub struct ControlSockets {
    pub map: Mutex<HashMap<String, ControlSocket>>,
}

impl ControlSockets {
    pub fn new() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
        }
    }
}

/// Spawn a background task that reads from `rx` and writes serialized
/// control messages to `stream`.  Returns immediately; the task runs until
/// the sender is dropped or the TCP connection closes.
pub fn spawn_writer(stream: TcpStream, mut rx: broadcast::Receiver<ScrcpyControlMsg>) {
    tokio::spawn(async move {
        let (_, mut write_half) = stream.into_split();
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    let data: Vec<u8> = msg.into();
                    if write_half.write_all(&data).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
        let _ = write_half.shutdown().await;
    });
}
