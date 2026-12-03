use crate::geom::{BOARD, MAX_BOARD, MIN_BOARD};
use crate::ship::ShipKind;
use serde::{Deserialize, Serialize};

/// The named starting points offered when hosting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mode {
    /// Alternating turns, one shot each. The original game, never altered.
    Classic,
    /// Small board, short fleet and plenty of sonar.
    Kids,
    /// Alternating turns; spend your turn firing OR repositioning a ship.
    Tactics,
    /// No turns. Every ship has its own cooldown; fire and move any time.
    Chaos,
    /// Whatever the host dials in.
    Custom,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Classic, Mode::Kids, Mode::Tactics, Mode::Chaos, Mode::Custom];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Classic => "Classic",
            Mode::Kids => "Kids",
            Mode::Tactics => "Tactics",
            Mode::Chaos => "Chaos",
            Mode::Custom => "Custom",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Mode::Classic => "The original. 10x10, one shot a turn.",
            Mode::Kids => "Small sea, short fleet, lots of sonar.",
            Mode::Tactics => "Take turns. Fire OR move a ship.",
            Mode::Chaos => "No turns! Cooldowns, special weapons, dodging.",
            Mode::Custom => "Your own rules, board and fleet.",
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
    Cross,
}

impl Weapon {
    pub fn offsets(self) -> &'static [(i8, i8)] {
        match self {
            Weapon::Single => &[(0, 0)],
            Weapon::Pair => &[(0, 0), (1, 0)],
            Weapon::Line3 => &[(-1, 0), (0, 0), (1, 0)],
            Weapon::Square2 => &[(0, 0), (1, 0), (0, 1), (1, 1)],
            Weapon::Plus => &[(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)],
            Weapon::Cross => &[(0, 0), (1, 1), (-1, -1), (1, -1), (-1, 1), (2, 0), (-2, 0)],
        }
    }

    /// Real-time reload.
    pub fn cooldown_ms(self) -> u64 {
        match self {
            Weapon::Single => 3_000,
            Weapon::Pair => 5_000,
            Weapon::Line3 => 7_000,
            Weapon::Square2 => 10_000,
            Weapon::Plus => 14_000,
            Weapon::Cross => 18_000,
        }
    }

    /// Turn modes: own turns the special needs before it can be used again. A ship that is
    /// still reloading fires a single deck-gun shot instead.
    pub fn reload_turns(self) -> u8 {
        match self {
            Weapon::Single => 0,
            Weapon::Pair => 2,
            Weapon::Line3 => 3,
            Weapon::Square2 => 4,
            Weapon::Plus => 5,
            Weapon::Cross => 6,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Weapon::Single => "Deck gun",
            Weapon::Pair => "Torpedo pair",
            Weapon::Line3 => "Broadside",
            Weapon::Square2 => "Barrage",
            Weapon::Plus => "Airstrike",
            Weapon::Cross => "Star salvo",
        }
    }
}

/// Pings a side may be given; `UNLIMITED` never runs out.
pub const UNLIMITED: u8 = 99;
/// Most ships one fleet may hold.
pub const MAX_SHIPS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSet {
    pub mode: Mode,
    /// Board width and height in squares.
    pub board: i8,
    /// No turns: everything runs on cooldowns.
    pub realtime: bool,
    /// Ships may be shifted and rotated during battle.
    pub moving: bool,
    /// Each ship fires its own pattern.
    pub specials: bool,
    /// Sonar pings per side (0 disables).
    pub pings: u8,
    /// Fleet-builder points; 0 gives everyone the standard fleet for the board.
    pub budget: u16,
    /// Time a bomb spends in the air. The impact is resolved at launch + flight.
    pub flight_ms: u64,
    /// Real time: per-ship cooldown after repositioning.
    pub move_cooldown_ms: u64,
    /// Real time: wait between sonar pings.
    pub ping_cooldown_ms: u64,
    /// Turn modes: a hit earns another shot.
    pub hit_again: bool,
    /// Real time: grace period after placement before anyone may fire.
    pub start_delay_ms: u64,
}

impl RuleSet {
    pub fn for_mode(mode: Mode) -> Self {
        let classic = Self {
            mode,
            board: BOARD,
            realtime: false,
            moving: false,
            specials: false,
            pings: 0,
            budget: 0,
            flight_ms: 1_500,
            move_cooldown_ms: 4_000,
            ping_cooldown_ms: 10_000,
            hit_again: false,
            start_delay_ms: 3_000,
        };
        match mode {
            Mode::Classic => classic,
            Mode::Kids => Self { board: 8, pings: 8, hit_again: true, ..classic },
            Mode::Tactics => Self { moving: true, pings: 3, ..classic },
            Mode::Chaos => Self { realtime: true, moving: true, specials: true, pings: 5, ..classic },
            Mode::Custom => Self { moving: true, specials: true, pings: 3, ..classic },
        }
    }

    /// Rules as a server will accept them from a client: Classic and the other presets keep
    /// their own rules, and custom values are clamped to what the game supports.
    pub fn sanitized(self) -> Self {
        if self.mode != Mode::Custom {
            return Self::for_mode(self.mode);
        }
        let base = Self::for_mode(Mode::Custom);
        Self {
            board: self.board.clamp(MIN_BOARD, MAX_BOARD),
            realtime: self.realtime,
            moving: self.moving,
            specials: self.specials,
            pings: self.pings.min(UNLIMITED),
            budget: if self.budget == 0 { 0 } else { self.budget.clamp(10, 90) },
            hit_again: self.hit_again && !self.realtime,
            ..base
        }
    }

    /// The fleet everyone gets when there is no points budget.
    pub fn standard_fleet(&self) -> Vec<ShipKind> {
        use ShipKind::*;
        match self.board {
            i8::MIN..=8 => vec![Battleship, Cruiser, Destroyer, Patrol],
            9..=11 => ShipKind::CLASSIC.to_vec(),
            12..=13 => vec![Carrier, Battleship, Cruiser, Cruiser, Submarine, Destroyer, Destroyer],
            _ => vec![Dreadnought, Carrier, Battleship, Battleship, Cruiser, Submarine, Destroyer, Destroyer, Patrol],
        }
    }

    /// Squares a fleet may cover, so every legal fleet can actually be placed.
    pub fn cell_limit(&self) -> usize {
        (self.board as usize * self.board as usize) * 30 / 100
    }

    /// Checks a fleet's make-up against these rules.
    pub fn check_fleet(&self, kinds: &[ShipKind]) -> Result<(), &'static str> {
        if kinds.is_empty() {
            return Err("pick at least one ship");
        }
        if self.budget == 0 {
            return if kinds == self.standard_fleet().as_slice() { Ok(()) } else { Err("this match uses the standard fleet") };
        }
        if kinds.len() > MAX_SHIPS {
            return Err("too many ships");
        }
        if kinds.iter().map(|k| k.cost()).sum::<u16>() > self.budget {
            return Err("over the points budget");
        }
        if kinds.iter().map(|k| k.len() as usize).sum::<usize>() > self.cell_limit() {
            return Err("too much fleet for this board");
        }
        Ok(())
    }

    /// Half-width of a sonar ping: 3x3, or 5x5 on big boards.
    pub fn ping_radius(&self) -> i8 {
        if self.board >= 13 {
            2
        } else {
            1
        }
    }
}
