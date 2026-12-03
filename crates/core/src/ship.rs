use crate::geom::{Coord, Orient};
use crate::rules::Weapon;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShipKind {
    Carrier,
    Battleship,
    Cruiser,
    Submarine,
    Destroyer,
    Dreadnought,
    Patrol,
    Tug,
}

impl ShipKind {
    /// The classic fleet.
    pub const CLASSIC: [ShipKind; 5] = [
        ShipKind::Carrier,
        ShipKind::Battleship,
        ShipKind::Cruiser,
        ShipKind::Submarine,
        ShipKind::Destroyer,
    ];

    /// Everything that can be bought in the fleet builder, largest first.
    pub const CATALOG: [ShipKind; 8] = [
        ShipKind::Dreadnought,
        ShipKind::Carrier,
        ShipKind::Battleship,
        ShipKind::Cruiser,
        ShipKind::Submarine,
        ShipKind::Destroyer,
        ShipKind::Patrol,
        ShipKind::Tug,
    ];

    pub fn len(self) -> u8 {
        match self {
            ShipKind::Dreadnought => 6,
            ShipKind::Carrier => 5,
            ShipKind::Battleship => 4,
            ShipKind::Cruiser => 3,
            ShipKind::Submarine => 3,
            ShipKind::Destroyer => 2,
            ShipKind::Patrol => 2,
            ShipKind::Tug => 1,
        }
    }

    /// Price in fleet-builder points. The classic fleet costs 28.
    pub fn cost(self) -> u16 {
        match self {
            ShipKind::Dreadnought => 12,
            ShipKind::Carrier => 9,
            ShipKind::Battleship => 7,
            ShipKind::Cruiser => 5,
            ShipKind::Submarine => 4,
            ShipKind::Destroyer => 3,
            ShipKind::Patrol => 3,
            ShipKind::Tug => 1,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ShipKind::Dreadnought => "Dreadnought",
            ShipKind::Carrier => "Carrier",
            ShipKind::Battleship => "Battleship",
            ShipKind::Cruiser => "Cruiser",
            ShipKind::Submarine => "Submarine",
            ShipKind::Destroyer => "Destroyer",
            ShipKind::Patrol => "Patrol Boat",
            ShipKind::Tug => "Tug Boat",
        }
    }

    /// Special weapon, used when a match allows them.
    pub fn weapon(self) -> Weapon {
        match self {
            ShipKind::Dreadnought => Weapon::Cross,
            ShipKind::Carrier => Weapon::Plus,
            ShipKind::Battleship => Weapon::Square2,
            ShipKind::Cruiser => Weapon::Line3,
            ShipKind::Submarine => Weapon::Pair,
            ShipKind::Destroyer | ShipKind::Patrol | ShipKind::Tug => Weapon::Single,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ship {
    pub kind: ShipKind,
    pub origin: Coord,
    pub orient: Orient,
    /// Bit i set == segment i (counted from `origin`) is damaged.
    /// Damage travels with the ship when it moves.
    pub damage: u8,
    pub fire_ready: u64,
    pub move_ready: u64,
    /// Turn modes: own turns left before the special weapon is loaded again.
    pub reload: u8,
}

impl Ship {
    pub fn new(kind: ShipKind, origin: Coord, orient: Orient) -> Self {
        Self { kind, origin, orient, damage: 0, fire_ready: 0, move_ready: 0, reload: 0 }
    }

    pub fn cells(&self) -> Vec<Coord> {
        (0..self.kind.len() as i8)
            .map(|i| match self.orient {
                Orient::H => self.origin.offset(i, 0),
                Orient::V => self.origin.offset(0, i),
            })
            .collect()
    }

    pub fn segment_at(&self, c: Coord) -> Option<u8> {
        self.cells().iter().position(|&x| x == c).map(|i| i as u8)
    }

    pub fn is_sunk(&self) -> bool {
        self.damage.count_ones() as u8 >= self.kind.len()
    }
}
