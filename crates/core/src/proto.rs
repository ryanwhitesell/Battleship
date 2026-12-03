//! Wire protocol (JSON text frames over a WebSocket).

use crate::fleet::{MoveAction, Placement};
use crate::geom::{Coord, Orient};
use crate::rules::{Mode, RuleSet};
use crate::ship::{Ship, ShipKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ClientMsg {
    CreateRoom { mode: Mode, vs_bot: bool },
    JoinRoom { code: String },
    PlaceFleet { ships: Vec<Placement> },
    Fire { ship: u8, target: Coord },
    Move { ship: u8, action: MoveAction },
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Waiting,
    Placement,
    Battle,
    Over { winner: u8 },
}

/// One of *your own* ships, with cooldown timestamps (server clock, ms).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipView {
    pub id: u8,
    pub kind: ShipKind,
    pub origin: Coord,
    pub orient: Orient,
    pub damage: u8,
    pub fire_ready: u64,
    pub move_ready: u64,
}

impl ShipView {
    pub fn of(id: usize, s: &Ship) -> Self {
        Self {
            id: id as u8,
            kind: s.kind,
            origin: s.origin,
            orient: s.orient,
            damage: s.damage,
            fire_ready: s.fire_ready,
            move_ready: s.move_ready,
        }
    }

    pub fn is_sunk(&self) -> bool {
        self.damage.count_ones() as u8 >= self.kind.len()
    }

    pub fn cells(&self) -> Vec<Coord> {
        Ship::new(self.kind, self.origin, self.orient).cells()
    }
}

/// A ship whose position is revealed (sunk, or game over).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipReveal {
    pub id: u8,
    pub kind: ShipKind,
    pub origin: Coord,
    pub orient: Orient,
}

impl ShipReveal {
    pub fn of(id: usize, s: &Ship) -> Self {
        Self { id: id as u8, kind: s.kind, origin: s.origin, orient: s.orient }
    }

    pub fn cells(&self) -> Vec<Coord> {
        Ship::new(self.kind, self.origin, self.orient).cells()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellResult {
    pub coord: Coord,
    pub hit: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ServerMsg {
    RoomJoined { code: String, you: u8, rules: RuleSet },
    Phase(Phase),
    OpponentReady,
    OpponentMoved,
    OpponentLeft,
    /// Snapshot of your own fleet (after placement, being hit, moving, firing).
    Fleet(Vec<ShipView>),
    /// Turn-based modes only.
    Turn { yours: bool },
    /// A bomb is in the air. `ship` / the origin are only known to the shooter.
    ShotLaunched {
        shot: u32,
        by_you: bool,
        ship: Option<u8>,
        targets: Vec<Coord>,
        launched_at: u64,
        impact_at: u64,
    },
    ShotResolved {
        shot: u32,
        by_you: bool,
        cells: Vec<CellResult>,
        sunk: Vec<ShipReveal>,
    },
    GameOver { you_won: bool, enemy: Vec<ShipReveal> },
    Error { message: String },
}

/// Every server frame carries the authoritative clock so clients can show
/// cooldown timers that agree with the server.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerPacket {
    pub now: u64,
    pub msg: ServerMsg,
}
