//! One room's game: a classic two-player match, or an arena of up to eight.

use crate::arena::Arena;
use crate::proto::{ClientMsg, Phase};
use crate::rules::{Mode, RuleSet};
use crate::session::{Out, Session};

pub enum Game {
    Duel(Session),
    Arena(Arena),
}

impl Game {
    pub fn new(code: String, rules: RuleSet, seed: u64) -> Self {
        let rules = rules.sanitized();
        if rules.mode == Mode::Arena {
            Game::Arena(Arena::new(code, rules, seed))
        } else {
            Game::Duel(Session::new(code, rules, seed))
        }
    }

    pub fn code(&self) -> &str {
        match self {
            Game::Duel(s) => &s.code,
            Game::Arena(a) => &a.code,
        }
    }

    pub fn rules(&self) -> RuleSet {
        match self {
            Game::Duel(s) => s.rules,
            Game::Arena(a) => a.rules,
        }
    }

    pub fn phase(&self) -> Phase {
        match self {
            Game::Duel(s) => s.phase(),
            Game::Arena(a) => a.phase(),
        }
    }

    pub fn player_count(&self) -> usize {
        match self {
            Game::Duel(s) => s.player_count(),
            Game::Arena(a) => a.player_count(),
        }
    }

    pub fn human_count(&self) -> usize {
        match self {
            Game::Duel(s) => s.human_count(),
            Game::Arena(a) => a.human_count(),
        }
    }

    /// Seats in the room, so the server can size its connection table.
    pub fn seats(&self) -> usize {
        match self {
            Game::Duel(_) => 2,
            Game::Arena(a) => a.rules.players as usize,
        }
    }

    /// Still open to newcomers (and worth listing in the server browser).
    pub fn open(&self) -> bool {
        self.phase() == Phase::Waiting
            && self.human_count() >= 1
            && match self {
                Game::Duel(s) => s.human_count() == 1 && s.player_count() == 1,
                Game::Arena(a) => a.player_count() < a.rules.players as usize,
            }
    }

    pub fn add_player(&mut self, bot: bool, now: u64) -> Result<(usize, Vec<Out>), &'static str> {
        match self {
            Game::Duel(s) => s.add_player(bot, now),
            Game::Arena(a) => a.add_player(bot, now),
        }
    }

    pub fn remove_player(&mut self, idx: usize, now: u64) -> Vec<Out> {
        match self {
            Game::Duel(s) => s.remove_player(idx, now),
            Game::Arena(a) => a.remove_player(idx, now),
        }
    }

    pub fn handle(&mut self, from: usize, msg: ClientMsg, now: u64) -> Vec<Out> {
        match self {
            Game::Duel(s) => s.handle(from, msg, now),
            Game::Arena(a) => a.handle(from, msg, now),
        }
    }

    pub fn tick(&mut self, now: u64) -> Vec<Out> {
        match self {
            Game::Duel(s) => s.tick(now),
            Game::Arena(a) => a.tick(now),
        }
    }
}
