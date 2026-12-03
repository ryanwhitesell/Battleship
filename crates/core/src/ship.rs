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
}

impl ShipKind {
    /// Index in this array == ship id everywhere in the protocol.
    pub const ALL: [ShipKind; 5] = [
        ShipKind::Carrier,
        ShipKind::Battleship,
        ShipKind::Cruiser,
        ShipKind::Submarine,
        ShipKind::Destroyer,
    ];

    pub fn len(self) -> u8 {
        match self {
            ShipKind::Carrier => 5,
            ShipKind::Battleship => 4,
            ShipKind::Cruiser => 3,
            ShipKind::Submarine => 3,
            ShipKind::Destroyer => 2,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ShipKind::Carrier => "Carrier",
            ShipKind::Battleship => "Battleship",
            ShipKind::Cruiser => "Cruiser",
            ShipKind::Submarine => "Submarine",
            ShipKind::Destroyer => "Destroyer",
        }
    }

    /// Chaos-mode special weapon.
    pub fn weapon(self) -> Weapon {
        match self {
            ShipKind::Carrier => Weapon::Plus,
            ShipKind::Battleship => Weapon::Square2,
            ShipKind::Cruiser => Weapon::Line3,
            ShipKind::Submarine => Weapon::Pair,
            ShipKind::Destroyer => Weapon::Single,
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
}

impl Ship {
    pub fn new(kind: ShipKind, origin: Coord, orient: Orient) -> Self {
        Self { kind, origin, orient, damage: 0, fire_ready: 0, move_ready: 0 }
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
