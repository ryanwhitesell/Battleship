//! A computer opponent. It speaks the exact same protocol as a human client:
//! it is fed `ServerMsg`s and answers with `ClientMsg`s, so the server needs
//! no special cases for it.

use crate::fleet::{Fleet, MoveAction};
use crate::geom::{Coord, Dir, BOARD};
use crate::proto::{ClientMsg, Phase, ServerMsg, ShipView};
use crate::rng::Rng;
use crate::rules::{Mode, RuleSet};
use std::collections::{HashMap, HashSet};

pub struct Bot {
    rng: Rng,
    rules: Option<RuleSet>,
    phase: Option<Phase>,
    placed: bool,
    fleet: Vec<ShipView>,
    my_turn: bool,
    tried: HashSet<Coord>,
    open_hits: Vec<Coord>,
    wake_at: u64,
    /// Arena: my seat, everyone's team, and where my teammates' ships are.
    me: u8,
    teams: HashMap<u8, u8>,
    allies: HashSet<Coord>,
}

impl Bot {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            rules: None,
            phase: None,
            placed: false,
            fleet: vec![],
            my_turn: false,
            tried: HashSet::new(),
            open_hits: vec![],
            wake_at: 0,
            me: 0,
            teams: HashMap::new(),
            allies: HashSet::new(),
        }
    }

    pub fn on_msg(&mut self, now: u64, msg: &ServerMsg) {
        match msg {
            ServerMsg::RoomJoined { rules, you, .. } => {
                self.rules = Some(*rules);
                self.me = *you;
            }
            ServerMsg::Roster(list) => self.teams = list.iter().map(|e| (e.slot, e.team)).collect(),
            ServerMsg::Allies(list) => self.allies = list.iter().flat_map(|a| a.ship.cells()).collect(),
            ServerMsg::ArenaTurn { who, .. } => {
                self.my_turn = *who == self.me;
                if self.my_turn {
                    self.wake_at = now + self.rng.between(900, 1800);
                }
            }
            ServerMsg::ArenaShot { targets, .. } => self.tried.extend(targets.iter().copied()),
            ServerMsg::ArenaResolved { cells, sunk, .. } => {
                let mine = self.teams.get(&self.me).copied();
                for c in cells {
                    self.tried.insert(c.coord);
                    let friendly = c.victim.is_some_and(|v| v == self.me || (mine.is_some() && self.teams.get(&v).copied() == mine && self.rules.is_some_and(|r| r.teams > 0)));
                    if c.hit && !friendly && !self.open_hits.contains(&c.coord) {
                        self.open_hits.push(c.coord);
                    }
                }
                for s in sunk {
                    let cells = s.cells();
                    self.open_hits.retain(|h| !cells.contains(h));
                }
            }
            ServerMsg::Phase(p) => {
                if *p == Phase::Placement {
                    self.wake_at = now + 700;
                }
                if *p == Phase::Battle {
                    self.wake_at = now + self.rng.between(4000, 7000);
                }
                self.phase = Some(*p);
            }
            ServerMsg::Fleet(v) => self.fleet = v.clone(),
            ServerMsg::Turn { yours } => {
                self.my_turn = *yours;
                if *yours {
                    self.wake_at = now + self.rng.between(900, 1800);
                }
            }
            ServerMsg::ShotLaunched { by_you: true, targets, .. } => {
                self.tried.extend(targets.iter().copied());
            }
            ServerMsg::ShotResolved { by_you: true, cells, sunk, .. } => {
                for c in cells.iter().filter(|c| c.hit) {
                    if !self.open_hits.contains(&c.coord) {
                        self.open_hits.push(c.coord);
                    }
                }
                for s in sunk {
                    let cells = s.cells();
                    self.open_hits.retain(|h| !cells.contains(h));
                }
            }
            ServerMsg::Error { .. } => {
                // A rejected move shouldn't stall a turn-based bot.
                if let Some(r) = self.rules.filter(|r| r.mode != Mode::Arena) {
                    if !r.realtime {
                        self.my_turn = true;
                        self.wake_at = now + 600;
                    }
                }
            }
            _ => {}
        }
    }

    pub fn poll(&mut self, now: u64) -> Vec<ClientMsg> {
        if now < self.wake_at {
            return vec![];
        }
        let Some(rules) = self.rules else { return vec![] };
        match self.phase {
            Some(Phase::Placement) if !self.placed => {
                self.placed = true;
                let fleet = if rules.mode == Mode::Arena {
                    let kinds = rules.standard_fleet();
                    Fleet::scatter_in(&mut self.rng, &kinds, rules.board, rules.zone(self.me as usize), &HashSet::new()).unwrap_or_default()
                } else {
                    Fleet::random(&mut self.rng, &rules)
                };
                vec![ClientMsg::PlaceFleet { ships: fleet.placements() }]
            }
            Some(Phase::Battle) => {
                if rules.realtime {
                    self.poll_realtime(now, rules)
                } else if self.my_turn {
                    self.my_turn = false;
                    self.wake_at = now + 400;
                    if rules.moving && self.rng.chance(0.10) {
                        if let Some(m) = self.random_move() {
                            return vec![m];
                        }
                    }
                    let Some(ship) = self.fleet.iter().find(|s| !s.is_sunk()).map(|s| s.id) else {
                        return vec![];
                    };
                    vec![ClientMsg::Fire { ship, target: self.pick_target() }]
                } else {
                    vec![]
                }
            }
            _ => vec![],
        }
    }

    fn poll_realtime(&mut self, now: u64, rules: RuleSet) -> Vec<ClientMsg> {
        let ready: Vec<u8> = self
            .fleet
            .iter()
            .filter(|s| !s.is_sunk() && now >= s.fire_ready)
            .map(|s| s.id)
            .collect();
        if ready.is_empty() {
            self.wake_at = now + 250;
            return vec![];
        }
        if rules.moving && self.rng.chance(0.12) {
            if let Some(m) = self.random_move() {
                self.wake_at = now + self.rng.between(1800, 3200);
                return vec![m];
            }
        }
        let ship = ready[self.rng.range(ready.len() as u64) as usize];
        self.wake_at = now + self.rng.between(2600, 5200);
        vec![ClientMsg::Fire { ship, target: self.pick_target() }]
    }

    fn random_move(&mut self) -> Option<ClientMsg> {
        let alive: Vec<u8> = self.fleet.iter().filter(|s| !s.is_sunk()).map(|s| s.id).collect();
        if alive.is_empty() {
            return None;
        }
        let ship = alive[self.rng.range(alive.len() as u64) as usize];
        let action = match self.rng.range(5) {
            0 => MoveAction::Shift(Dir::Up),
            1 => MoveAction::Shift(Dir::Down),
            2 => MoveAction::Shift(Dir::Left),
            3 => MoveAction::Shift(Dir::Right),
            _ => MoveAction::Rotate,
        };
        Some(ClientMsg::Move { ship, action })
    }

    /// Hunt/target: finish off known hits first (preferring to extend a line),
    /// otherwise sweep a checkerboard.
    fn pick_target(&mut self) -> Coord {
        let size = self.rules.map_or(BOARD, |r| r.board);
        // on a shared sea my own and my teammates' ships are in the way
        let mut avoid: HashSet<Coord> = HashSet::new();
        if self.rules.is_some_and(|r| r.mode == Mode::Arena) {
            avoid.extend(self.allies.iter().copied());
            avoid.extend(self.fleet.iter().filter(|s| !s.is_sunk()).flat_map(|s| s.cells()));
        }
        let mut cands: Vec<(Coord, i32)> = vec![];
        for h in &self.open_hits {
            for (dx, dy) in [(1i8, 0i8), (-1, 0), (0, 1), (0, -1)] {
                let c = h.offset(dx, dy);
                if c.on(size) && !self.tried.contains(&c) && !avoid.contains(&c) {
                    let behind = h.offset(-dx, -dy);
                    let bonus = if self.open_hits.contains(&behind) { 3 } else { 1 };
                    cands.push((c, bonus));
                }
            }
        }
        if let Some(best) = cands.iter().map(|c| c.1).max() {
            let top: Vec<Coord> = cands.iter().filter(|c| c.1 == best).map(|c| c.0).collect();
            return top[self.rng.range(top.len() as u64) as usize];
        }
        let mut parity = vec![];
        let mut any = vec![];
        for y in 0..size {
            for x in 0..size {
                let c = Coord::new(x, y);
                if !self.tried.contains(&c) && !avoid.contains(&c) {
                    any.push(c);
                    if (x + y) % 2 == 0 {
                        parity.push(c);
                    }
                }
            }
        }
        let pool = if !parity.is_empty() { parity } else { any };
        if pool.is_empty() {
            // ships can move, so once every square has been tried, start the search over
            self.tried.clear();
            return Coord::new(self.rng.range(size as u64) as i8, self.rng.range(size as u64) as i8);
        }
        pool[self.rng.range(pool.len() as u64) as usize]
    }
}
