use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mode {
    /// Alternating turns, one shot each. The original game.
    Classic,
    /// Alternating turns; spend your turn firing OR repositioning a ship.
    Tactics,
    /// No turns. Every ship has its own cooldown; fire and move any time.
    Chaos,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Classic, Mode::Tactics, Mode::Chaos];

    pub fn is_realtime(self) -> bool {
        matches!(self, Mode::Chaos)
    }

    pub fn allows_move(self) -> bool {
        !matches!(self, Mode::Classic)
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Classic => "Classic",
            Mode::Tactics => "Tactics",
            Mode::Chaos => "Chaos",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Mode::Classic => "Take turns. One shot each. The original.",
            Mode::Tactics => "Take turns. Fire OR move a ship.",
            Mode::Chaos => "No turns! Ship cooldowns, special weapons, dodge in flight.",
        }
    }
}

/// Shot patterns. Offsets are relative to the targeted cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Weapon {
    Single,
    Pair,
    Line3,
    Square2,
    Plus,
}

impl Weapon {
    pub fn offsets(self) -> &'static [(i8, i8)] {
        match self {
            Weapon::Single => &[(0, 0)],
            Weapon::Pair => &[(0, 0), (1, 0)],
            Weapon::Line3 => &[(-1, 0), (0, 0), (1, 0)],
            Weapon::Square2 => &[(0, 0), (1, 0), (0, 1), (1, 1)],
            Weapon::Plus => &[(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)],
        }
    }

    pub fn cooldown_ms(self) -> u64 {
        match self {
            Weapon::Single => 3_000,
            Weapon::Pair => 5_000,
            Weapon::Line3 => 7_000,
            Weapon::Square2 => 10_000,
            Weapon::Plus => 14_000,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Weapon::Single => "Deck gun",
            Weapon::Pair => "Torpedo pair",
            Weapon::Line3 => "Broadside",
            Weapon::Square2 => "Barrage",
            Weapon::Plus => "Airstrike",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSet {
    pub mode: Mode,
    /// Time a bomb spends in the air. The impact is resolved at launch + flight.
    pub flight_ms: u64,
    /// Chaos: per-ship cooldown after repositioning.
    pub move_cooldown_ms: u64,
    /// Turn modes: a hit earns another shot.
    pub hit_again: bool,
    /// Chaos: grace period after placement before anyone may fire.
    pub start_delay_ms: u64,
}

impl RuleSet {
    pub fn for_mode(mode: Mode) -> Self {
        Self {
            mode,
            flight_ms: 1_500,
            move_cooldown_ms: 4_000,
            hit_again: false,
            start_delay_ms: 3_000,
        }
    }
}
