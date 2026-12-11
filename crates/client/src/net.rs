//! Browser WebSocket bridge (see web/bs_plugin.js) plus tiny key/value storage.
//! On native builds these are inert stubs so the client still type-checks.

use battleship_core::{ClientMsg, ServerPacket};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetState {
    Idle,
    Connecting,
    Open,
    Closed,
}

#[cfg(target_arch = "wasm32")]
mod sys {
    extern "C" {
        pub fn bs_ws_connect();
        pub fn bs_ws_close();
        pub fn bs_ws_state() -> i32;
        pub fn bs_ws_send(ptr: *const u8, len: u32);
        pub fn bs_ws_next_len() -> i32;
        pub fn bs_ws_read(ptr: *mut u8);
        pub fn bs_store_get(k: i32) -> i32;
        pub fn bs_store_set(k: i32, v: i32);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod sys {
    pub unsafe fn bs_ws_connect() {}
    pub unsafe fn bs_ws_close() {}
    pub unsafe fn bs_ws_state() -> i32 {
        3
    }
    pub unsafe fn bs_ws_send(_: *const u8, _: u32) {}
    pub unsafe fn bs_ws_next_len() -> i32 {
        -1
    }
    pub unsafe fn bs_ws_read(_: *mut u8) {}
    pub unsafe fn bs_store_get(_: i32) -> i32 {
        -1
    }
    pub unsafe fn bs_store_set(_: i32, _: i32) {}
}

pub fn connect() {
    unsafe { sys::bs_ws_connect() }
}

pub fn close() {
    unsafe { sys::bs_ws_close() }
}

pub fn state() -> NetState {
    match unsafe { sys::bs_ws_state() } {
        1 => NetState::Connecting,
        2 => NetState::Open,
        3 => NetState::Closed,
        _ => NetState::Idle,
    }
}

pub fn send(msg: &ClientMsg) {
    if let Ok(s) = serde_json::to_string(msg) {
        unsafe { sys::bs_ws_send(s.as_ptr(), s.len() as u32) }
    }
}

pub fn poll() -> Vec<ServerPacket> {
    let mut out = vec![];
    loop {
        let n = unsafe { sys::bs_ws_next_len() };
        if n < 0 {
            break;
        }
        let mut buf = vec![0u8; n as usize];
        unsafe { sys::bs_ws_read(buf.as_mut_ptr()) };
        if let Ok(p) = serde_json::from_slice::<ServerPacket>(&buf) {
            out.push(p);
        }
    }
    out
}

pub const KEY_THEME: i32 = 1;
pub const KEY_SOUND: i32 = 2;
pub const KEY_GRID: i32 = 3;
pub const KEY_COMIC: i32 = 4;
pub const KEY_DIRECT: i32 = 5;
pub const KEY_QUEUE: i32 = 6;
pub const KEY_BOARD: i32 = 7;
pub const KEY_DETAIL: i32 = 8;
pub const KEY_SCHEME: i32 = 9;
pub const KEY_SKIN: i32 = 10;
pub const KEY_SHIPS: i32 = 11;

pub fn store_get(key: i32) -> Option<i32> {
    let v = unsafe { sys::bs_store_get(key) };
    (v >= 0).then_some(v)
}

pub fn store_set(key: i32, val: i32) {
    unsafe { sys::bs_store_set(key, val) }
}
