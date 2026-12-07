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
    /// Arena host: begin once at least two captains are aboard.
    StartGame,
    /// Arena host: fill a seat with a computer captain.
    AddBot,
    /// Arena: pick your side (when teams are on), while still in the lobby.
    SetTeam { team: u8 },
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

/// One captain in an arena, as everyone sees them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RosterEntry {
    pub slot: u8,
    pub bot: bool,
    pub host: bool,
    pub team: u8,
    /// Fleet deployed (placement) .
    pub ready: bool,
    pub alive: bool,
    pub ships: u8,
    /// Squares of enemy ships this captain has hit.
    pub hits: u16,
}

/// A teammate's ship, shared with the rest of the team.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllyShip {
    pub owner: u8,
    pub ship: ShipReveal,
    pub damage: u8,
}

/// One square of an arena bomb: who, if anyone, was in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArenaCell {
    pub coord: Coord,
    pub hit: bool,
    pub victim: Option<u8>,
}

/// Arena ship ids on the wire: owner and the ship's number in their fleet.
pub fn wire_id(owner: usize, ship: usize) -> u8 {
    (owner * 8 + ship) as u8
}

/// A game waiting for more players.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomInfo {
    pub code: String,
    pub rules: RuleSet,
    /// Captains aboard now.
    pub joined: u8,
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
    /// Arena: who is aboard, their sides and how they are doing.
    Roster(Vec<RosterEntry>),
    /// Arena teams: where your teammates' ships are.
    Allies(Vec<AllyShip>),
    /// Arena, turn-based: whose go it is and when it runs out (server clock).
    ArenaTurn { who: u8, deadline: u64 },
    /// Arena: a bomb in the air; everyone sees where it is going. `ship` is only for the shooter.
    ArenaShot {
        shot: u32,
        by: u8,
        ship: Option<u8>,
        targets: Vec<Coord>,
        launched_at: u64,
        impact_at: u64,
    },
    /// Arena: where it landed. Sunk ships carry `wire_id`s.
    ArenaResolved { shot: u32, by: u8, cells: Vec<ArenaCell>, sunk: Vec<ShipReveal> },
    PlayerLeft { slot: u8 },
}

/// Every server frame carries the authoritative clock so clients can show
/// cooldown timers that agree with the server.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerPacket {
    pub now: u64,
    pub msg: ServerMsg,
}
