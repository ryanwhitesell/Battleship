//! One match between two players (humans or bots). Server-authoritative:
//! callers feed in `ClientMsg`s and clock ticks, and get back addressed
//! `ServerMsg`s to deliver. Never reveals hidden information early.

use crate::bot::Bot;
use crate::fleet::{Fleet, Impact};
use crate::geom::Coord;
use crate::proto::*;
use crate::rng::Rng;
use crate::rules::{RuleSet, Weapon, UNLIMITED};

/// A message addressed to player slot `to` (0 or 1).
#[derive(Clone, Debug)]
pub struct Out {
    pub to: usize,
    pub msg: ServerMsg,
}

#[derive(Default)]
struct Slot {
    present: bool,
    bot: Option<Bot>,
    fleet: Option<Fleet>,
    pings: u8,
    /// Real time: when sonar is next ready. Turn modes: already pinged this turn if non-zero.
    ping_ready: u64,
}

struct Pending {
    id: u32,
    by: usize,
    targets: Vec<Coord>,
    impact_at: u64,
}

pub struct Session {
    pub code: String,
    pub rules: RuleSet,
    rng: Rng,
    phase: Phase,
    slots: [Slot; 2],
    turn: usize,
    pending: Vec<Pending>,
    next_shot: u32,
}

fn err(to: usize, message: &str) -> Vec<Out> {
    vec![Out { to, msg: ServerMsg::Error { message: message.to_string() } }]
}

fn views(f: &Fleet) -> Vec<ShipView> {
    f.ships.iter().enumerate().map(|(i, s)| ShipView::of(i, s)).collect()
}

impl Session {
    pub fn new(code: String, rules: RuleSet, seed: u64) -> Self {
        Self {
            code,
            rules,
            rng: Rng::new(seed),
            phase: Phase::Waiting,
            slots: [Slot::default(), Slot::default()],
            turn: 0,
            pending: vec![],
            next_shot: 1,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn player_count(&self) -> usize {
        self.slots.iter().filter(|s| s.present).count()
    }

    pub fn human_count(&self) -> usize {
        self.slots.iter().filter(|s| s.present && s.bot.is_none()).count()
    }

    pub fn add_player(&mut self, bot: bool, now: u64) -> Result<(usize, Vec<Out>), &'static str> {
        if self.phase != Phase::Waiting {
            return Err("room is not accepting players");
        }
        let idx = self.slots.iter().position(|s| !s.present).ok_or("room is full")?;
        self.slots[idx] = Slot {
            present: true,
            bot: if bot { Some(Bot::new(self.rng.next_u64())) } else { None },
            fleet: None,
            pings: self.rules.pings,
            ping_ready: 0,
        };
        let mut raw = vec![Out {
            to: idx,
            msg: ServerMsg::RoomJoined { code: self.code.clone(), you: idx as u8, rules: self.rules },
        }];
        if self.player_count() == 2 {
            self.phase = Phase::Placement;
            for to in 0..2 {
                raw.push(Out { to, msg: ServerMsg::Phase(Phase::Placement) });
            }
        } else {
            raw.push(Out { to: idx, msg: ServerMsg::Phase(Phase::Waiting) });
        }
        Ok((idx, self.route(raw, now)))
    }

    pub fn remove_player(&mut self, idx: usize, now: u64) -> Vec<Out> {
        if idx > 1 || !self.slots[idx].present {
            return vec![];
        }
        self.slots[idx] = Slot::default();
        let other = 1 - idx;
        let mut raw = vec![];
        if matches!(self.phase, Phase::Placement | Phase::Battle) && self.slots[other].present {
            self.phase = Phase::Over { winner: other as u8 };
            raw.push(Out { to: other, msg: ServerMsg::OpponentLeft });
            raw.push(Out { to: other, msg: ServerMsg::Phase(self.phase) });
        }
        self.route(raw, now)
    }

    pub fn handle(&mut self, from: usize, msg: ClientMsg, now: u64) -> Vec<Out> {
        let raw = self.handle_raw(from, msg, now);
        self.route(raw, now)
    }

    pub fn tick(&mut self, now: u64) -> Vec<Out> {
        let mut raw = vec![];
        for i in 0..2 {
            let msgs = match self.slots[i].bot.as_mut() {
                Some(b) if self.slots[i].present => b.poll(now),
                _ => vec![],
            };
            for m in msgs {
                raw.extend(self.handle_raw(i, m, now));
            }
        }
        if self.phase == Phase::Battle {
            let mut due: Vec<Pending> = vec![];
            let mut i = 0;
            while i < self.pending.len() {
                if self.pending[i].impact_at <= now {
                    due.push(self.pending.swap_remove(i));
                } else {
                    i += 1;
                }
            }
            due.sort_by_key(|p| (p.impact_at, p.id));
            for p in due {
                if self.phase == Phase::Battle {
                    raw.extend(self.resolve(p));
                }
            }
        }
        self.route(raw, now)
    }

    /// Deliver bot-bound messages to bots, return the human-bound rest.
    fn route(&mut self, raw: Vec<Out>, now: u64) -> Vec<Out> {
        let mut human = vec![];
        for o in raw {
            match self.slots[o.to].bot.as_mut() {
                Some(b) => b.on_msg(now, &o.msg),
                None => human.push(o),
            }
        }
        human
    }

    fn handle_raw(&mut self, from: usize, msg: ClientMsg, now: u64) -> Vec<Out> {
        if from > 1 || !self.slots[from].present {
            return vec![];
        }
        match msg {
            ClientMsg::PlaceFleet { ships } => self.place(from, ships, now),
            ClientMsg::Fire { ship, target } => self.fire(from, ship, target, now),
            ClientMsg::Move { ship, action } => self.mv(from, ship, action, now),
            ClientMsg::Ping { target } => self.ping(from, target, now),
            ClientMsg::Leave => vec![],
            ClientMsg::StartGame | ClientMsg::AddBot | ClientMsg::SetTeam { .. } => err(from, "that only applies to arena games"),
            ClientMsg::CreateRoom { .. } | ClientMsg::JoinRoom { .. } | ClientMsg::ListRooms => err(from, "already in a room"),
        }
    }

    fn place(&mut self, from: usize, ships: Vec<crate::fleet::Placement>, now: u64) -> Vec<Out> {
        if self.phase != Phase::Placement {
            return err(from, "not placing ships right now");
        }
        if self.slots[from].fleet.is_some() {
            return err(from, "fleet already locked in");
        }
        let fleet = match Fleet::from_placements(&ships, &self.rules) {
            Ok(f) => f,
            Err(e) => return err(from, e),
        };
        let mut out = vec![Out { to: from, msg: ServerMsg::Fleet(views(&fleet)) }];
        self.slots[from].fleet = Some(fleet);
        out.push(Out { to: 1 - from, msg: ServerMsg::OpponentReady });
        if self.slots.iter().all(|s| s.fleet.is_some()) {
            out.extend(self.start_battle(now));
        }
        out
    }

    fn start_battle(&mut self, now: u64) -> Vec<Out> {
        self.phase = Phase::Battle;
        self.turn = self.rng.range(2) as usize;
        let realtime = self.rules.realtime;
        let mut out = vec![];
        for i in 0..2 {
            let enemy = self.slots[1 - i].fleet.as_ref().map(|f| f.ships.iter().map(|s| s.kind).collect()).unwrap_or_default();
            out.push(Out { to: i, msg: ServerMsg::EnemyFleet(enemy) });
            if realtime {
                if let Some(f) = self.slots[i].fleet.as_mut() {
                    for s in f.ships.iter_mut() {
                        s.fire_ready = now + self.rules.start_delay_ms;
                        s.move_ready = now + self.rules.start_delay_ms;
                    }
                }
            }
            out.push(Out { to: i, msg: ServerMsg::Phase(Phase::Battle) });
            if let Some(f) = self.slots[i].fleet.as_ref() {
                out.push(Out { to: i, msg: ServerMsg::Fleet(views(f)) });
            }
            if !realtime {
                out.push(Out { to: i, msg: ServerMsg::Turn { yours: self.turn == i } });
            }
        }
        out
    }

    /// Starts the next turn: the player now on turn reloads a step and may ping again.
    fn turn_msgs(&mut self) -> Vec<Out> {
        let who = self.turn;
        let mut out = vec![];
        self.slots[who].ping_ready = 0;
        if let Some(f) = self.slots[who].fleet.as_mut() {
            if f.ships.iter().any(|s| s.reload > 0) {
                for s in f.ships.iter_mut() {
                    s.reload = s.reload.saturating_sub(1);
                }
                out.push(Out { to: who, msg: ServerMsg::Fleet(views(f)) });
            }
        }
        out.extend((0..2).map(|i| Out { to: i, msg: ServerMsg::Turn { yours: who == i } }));
        out
    }

    fn ping(&mut self, from: usize, target: Coord, now: u64) -> Vec<Out> {
        if self.phase != Phase::Battle {
            return err(from, "the battle hasn't started");
        }
        if !target.on(self.rules.board) {
            return err(from, "target is off the board");
        }
        let realtime = self.rules.realtime;
        if !realtime && (self.turn != from || !self.pending.is_empty()) {
            return err(from, "not your turn");
        }
        if self.slots[from].pings == 0 {
            return err(from, "no sonar pings left");
        }
        if realtime && now < self.slots[from].ping_ready {
            return err(from, "sonar is recharging");
        }
        if !realtime && self.slots[from].ping_ready != 0 {
            return err(from, "one ping a turn");
        }
        let radius = self.rules.ping_radius();
        let contacts = match self.slots[1 - from].fleet.as_ref() {
            Some(f) => f.sonar(target, radius),
            None => return err(from, "no enemy fleet"),
        };
        let slot = &mut self.slots[from];
        if slot.pings < UNLIMITED {
            slot.pings -= 1;
        }
        slot.ping_ready = if realtime { now + self.rules.ping_cooldown_ms } else { 1 };
        let (left, ready_at) = (slot.pings, slot.ping_ready);
        vec![
            Out { to: from, msg: ServerMsg::Ping { by_you: true, center: target, radius, contacts, left, ready_at } },
            Out { to: 1 - from, msg: ServerMsg::Ping { by_you: false, center: target, radius, contacts: vec![], left: 0, ready_at: 0 } },
        ]
    }

    fn fire(&mut self, from: usize, ship: u8, target: Coord, now: u64) -> Vec<Out> {
        if self.phase != Phase::Battle {
            return err(from, "the battle hasn't started");
        }
        let realtime = self.rules.realtime;
        if !realtime && (self.turn != from || !self.pending.is_empty()) {
            return err(from, "not your turn");
        }
        if !target.on(self.rules.board) {
            return err(from, "target is off the board");
        }
        let weapon = {
            let Some(fleet) = self.slots[from].fleet.as_mut() else {
                return err(from, "no fleet");
            };
            let Some(s) = fleet.ships.get_mut(ship as usize) else {
                return err(from, "no such ship");
            };
            if s.is_sunk() {
                return err(from, "that ship is sunk");
            }
            let mut weapon = if self.rules.specials { s.kind.weapon() } else { Weapon::Single };
            if realtime {
                if now < s.fire_ready {
                    return err(from, "ship is reloading");
                }
                s.fire_ready = now + weapon.cooldown_ms();
            } else if weapon != Weapon::Single {
                // still loading: the deck gun speaks instead, so a turn is never wasted
                if s.reload > 0 {
                    weapon = Weapon::Single;
                } else {
                    s.reload = weapon.reload_turns();
                }
            }
            weapon
        };
        let targets: Vec<Coord> = weapon
            .offsets()
            .iter()
            .map(|&(dx, dy)| target.offset(dx, dy))
            .filter(|c| c.on(self.rules.board))
            .collect();
        let shot = self.next_shot;
        self.next_shot += 1;
        let impact_at = now + self.rules.flight_ms;
        self.pending.push(Pending { id: shot, by: from, targets: targets.clone(), impact_at });

        let mut out = vec![
            Out {
                to: from,
                msg: ServerMsg::ShotLaunched {
                    shot,
                    by_you: true,
                    ship: Some(ship),
                    targets: targets.clone(),
                    launched_at: now,
                    impact_at,
                },
            },
            Out {
                to: 1 - from,
                msg: ServerMsg::ShotLaunched {
                    shot,
                    by_you: false,
                    ship: None,
                    targets,
                    launched_at: now,
                    impact_at,
                },
            },
        ];
        if realtime || self.rules.specials {
            if let Some(f) = self.slots[from].fleet.as_ref() {
                out.push(Out { to: from, msg: ServerMsg::Fleet(views(f)) });
            }
        }
        out
    }

    fn mv(&mut self, from: usize, ship: u8, action: crate::fleet::MoveAction, now: u64) -> Vec<Out> {
        if self.phase != Phase::Battle {
            return err(from, "the battle hasn't started");
        }
        if !self.rules.moving {
            return err(from, "ships can't move in this mode");
        }
        let realtime = self.rules.realtime;
        if !realtime && (self.turn != from || !self.pending.is_empty()) {
            return err(from, "not your turn");
        }
        let move_cd = self.rules.move_cooldown_ms;
        {
            let Some(fleet) = self.slots[from].fleet.as_mut() else {
                return err(from, "no fleet");
            };
            let Some(s) = fleet.ships.get(ship as usize) else {
                return err(from, "no such ship");
            };
            if realtime && now < s.move_ready {
                return err(from, "engines still cooling");
            }
            if let Err(e) = fleet.try_move(ship as usize, action) {
                return err(from, e);
            }
            if realtime {
                fleet.ships[ship as usize].move_ready = now + move_cd;
            }
        }
        let mut out = vec![Out { to: 1 - from, msg: ServerMsg::OpponentMoved }];
        if let Some(f) = self.slots[from].fleet.as_ref() {
            out.push(Out { to: from, msg: ServerMsg::Fleet(views(f)) });
        }
        if !realtime {
            self.turn = 1 - self.turn;
            out.extend(self.turn_msgs());
        }
        out
    }

    fn resolve(&mut self, p: Pending) -> Vec<Out> {
        let victim = 1 - p.by;
        let mut cells = vec![];
        let mut sunk = vec![];
        let mut any_hit = false;
        let (all_sunk, victim_views) = {
            let Some(fleet) = self.slots[victim].fleet.as_mut() else { return vec![] };
            for &c in &p.targets {
                match fleet.impact(c) {
                    Impact::Miss => cells.push(CellResult { coord: c, hit: false }),
                    Impact::Hit => {
                        any_hit = true;
                        cells.push(CellResult { coord: c, hit: true });
                    }
                    Impact::Sunk(id) => {
                        any_hit = true;
                        cells.push(CellResult { coord: c, hit: true });
                        sunk.push(ShipReveal::of(id as usize, &fleet.ships[id as usize]));
                    }
                }
            }
            (fleet.all_sunk(), views(fleet))
        };
        let mut out = vec![
            Out {
                to: p.by,
                msg: ServerMsg::ShotResolved {
                    shot: p.id,
                    by_you: true,
                    cells: cells.clone(),
                    sunk: sunk.clone(),
                },
            },
            Out {
                to: victim,
                msg: ServerMsg::ShotResolved { shot: p.id, by_you: false, cells, sunk },
            },
            Out { to: victim, msg: ServerMsg::Fleet(victim_views) },
        ];
        if all_sunk {
            self.phase = Phase::Over { winner: p.by as u8 };
            self.pending.clear();
            for i in 0..2 {
                let enemy = self.slots[1 - i]
                    .fleet
                    .as_ref()
                    .map(|f| f.ships.iter().enumerate().map(|(k, s)| ShipReveal::of(k, s)).collect())
                    .unwrap_or_default();
                out.push(Out { to: i, msg: ServerMsg::GameOver { you_won: i == p.by, enemy } });
                out.push(Out { to: i, msg: ServerMsg::Phase(self.phase) });
            }
        } else if !self.rules.realtime {
            if !(self.rules.hit_again && any_hit) {
                self.turn = 1 - self.turn;
            }
            out.extend(self.turn_msgs());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::{MoveAction, Placement};
    use crate::geom::{Dir, Orient};
    use crate::rules::Mode;

    fn row_fleet() -> Vec<Placement> {
        (0..5)
            .map(|i| Placement { id: i, kind: crate::ship::ShipKind::CLASSIC[i as usize], origin: Coord::new(0, 2 * i as i8), orient: Orient::H })
            .collect()
    }

    fn human_session(mode: Mode) -> Session {
        let mut s = Session::new("TEST".into(), RuleSet::for_mode(mode), 7);
        s.add_player(false, 0).unwrap();
        s.add_player(false, 0).unwrap();
        s
    }

    fn has<F: Fn(&ServerMsg) -> bool>(outs: &[Out], to: usize, f: F) -> bool {
        outs.iter().any(|o| o.to == to && f(&o.msg))
    }

    #[test]
    fn full_flow_two_humans_classic() {
        let mut s = human_session(Mode::Classic);
        assert_eq!(s.phase(), Phase::Placement);
        s.handle(0, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        let outs = s.handle(1, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        assert_eq!(s.phase(), Phase::Battle);
        assert!(has(&outs, 0, |m| matches!(m, ServerMsg::Turn { .. })));
        let first = s.turn;
        // The player who is NOT on turn may not fire.
        let bad = s.handle(1 - first, ClientMsg::Fire { ship: 0, target: Coord::new(0, 0) }, 10);
        assert!(has(&bad, 1 - first, |m| matches!(m, ServerMsg::Error { .. })));
        // The shooter hits the carrier at (0,0).
        let shot = s.handle(first, ClientMsg::Fire { ship: 0, target: Coord::new(0, 0) }, 10);
        assert!(has(&shot, first, |m| matches!(m, ServerMsg::ShotLaunched { by_you: true, ship: Some(0), .. })));
        // Defender is told about the bomb but not where it came from.
        assert!(has(&shot, 1 - first, |m| matches!(m, ServerMsg::ShotLaunched { by_you: false, ship: None, .. })));
        // No resolve before flight time elapses.
        assert!(s.tick(500).is_empty());
        let done = s.tick(10 + s.rules.flight_ms);
        assert!(has(&done, first, |m| matches!(m, ServerMsg::ShotResolved { by_you: true, cells, .. } if cells[0].hit)));
        assert!(has(&done, 1 - first, |m| matches!(m, ServerMsg::Turn { yours: true })));
    }

    #[test]
    fn chaos_cooldowns_and_dodging() {
        let mut s = human_session(Mode::Chaos);
        s.handle(0, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        s.handle(1, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        let go = s.rules.start_delay_ms;
        // Too early.
        let early = s.handle(0, ClientMsg::Fire { ship: 4, target: Coord::new(0, 8) }, go - 1);
        assert!(has(&early, 0, |m| matches!(m, ServerMsg::Error { .. })));
        // Destroyer fires at the enemy destroyer cell (0,8).
        let t0 = go + 100;
        s.handle(0, ClientMsg::Fire { ship: 4, target: Coord::new(0, 8) }, t0);
        // Reloading.
        let again = s.handle(0, ClientMsg::Fire { ship: 4, target: Coord::new(0, 8) }, t0 + 100);
        assert!(has(&again, 0, |m| matches!(m, ServerMsg::Error { .. })));
        // Enemy dodges while the bomb is in the air.
        let mv = s.handle(1, ClientMsg::Move { ship: 4, action: MoveAction::Shift(Dir::Down) }, t0 + 200);
        assert!(has(&mv, 1, |m| matches!(m, ServerMsg::Fleet(_))));
        let done = s.tick(t0 + s.rules.flight_ms);
        // Bomb lands on (0,8) which is now empty water... the destroyer moved to row 9.
        assert!(has(&done, 0, |m| matches!(m, ServerMsg::ShotResolved { cells, .. } if !cells[0].hit)));
        // Moving again straight away is refused (cooldown).
        let again = s.handle(1, ClientMsg::Move { ship: 4, action: MoveAction::Shift(Dir::Up) }, t0 + 300);
        assert!(has(&again, 1, |m| matches!(m, ServerMsg::Error { .. })));
    }

    #[test]
    fn multi_cell_weapon_is_clipped_to_the_board() {
        let mut s = human_session(Mode::Chaos);
        s.handle(0, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        s.handle(1, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        let t = s.rules.start_delay_ms + 1;
        let outs = s.handle(0, ClientMsg::Fire { ship: 0, target: Coord::new(0, 0) }, t); // carrier = plus
        let n = outs
            .iter()
            .find_map(|o| match &o.msg {
                ServerMsg::ShotLaunched { by_you: true, targets, .. } => Some(targets.len()),
                _ => None,
            })
            .unwrap();
        assert_eq!(n, 3); // plus at a corner keeps centre + right + down
    }

    /// Bot vs bot, all three modes, simulated clock: every game must finish.
    #[test]
    fn bots_finish_every_mode() {
        for mode in Mode::ALL {
            for seed in 0..3u64 {
                let mut s = Session::new("BOTS".into(), RuleSet::for_mode(mode), seed);
                s.add_player(true, 0).unwrap();
                s.add_player(true, 0).unwrap();
                let mut now = 0;
                while !matches!(s.phase(), Phase::Over { .. }) {
                    now += 50;
                    s.tick(now);
                    assert!(now < 20_000_000, "{mode:?} seed {seed} never ended");
                }
            }
        }
    }

    #[test]
    fn sonar_is_limited_and_private() {
        let mut s = human_session(Mode::Tactics);
        s.handle(0, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        s.handle(1, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        let me = s.turn;
        let outs = s.handle(me, ClientMsg::Ping { target: Coord::new(0, 0) }, 10);
        assert!(has(&outs, me, |m| matches!(m, ServerMsg::Ping { by_you: true, contacts, left: 2, .. } if !contacts.is_empty())));
        assert!(has(&outs, 1 - me, |m| matches!(m, ServerMsg::Ping { by_you: false, contacts, .. } if contacts.is_empty())));
        let again = s.handle(me, ClientMsg::Ping { target: Coord::new(5, 5) }, 11);
        assert!(has(&again, me, |m| matches!(m, ServerMsg::Error { .. })));
        let mut classic = human_session(Mode::Classic);
        classic.handle(0, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        classic.handle(1, ClientMsg::PlaceFleet { ships: row_fleet() }, 0);
        let me = classic.turn;
        let no = classic.handle(me, ClientMsg::Ping { target: Coord::new(0, 0) }, 10);
        assert!(has(&no, me, |m| matches!(m, ServerMsg::Error { .. })));
    }

    /// Every mix of the hosting switches must still produce games that end.
    #[test]
    fn bots_finish_custom_games() {
        for (seed, board, realtime, moving, specials, budget) in [(1u64, 8i8, false, true, true, 20u16), (2, 14, false, false, true, 0), (3, 16, true, true, true, 60), (4, 12, true, false, false, 0)] {
            let rules = RuleSet { board, realtime, moving, specials, budget, ..RuleSet::for_mode(Mode::Custom) }.sanitized();
            let mut s = Session::new("BOTS".into(), rules, seed);
            s.add_player(true, 0).unwrap();
            s.add_player(true, 0).unwrap();
            let mut now = 0;
            while !matches!(s.phase(), Phase::Over { .. }) {
                now += 50;
                s.tick(now);
                assert!(now < 40_000_000, "seed {seed} never ended");
            }
        }
    }
}
