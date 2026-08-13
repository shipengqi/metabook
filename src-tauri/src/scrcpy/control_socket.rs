#![allow(dead_code)]
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::broadcast;

use crate::scrcpy::control_msg::ScrcpyControlMsg;

use tokio_util::sync::CancellationToken;

pub struct ControlSocket {
    pub tx: broadcast::Sender<ScrcpyControlMsg>,
    pub width: u32,
    pub height: u32,
    /// Actual physical screen resolution (from `adb shell wm size`).
    /// Reserved for HID absolute mouse positioning; InjectTouchEvent uses
    /// `width/height` (stream frame dims) to satisfy scrcpy's frame-size validation.
    pub actual_width: u32,
    pub actual_height: u32,
    pub headless: bool,
    pub session_id: u64,
    pub forward_port: u16,
    pub adb_path: String,
    /// Token to cancel the control-socket reader task on cleanup.
    pub read_token: CancellationToken,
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
