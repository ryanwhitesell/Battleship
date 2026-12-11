//! Pure, deterministic Battleship rules engine shared by the server and the
//! browser client. No I/O, no clocks: callers pass `now` in milliseconds.

pub mod arena;
pub mod bot;
pub mod game;
pub mod fleet;
pub mod geom;
pub mod proto;
pub mod rng;
pub mod rules;
pub mod session;
pub mod ship;

pub use fleet::{Fleet, Impact, MoveAction, Placement};
pub use geom::{Coord, Dir, Orient, BOARD, MAX_BOARD, MIN_BOARD};
pub use arena::Arena;
pub use game::Game;
pub use proto::{
    wire_id, AllyShip, ArenaCell, CellResult, ClientMsg, Phase, RoomInfo, RosterEntry, ServerMsg, ServerPacket,
    ShipReveal, ShipView,
};
pub use rng::Rng;
pub use rules::{Mode, RuleSet, Weapon, ALL_SHIPS, MAX_PLAYERS, MAX_SHIPS, UNLIMITED};
pub use session::{Out, Session};
pub use ship::{Ship, ShipKind};
