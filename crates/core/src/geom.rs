use serde::{Deserialize, Serialize};

/// Board is always BOARD x BOARD cells.
pub const BOARD: i8 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Coord {
    pub x: i8,
    pub y: i8,
}

impl Coord {
    pub const fn new(x: i8, y: i8) -> Self {
        Self { x, y }
    }

    pub fn in_bounds(self) -> bool {
        (0..BOARD).contains(&self.x) && (0..BOARD).contains(&self.y)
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
