use serde::{Deserialize, Serialize};

/// The classic board is BOARD x BOARD cells; custom matches may be smaller or larger.
pub const BOARD: i8 = 10;
pub const MIN_BOARD: i8 = 8;
pub const MAX_BOARD: i8 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Coord {
    pub x: i8,
    pub y: i8,
}

impl Coord {
    pub const fn new(x: i8, y: i8) -> Self {
        Self { x, y }
    }

    /// Is this square on a `size` x `size` board?
    pub fn on(self, size: i8) -> bool {
        (0..size).contains(&self.x) && (0..size).contains(&self.y)
    }

    /// Saturating so hostile client input can never overflow.
    pub fn offset(self, dx: i8, dy: i8) -> Self {
        Self::new(self.x.saturating_add(dx), self.y.saturating_add(dy))
    }

    /// Classic notation, e.g. `B7`.
    pub fn label(self) -> String {
        format!("{}{}", (b'A' + self.x.clamp(0, 25) as u8) as char, self.y + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Orient {
    H,
    V,
}

impl Orient {
    pub fn flip(self) -> Self {
        match self {
            Orient::H => Orient::V,
            Orient::V => Orient::H,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    pub fn delta(self) -> (i8, i8) {
        match self {
            Dir::Up => (0, -1),
            Dir::Down => (0, 1),
            Dir::Left => (-1, 0),
            Dir::Right => (1, 0),
        }
    }
}
