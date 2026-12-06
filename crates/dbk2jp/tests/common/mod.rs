//! Shared fake transport for offline tests. Include with `mod common;`.
#![allow(dead_code)]

use dbk2jp::usb::{Board, BoardError, Result, Transport, Xfer};
use std::sync::{Arc, Mutex};

/// One write seen on the wire, either endpoint.
#[derive(Clone, Debug)]
pub struct Wire {
    pub ep: u8,
    pub bytes: Vec<u8>,
}

/// Fake board. Reads are answered with `reply(last EP 0x06 write)`.
/// `fail_data_write_after = Some(n)`: the first n EP 0x02 writes succeed, the
/// next one (index n, zero-based) fails with `BoardError::Transfer`.
pub struct Scripted {
    pub log: Arc<Mutex<Vec<Wire>>>,
    pub reply: Box<dyn FnMut(&[u8]) -> Vec<u8> + Send>,
    pub fail_data_write_after: Option<usize>,
    last_cmd: Vec<u8>,
    data_writes: usize,
}

impl Transport for Scripted {
    fn path(&self) -> String {
        "scripted".into()
    }
    fn xfer(&mut self, ep: u8, payload: &[u8], read_len: usize, _t: u32) -> Result<Xfer> {
        if read_len > 0 {
            let data = (self.reply)(&self.last_cmd);
            let moved = data.len();
            return Ok(Xfer { nt: 0, usbd: 0, data, moved });
        }
        if ep == 0x02 {
            if let Some(n) = self.fail_data_write_after {
                if self.data_writes >= n {
                    self.data_writes += 1;
                    return Err(BoardError::Transfer("scripted data write failure".into()));
                }
            }
            self.data_writes += 1;
        }
        self.log.lock().unwrap().push(Wire { ep, bytes: payload.to_vec() });
        if ep == 0x06 {
            self.last_cmd = payload.to_vec();
        }
        Ok(Xfer { nt: 0, usbd: 0, data: Vec::new(), moved: payload.len() })
    }
    fn abort_pipe(&mut self, _ep: u8) -> bool {
        true
    }
    fn reset_pipe(&mut self, _ep: u8) -> bool {
        true
    }
    fn close(&mut self) {}
}

pub fn scripted_board_with(
    reply: impl FnMut(&[u8]) -> Vec<u8> + Send + 'static,
    fail_data_write_after: Option<usize>,
) -> (Board, Arc<Mutex<Vec<Wire>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let t = Scripted {
        log: log.clone(),
        reply: Box::new(reply),
        fail_data_write_after,
        last_cmd: Vec::new(),
        data_writes: 0,
    };
    (Board::with_transport(Box::new(t)), log)
}

pub fn scripted_board(
    reply: impl FnMut(&[u8]) -> Vec<u8> + Send + 'static,
) -> (Board, Arc<Mutex<Vec<Wire>>>) {
    scripted_board_with(reply, None)
}

/// 12-byte status reply: opcode echoed in [0..2], byte 7 = `encrypt_state`.
/// 0x0101 additionally reports armed (bit 5) with 189 free slots.
pub fn status_reply(last_cmd: &[u8], encrypt_state: u8) -> Vec<u8> {
    let mut st = vec![0u8; 12];
    for i in 0..2 {
        st[i] = last_cmd.get(i).copied().unwrap_or(0);
    }
    st[7] = encrypt_state;
    if st[0] == 0x01 && st[1] == 0x01 {
        st[2] = 0x2E;
        st[5] = 0x0F;
        st[6] = 0xBD;
    }
    st
}

/// Uppercase hex string.
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02X}", x)).collect()
}

/// The 208 mm swapped-axis field used by the golden captures.
pub fn field_208_swap() -> dbk2jp::Field {
    dbk2jp::Field { size_mm: 208.0, swap_xy: true, ..dbk2jp::Field::new(208.0) }
}

/// EP 0x02 payloads of `tests/golden/<name>.golden` (CR-tolerant). For arm
/// files only arm batches are kept: first command `0211` with P1 = 0x0100
/// (this drops the `laser_off` batches).
pub fn golden_ep2(name: &str) -> Vec<String> {
    let path = format!("{}/tests/golden/{}.golden", env!("CARGO_MANIFEST_DIR"), name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines()
        .map(|l| l.trim())
        .filter_map(|l| l.strip_prefix("ep2 "))
        .map(|h| h.trim().to_string())
        .filter(|h| !name.starts_with("arm_") || (h.len() >= 12 && &h[0..4] == "0211" && &h[8..12] == "0100"))
        .collect()
}
