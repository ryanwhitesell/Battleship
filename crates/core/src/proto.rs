//! Wire protocol (JSON text frames over a WebSocket).

use crate::fleet::{MoveAction, Placement};
use crate::geom::{Coord, Orient};
use crate::rules::RuleSet;
use crate::ship::{Ship, ShipKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ClientMsg {
    CreateRoom { rules: RuleSet, vs_bot: bool },
    JoinRoom { code: String },
    /// Ask for the open games.
    ListRooms,
    PlaceFleet { ships: Vec<Placement> },
    Fire { ship: u8, target: Coord },
    Move { ship: u8, action: MoveAction },
    /// Sonar the enemy water around a square.
    Ping { target: Coord },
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
    pub reload: u8,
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
            reload: s.reload,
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

/// A game waiting for a second player.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomInfo {
    pub code: String,
    pub rules: RuleSet,
    /// Seconds since it was opened.
    pub waiting: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ServerMsg {
    Rooms(Vec<RoomInfo>),
    /// The classes in the enemy fleet, indexed by ship id (never their positions).
    EnemyFleet(Vec<ShipKind>),
    /// A sonar sweep. The pinging side gets the contacts; the other only learns where.
    Ping { by_you: bool, center: Coord, radius: i8, contacts: Vec<Coord>, left: u8, ready_at: u64 },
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
