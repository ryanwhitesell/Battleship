//! Battleship server: serves the WASM client and hosts matches over WebSockets.
//!
//!   PORT=8080 WEB_DIR=web cargo run -p battleship-server --release

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::Response,
    routing::get,
    Router,
};
use battleship_core::{ClientMsg, Game, Phase, RoomInfo, Rng, ServerMsg, ServerPacket};
use futures_util::{SinkExt, StreamExt};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use axum::http::{header::CACHE_CONTROL, HeaderValue};
use tower_http::{compression::CompressionLayer, services::ServeDir, set_header::SetResponseHeaderLayer};

/// No I or O: easy to read aloud and to tap on a keypad.
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const MAX_MSG_BYTES: usize = 4096;
const MAX_ROOMS: usize = 5_000;

struct Room {
    session: Game,
    /// One connection per seat (two for a duel, up to eight in an arena).
    tx: Vec<Option<UnboundedSender<String>>>,
    idle_since: Option<Instant>,
    opened: Instant,
}

struct Lobby {
    rooms: HashMap<String, Room>,
    rng: Rng,
}

#[derive(Clone)]
struct App {
    lobby: Arc<Mutex<Lobby>>,
    start: Instant,
}

impl App {
    fn now(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
}

fn deliver(room: &Room, now: u64, outs: Vec<battleship_core::Out>) {
    for o in outs {
        if let Some(tx) = room.tx.get(o.to).and_then(|t| t.as_ref()) {
            let pkt = ServerPacket { now, msg: o.msg };
            if let Ok(s) = serde_json::to_string(&pkt) {
                let _ = tx.send(s);
            }
        }
    }
}

fn send(tx: &UnboundedSender<String>, now: u64, msg: ServerMsg) {
    if let Ok(s) = serde_json::to_string(&ServerPacket { now, msg }) {
        let _ = tx.send(s);
    }
}

fn send_error(tx: &UnboundedSender<String>, now: u64, message: &str) {
    send(tx, now, ServerMsg::Error { message: message.to_string() });
}

async fn ws_handler(ws: WebSocketUpgrade, State(app): State<App>) -> Response {
    ws.max_message_size(MAX_MSG_BYTES)
        .on_upgrade(move |socket| connection(socket, app))
}

async fn connection(socket: WebSocket, app: App) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        while let Some(s) = rx.recv().await {
            if sink.send(Message::Text(s.into())).await.is_err() {
                break;
            }
        }
    });

    let mut seat: Option<(String, usize)> = None;

    while let Some(Ok(frame)) = stream.next().await {
        let text = match frame {
            Message::Text(t) => t,
            Message::Close(_) => break,
            _ => continue,
        };
        let now = app.now();
        let Ok(msg) = serde_json::from_str::<ClientMsg>(&text) else {
            send_error(&tx, now, "unreadable message");
            continue;
        };
        let mut lobby = app.lobby.lock().unwrap();
        match (&seat, msg) {
            (None, ClientMsg::ListRooms) => {
                let mut open: Vec<RoomInfo> = lobby
                    .rooms
                    .values()
                    .filter(|r| r.session.open())
                    .map(|r| RoomInfo {
                        code: r.session.code().to_string(),
                        rules: r.session.rules(),
                        joined: r.session.player_count() as u8,
                        waiting: r.opened.elapsed().as_secs() as u32,
                    })
                    .collect();
                open.sort_by_key(|r| r.waiting);
                open.truncate(40);
                send(&tx, now, ServerMsg::Rooms(open));
            }
            (None, ClientMsg::CreateRoom { rules, vs_bot }) => {
                if lobby.rooms.len() >= MAX_ROOMS {
                    send_error(&tx, now, "server is full, try again soon");
                    continue;
                }
                let code = loop {
                    let c: String = (0..4)
                        .map(|_| CODE_ALPHABET[lobby.rng.range(CODE_ALPHABET.len() as u64) as usize] as char)
                        .collect();
                    if !lobby.rooms.contains_key(&c) {
                        break c;
                    }
                };
                let seed = lobby.rng.next_u64();
                let mut session = Game::new(code.clone(), rules, seed);
                let mut room_outs = vec![];
                match session.add_player(false, now) {
                    Ok((_, outs)) => room_outs.extend(outs),
                    Err(e) => {
                        send_error(&tx, now, e);
                        continue;
                    }
                }
                if vs_bot && session.seats() == 2 {
                    if let Ok((_, outs)) = session.add_player(true, now) {
                        room_outs.extend(outs);
                    }
                }
                let mut seats = vec![None; session.seats()];
                seats[0] = Some(tx.clone());
                let room = Room { session, tx: seats, idle_since: None, opened: Instant::now() };
                deliver(&room, now, room_outs);
                lobby.rooms.insert(code.clone(), room);
                seat = Some((code, 0));
            }
            (None, ClientMsg::JoinRoom { code }) => {
                let code = code.trim().to_ascii_uppercase();
                let Some(room) = lobby.rooms.get_mut(&code) else {
                    send_error(&tx, now, "no room with that code");
                    continue;
                };
                match room.session.add_player(false, now) {
                    Ok((idx, outs)) => {
                        room.tx[idx] = Some(tx.clone());
                        deliver(room, now, outs);
                        seat = Some((code, idx));
                    }
                    Err(e) => send_error(&tx, now, e),
                }
            }
            (Some((code, idx)), ClientMsg::Leave) => {
                if let Some(room) = lobby.rooms.get_mut(code) {
                    let outs = room.session.remove_player(*idx, now);
                    deliver(room, now, outs);
                    room.tx[*idx] = None;
                }
                seat = None;
            }
            (Some((code, idx)), msg) => {
                if let Some(room) = lobby.rooms.get_mut(code) {
                    let outs = room.session.handle(*idx, msg, now);
                    deliver(room, now, outs);
                }
            }
            (None, _) => send_error(&tx, now, "join a room first"),
        }
    }

    // Disconnected: free the seat.
    if let Some((code, idx)) = seat {
        let now = app.now();
        let mut lobby = app.lobby.lock().unwrap();
        if let Some(room) = lobby.rooms.get_mut(&code) {
            let outs = room.session.remove_player(idx, now);
            deliver(room, now, outs);
            room.tx[idx] = None;
        }
    }
    writer.abort();
}

/// Drives bots, resolves bombs that have landed, and reaps dead rooms.
async fn ticker(app: App) {
    let mut interval = tokio::time::interval(Duration::from_millis(50));
    loop {
        interval.tick().await;
        let now = app.now();
        let mut lobby = app.lobby.lock().unwrap();
        for room in lobby.rooms.values_mut() {
            let outs = room.session.tick(now);
            deliver(room, now, outs);
            let humans = room.tx.iter().flatten().count();
            if humans == 0 {
                room.idle_since.get_or_insert_with(Instant::now);
            } else {
                room.idle_since = None;
            }
        }
        lobby.rooms.retain(|_, r| {
            let abandoned = r.idle_since.is_some_and(|t| t.elapsed() > Duration::from_secs(30));
            let finished = matches!(r.session.phase(), Phase::Over { .. }) && r.tx.iter().all(|t| t.is_none());
            !(abandoned || finished)
        });
    }
}

#[tokio::main]
async fn main() {
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let web_dir = std::env::var("WEB_DIR").unwrap_or_else(|_| "web".to_string());
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);

    let app_state = App {
        lobby: Arc::new(Mutex::new(Lobby { rooms: HashMap::new(), rng: Rng::new(seed) })),
        start: Instant::now(),
    };
    tokio::spawn(ticker(app_state.clone()));

    let router = Router::new()
        .route("/ws", get(ws_handler))
        .fallback_service(ServeDir::new(&web_dir))
        .layer(CompressionLayer::new())
        // Always revalidate so a fresh build is picked up on reload.
        .layer(SetResponseHeaderLayer::if_not_present(CACHE_CONTROL, HeaderValue::from_static("no-cache")))
        .with_state(app_state);

    let addr = format!("0.0.0.0:{port}");
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    println!("Battleship server on http://localhost:{port}  (serving ./{web_dir})");
    axum::serve(listener, router).await.expect("serve");
}
