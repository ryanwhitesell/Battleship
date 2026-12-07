//! An arena: two to eight captains (humans or bots) on ONE shared sea. Every ship of every
//! fleet sits on the same board, so a bomb can hit anybody, friends included. Optional teams,
//! turn order or real time, and either random deployment or a start zone each.
//!
//! Same contract as `Session`: callers feed in `ClientMsg`s and clock ticks, and get back
//! addressed `ServerMsg`s. Positions are never revealed early: you only ever learn where
//! your own and your teammates' ships are, plus where bombs fell and which wrecks went down.

use crate::bot::Bot;
use crate::fleet::{Fleet, Impact, MoveAction, Placement};
use crate::geom::Coord;
use crate::proto::*;
use crate::rng::Rng;
use crate::rules::{RuleSet, Weapon, UNLIMITED};
use crate::session::Out;
use crate::ship::Ship;
use std::collections::HashSet;

#[derive(Default)]
struct Seat {
    present: bool,
    bot: Option<Bot>,
    team: u8,
    fleet: Option<Fleet>,
    pings: u8,
    /// Real time: when sonar is next ready. Turn modes: already pinged this turn if non-zero.
    ping_ready: u64,
    hits: u16,
}

struct Pending {
    id: u32,
    by: usize,
    targets: Vec<Coord>,
    impact_at: u64,
}

pub struct Arena {
    pub code: String,
    pub rules: RuleSet,
    rng: Rng,
    phase: Phase,
    seats: Vec<Seat>,
    host: usize,
    turn: usize,
    /// Server clock when the current turn is forfeited (0 = never).
    deadline: u64,
    pending: Vec<Pending>,
    next_shot: u32,
}

fn err(to: usize, message: &str) -> Vec<Out> {
    vec![Out { to, msg: ServerMsg::Error { message: message.to_string() } }]
}

fn views(f: &Fleet) -> Vec<ShipView> {
    f.ships.iter().enumerate().map(|(i, s)| ShipView::of(i, s)).collect()
}

impl Arena {
    pub fn new(code: String, rules: RuleSet, seed: u64) -> Self {
        let rules = rules.sanitized();
        Self {
            code,
            seats: (0..rules.players).map(|_| Seat::default()).collect(),
            rules,
            rng: Rng::new(seed),
            phase: Phase::Waiting,
            host: 0,
            turn: 0,
            deadline: 0,
            pending: vec![],
            next_shot: 1,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn player_count(&self) -> usize {
        self.seats.iter().filter(|s| s.present).count()
    }

    pub fn human_count(&self) -> usize {
        self.seats.iter().filter(|s| s.present && s.bot.is_none()).count()
    }

    fn team_of(&self, i: usize) -> u8 {
        if self.rules.teams > 0 {
            self.seats[i].team
        } else {
            i as u8
        }
    }

    fn allied(&self, a: usize, b: usize) -> bool {
        a == b || (self.rules.teams > 0 && self.seats[a].team == self.seats[b].team)
    }

    fn afloat(&self, i: usize) -> bool {
        self.seats[i].present && self.seats[i].fleet.as_ref().is_some_and(|f| !f.all_sunk())
    }

    fn to_all(&self, msg: &ServerMsg) -> Vec<Out> {
        (0..self.seats.len()).filter(|&i| self.seats[i].present).map(|to| Out { to, msg: msg.clone() }).collect()
    }

    fn roster(&self) -> ServerMsg {
        let battle = matches!(self.phase, Phase::Battle | Phase::Over { .. });
        ServerMsg::Roster(
            (0..self.seats.len())
                .filter(|&i| self.seats[i].present)
                .map(|i| {
                    let s = &self.seats[i];
                    RosterEntry {
                        slot: i as u8,
                        bot: s.bot.is_some(),
                        host: i == self.host,
                        team: self.team_of(i),
                        ready: s.fleet.is_some(),
                        alive: if battle { self.afloat(i) } else { true },
                        ships: s.fleet.as_ref().map_or(0, |f| f.ships.iter().filter(|x| !x.is_sunk()).count() as u8),
                        hits: s.hits,
                    }
                })
                .collect(),
        )
    }

    fn allies_out(&self) -> Vec<Out> {
        if self.rules.teams == 0 {
            return vec![];
        }
        let mut out = vec![];
        for i in (0..self.seats.len()).filter(|&i| self.seats[i].present) {
            let mut list = vec![];
            for j in (0..self.seats.len()).filter(|&j| j != i && self.seats[j].present && self.allied(i, j)) {
                if let Some(f) = self.seats[j].fleet.as_ref() {
                    for (k, s) in f.ships.iter().enumerate() {
                        list.push(AllyShip { owner: j as u8, ship: ShipReveal::of(k, s), damage: s.damage });
                    }
                }
            }
            out.push(Out { to: i, msg: ServerMsg::Allies(list) });
        }
        out
    }

    pub fn add_player(&mut self, bot: bool, now: u64) -> Result<(usize, Vec<Out>), &'static str> {
        if self.phase != Phase::Waiting {
            return Err("this battle has already begun");
        }
        let idx = self.seats.iter().position(|s| !s.present).ok_or("room is full")?;
        let team = if self.rules.teams > 0 {
            (0..self.rules.teams)
                .min_by_key(|t| self.seats.iter().filter(|s| s.present && s.team == *t).count())
                .unwrap_or(0)
        } else {
            0
        };
        if self.player_count() == 0 {
            self.host = idx;
        }
        self.seats[idx] = Seat {
            present: true,
            bot: if bot { Some(Bot::new(self.rng.next_u64())) } else { None },
            team,
            fleet: None,
            pings: self.rules.pings,
            ping_ready: 0,
            hits: 0,
        };
        let mut raw = vec![
            Out { to: idx, msg: ServerMsg::RoomJoined { code: self.code.clone(), you: idx as u8, rules: self.rules } },
            Out { to: idx, msg: ServerMsg::Phase(Phase::Waiting) },
        ];
        raw.extend(self.to_all(&self.roster()));
        Ok((idx, self.route(raw, now)))
    }

    pub fn remove_player(&mut self, idx: usize, now: u64) -> Vec<Out> {
        if idx >= self.seats.len() || !self.seats[idx].present {
            return vec![];
        }
        self.seats[idx] = Seat::default();
        let mut raw = vec![];
        match self.phase {
            Phase::Waiting => {
                if idx == self.host {
                    // humans first, so a room of bots doesn't keep a ghost host
                    if let Some(h) = (0..self.seats.len()).find(|&i| self.seats[i].present && self.seats[i].bot.is_none()).or_else(|| (0..self.seats.len()).find(|&i| self.seats[i].present)) {
                        self.host = h;
                    }
                }
                raw.extend(self.to_all(&self.roster()));
            }
            Phase::Placement | Phase::Battle => {
                raw.extend(self.to_all(&ServerMsg::PlayerLeft { slot: idx as u8 }));
                raw.extend(self.to_all(&self.roster()));
                if self.phase == Phase::Battle {
                    raw.extend(self.allies_out());
                    if !self.rules.realtime && self.turn == idx && self.pending.is_empty() {
                        raw.extend(self.next_turn(now));
                    }
                }
                raw.extend(self.after_change(now));
            }
            Phase::Over { .. } => {}
        }
        self.route(raw, now)
    }

    pub fn handle(&mut self, from: usize, msg: ClientMsg, now: u64) -> Vec<Out> {
        let raw = self.handle_raw(from, msg, now);
        self.route(raw, now)
    }

    pub fn tick(&mut self, now: u64) -> Vec<Out> {
        let mut raw = vec![];
        for i in 0..self.seats.len() {
            let here = self.seats[i].present;
            let msgs = match self.seats[i].bot.as_mut() {
                Some(b) if here => b.poll(now),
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
                    raw.extend(self.resolve(p, now));
                }
            }
            // a captain who sits on their turn loses it
            if self.phase == Phase::Battle && !self.rules.realtime && self.pending.is_empty() && self.deadline > 0 && now >= self.deadline {
                raw.extend(self.next_turn(now));
            }
        }
        self.route(raw, now)
    }

    /// Deliver bot-bound messages to bots, return the human-bound rest.
    fn route(&mut self, raw: Vec<Out>, now: u64) -> Vec<Out> {
        let mut human = vec![];
        for o in raw {
            match self.seats[o.to].bot.as_mut() {
                Some(b) => b.on_msg(now, &o.msg),
                None => human.push(o),
            }
        }
        human
    }

    fn handle_raw(&mut self, from: usize, msg: ClientMsg, now: u64) -> Vec<Out> {
        if from >= self.seats.len() || !self.seats[from].present {
            return vec![];
        }
        match msg {
            ClientMsg::PlaceFleet { ships } => self.place(from, ships, now),
            ClientMsg::Fire { ship, target } => self.fire(from, ship, target, now),
            ClientMsg::Move { ship, action } => self.mv(from, ship, action, now),
            ClientMsg::Ping { target } => self.ping(from, target, now),
            ClientMsg::StartGame => self.start(from, now),
            ClientMsg::AddBot => {
                if from != self.host {
                    return err(from, "only the host can add computer captains");
                }
                match self.add_player(true, now) {
                    Ok((_, outs)) => outs,
                    Err(e) => err(from, e),
                }
            }
            ClientMsg::SetTeam { team } => {
                if self.phase != Phase::Waiting || self.rules.teams == 0 || team >= self.rules.teams {
                    return err(from, "can't change sides now");
                }
                self.seats[from].team = team;
                self.to_all(&self.roster())
            }
            ClientMsg::Leave => vec![],
            ClientMsg::CreateRoom { .. } | ClientMsg::JoinRoom { .. } | ClientMsg::ListRooms => err(from, "already in a room"),
        }
    }

    // ------------------------------------------------------------ the lobby

    fn start(&mut self, from: usize, now: u64) -> Vec<Out> {
        if from != self.host {
            return err(from, "only the host can start the battle");
        }
        if self.phase != Phase::Waiting {
            return err(from, "already started");
        }
        if self.player_count() < 2 {
            return err(from, "need at least two captains");
        }
        if self.rules.teams > 0 {
            let sides: HashSet<u8> = (0..self.seats.len()).filter(|&i| self.seats[i].present).map(|i| self.seats[i].team).collect();
            if sides.len() < 2 {
                return err(from, "need captains on at least two teams");
            }
        }
        if self.rules.random_place {
            self.deploy_everyone();
            return self.start_battle(now);
        }
        self.phase = Phase::Placement;
        let mut out = self.to_all(&ServerMsg::Phase(Phase::Placement));
        out.extend(self.to_all(&self.roster()));
        out
    }

    /// Scatters every present captain's fleet over the whole sea, nobody on anybody else.
    fn deploy_everyone(&mut self) {
        let kinds = self.rules.standard_fleet();
        let board = self.rules.board;
        let mut taken: HashSet<Coord> = HashSet::new();
        let whole = (0, 0, board, board);
        for i in 0..self.seats.len() {
            if !self.seats[i].present {
                continue;
            }
            let fleet = Fleet::scatter_in(&mut self.rng, &kinds, board, whole, &taken)
                .or_else(|| Fleet::scatter_in(&mut self.rng, &kinds, board, self.rules.zone(i), &taken))
                .unwrap_or_else(|| Fleet::scatter(&mut self.rng, &kinds, board));
            for s in &fleet.ships {
                taken.extend(s.cells());
            }
            self.seats[i].fleet = Some(fleet);
        }
    }

    fn place(&mut self, from: usize, ships: Vec<Placement>, now: u64) -> Vec<Out> {
        if self.phase != Phase::Placement {
            return err(from, "not placing ships right now");
        }
        if self.seats[from].fleet.is_some() {
            return err(from, "fleet already locked in");
        }
        let fleet = match Fleet::from_placements(&ships, &self.rules) {
            Ok(f) => f,
            Err(e) => return err(from, e),
        };
        let (zx, zy, zw, zh) = self.rules.zone(from);
        let inside = fleet.ships.iter().all(|s| s.cells().iter().all(|c| c.x >= zx && c.x < zx + zw && c.y >= zy && c.y < zy + zh));
        if !inside {
            return err(from, "deploy inside your own zone");
        }
        let mut out = vec![Out { to: from, msg: ServerMsg::Fleet(views(&fleet)) }];
        self.seats[from].fleet = Some(fleet);
        out.extend(self.to_all(&self.roster()));
        if (0..self.seats.len()).filter(|&i| self.seats[i].present).all(|i| self.seats[i].fleet.is_some()) {
            out.extend(self.start_battle(now));
        }
        out
    }

    fn start_battle(&mut self, now: u64) -> Vec<Out> {
        self.phase = Phase::Battle;
        let present: Vec<usize> = (0..self.seats.len()).filter(|&i| self.seats[i].present).collect();
        self.turn = present[self.rng.range(present.len() as u64) as usize];
        self.deadline = if self.rules.turn_ms > 0 { now + self.rules.start_delay_ms + self.rules.turn_ms } else { 0 };
        let realtime = self.rules.realtime;
        let mut out = vec![];
        for &i in &present {
            if realtime {
                if let Some(f) = self.seats[i].fleet.as_mut() {
                    for s in f.ships.iter_mut() {
                        s.fire_ready = now + self.rules.start_delay_ms;
                        s.move_ready = now + self.rules.start_delay_ms;
                    }
                }
            }
            out.push(Out { to: i, msg: ServerMsg::Phase(Phase::Battle) });
            if let Some(f) = self.seats[i].fleet.as_ref() {
                out.push(Out { to: i, msg: ServerMsg::Fleet(views(f)) });
            }
        }
        out.extend(self.to_all(&self.roster()));
        out.extend(self.allies_out());
        if !realtime {
            out.extend(self.to_all(&ServerMsg::ArenaTurn { who: self.turn as u8, deadline: self.deadline }));
        }
        out
    }

    // -------------------------------------------------------------- battle

    /// Moves play on to the next captain still afloat.
    fn next_turn(&mut self, now: u64) -> Vec<Out> {
        let n = self.seats.len();
        for step in 1..=n {
            let i = (self.turn + step) % n;
            if self.afloat(i) {
                self.turn = i;
                break;
            }
        }
        self.turn_msgs(now)
    }

    /// Announces the captain now on turn, who reloads a step and may ping again.
    fn turn_msgs(&mut self, now: u64) -> Vec<Out> {
        let who = self.turn;
        self.deadline = if self.rules.turn_ms > 0 { now + self.rules.turn_ms } else { 0 };
        let mut out = vec![];
        if let Some(seat) = self.seats.get_mut(who) {
            seat.ping_ready = 0;
            if let Some(f) = seat.fleet.as_mut() {
                if f.ships.iter().any(|s| s.reload > 0) {
                    for s in f.ships.iter_mut() {
                        s.reload = s.reload.saturating_sub(1);
                    }
                    out.push(Out { to: who, msg: ServerMsg::Fleet(views(f)) });
                }
            }
        }
        out.extend(self.to_all(&ServerMsg::ArenaTurn { who: who as u8, deadline: self.deadline }));
        out
    }

    fn can_act(&self, from: usize) -> Result<(), &'static str> {
        if self.phase != Phase::Battle {
            return Err("the battle hasn't started");
        }
        if !self.afloat(from) {
            return Err("you have no ships left");
        }
        if !self.rules.realtime && (self.turn != from || !self.pending.is_empty()) {
            return Err("not your turn");
        }
        Ok(())
    }

    fn ping(&mut self, from: usize, target: Coord, now: u64) -> Vec<Out> {
        if let Err(e) = self.can_act(from) {
            return err(from, e);
        }
        if !target.on(self.rules.board) {
            return err(from, "target is off the board");
        }
        let realtime = self.rules.realtime;
        if self.seats[from].pings == 0 {
            return err(from, "no sonar pings left");
        }
        if realtime && now < self.seats[from].ping_ready {
            return err(from, "sonar is recharging");
        }
        if !realtime && self.seats[from].ping_ready != 0 {
            return err(from, "one ping a turn");
        }
        let radius = self.rules.ping_radius();
        let mut contacts = vec![];
        for j in 0..self.seats.len() {
            if self.seats[j].present && !self.allied(from, j) {
                if let Some(f) = self.seats[j].fleet.as_ref() {
                    contacts.extend(f.sonar(target, radius));
                }
            }
        }
        let cd = self.rules.ping_cooldown_ms;
        let seat = &mut self.seats[from];
        if seat.pings < UNLIMITED {
            seat.pings -= 1;
        }
        seat.ping_ready = if realtime { now + cd } else { 1 };
        let (left, ready_at) = (seat.pings, seat.ping_ready);
        let mut out = vec![Out { to: from, msg: ServerMsg::Ping { by_you: true, center: target, radius, contacts, left, ready_at } }];
        for to in (0..self.seats.len()).filter(|&i| i != from && self.seats[i].present) {
            out.push(Out { to, msg: ServerMsg::Ping { by_you: false, center: target, radius, contacts: vec![], left: 0, ready_at: 0 } });
        }
        out
    }

    fn fire(&mut self, from: usize, ship: u8, target: Coord, now: u64) -> Vec<Out> {
        if let Err(e) = self.can_act(from) {
            return err(from, e);
        }
        if !target.on(self.rules.board) {
            return err(from, "target is off the board");
        }
        let realtime = self.rules.realtime;
        let weapon = {
            let Some(fleet) = self.seats[from].fleet.as_mut() else {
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
        let mut out = vec![];
        for to in (0..self.seats.len()).filter(|&i| self.seats[i].present) {
            out.push(Out {
                to,
                msg: ServerMsg::ArenaShot {
                    shot,
                    by: from as u8,
                    ship: (to == from).then_some(ship),
                    targets: targets.clone(),
                    launched_at: now,
                    impact_at,
                },
            });
        }
        if realtime || self.rules.specials {
            if let Some(f) = self.seats[from].fleet.as_ref() {
                out.push(Out { to: from, msg: ServerMsg::Fleet(views(f)) });
            }
        }
        out
    }

    fn mv(&mut self, from: usize, ship: u8, action: MoveAction, now: u64) -> Vec<Out> {
        if let Err(e) = self.can_act(from) {
            return err(from, e);
        }
        if !self.rules.moving {
            return err(from, "ships can't move in this mode");
        }
        let realtime = self.rules.realtime;
        let move_cd = self.rules.move_cooldown_ms;
        let taken: HashSet<Coord> = (0..self.seats.len())
            .filter(|&j| j != from)
            .filter_map(|j| self.seats[j].fleet.as_ref())
            .flat_map(|f| f.ships.iter().flat_map(|s| s.cells()))
            .collect();
        {
            let Some(fleet) = self.seats[from].fleet.as_mut() else {
                return err(from, "no fleet");
            };
            let Some(s) = fleet.ships.get(ship as usize).copied() else {
                return err(from, "no such ship");
            };
            if realtime && now < s.move_ready {
                return err(from, "engines still cooling");
            }
            let (origin, orient) = match action {
                MoveAction::Shift(d) => {
                    let (dx, dy) = d.delta();
                    (s.origin.offset(dx, dy), s.orient)
                }
                MoveAction::Rotate => (s.origin, s.orient.flip()),
            };
            if Ship::new(s.kind, origin, orient).cells().iter().any(|c| taken.contains(c)) {
                return err(from, "blocked");
            }
            if let Err(e) = fleet.try_move(ship as usize, action) {
                return err(from, e);
            }
            if realtime {
                fleet.ships[ship as usize].move_ready = now + move_cd;
            }
        }
        let mut out: Vec<Out> = (0..self.seats.len()).filter(|&i| i != from && self.seats[i].present).map(|to| Out { to, msg: ServerMsg::OpponentMoved }).collect();
        if let Some(f) = self.seats[from].fleet.as_ref() {
            out.push(Out { to: from, msg: ServerMsg::Fleet(views(f)) });
        }
        out.extend(self.allies_out());
        if !realtime {
            out.extend(self.next_turn(now));
        }
        out
    }

    fn resolve(&mut self, p: Pending, now: u64) -> Vec<Out> {
        let mut cells = vec![];
        let mut sunk = vec![];
        let mut touched: Vec<usize> = vec![];
        let mut credit = 0u16;
        let mut any_hit = false;
        for &c in &p.targets {
            let mut res = ArenaCell { coord: c, hit: false, victim: None };
            for vi in 0..self.seats.len() {
                let Some(fleet) = self.seats[vi].fleet.as_mut() else { continue };
                match fleet.impact(c) {
                    Impact::Miss => continue,
                    Impact::Hit => {}
                    Impact::Sunk(id) => {
                        let r = ShipReveal::of(id as usize, &fleet.ships[id as usize]);
                        sunk.push(ShipReveal { id: wire_id(vi, id as usize), ..r });
                    }
                }
                res.hit = true;
                res.victim = Some(vi as u8);
                if !touched.contains(&vi) {
                    touched.push(vi);
                }
                if !self.allied(p.by, vi) {
                    credit += 1;
                }
                break;
            }
            any_hit |= res.hit;
            cells.push(res);
        }
        self.seats[p.by].hits += credit;
        let mut out = self.to_all(&ServerMsg::ArenaResolved { shot: p.id, by: p.by as u8, cells, sunk });
        for &vi in &touched {
            if self.seats[vi].present {
                if let Some(f) = self.seats[vi].fleet.as_ref() {
                    out.push(Out { to: vi, msg: ServerMsg::Fleet(views(f)) });
                }
            }
        }
        out.extend(self.to_all(&self.roster()));
        out.extend(self.allies_out());
        let over = self.after_change(now);
        if !over.is_empty() {
            out.extend(over);
        } else if !self.rules.realtime {
            if !(self.rules.hit_again && any_hit && self.afloat(p.by)) {
                out.extend(self.next_turn(now));
            } else {
                self.turn = p.by;
                out.extend(self.turn_msgs(now));
            }
        }
        out
    }

    /// After anyone sinks or leaves: has the battle been decided? Empty if it goes on.
    fn after_change(&mut self, _now: u64) -> Vec<Out> {
        let live_teams: HashSet<u8> = match self.phase {
            Phase::Battle => (0..self.seats.len()).filter(|&i| self.afloat(i)).map(|i| self.team_of(i)).collect(),
            Phase::Placement => (0..self.seats.len()).filter(|&i| self.seats[i].present).map(|i| self.team_of(i)).collect(),
            _ => return vec![],
        };
        if live_teams.len() > 1 {
            return vec![];
        }
        let winner = (0..self.seats.len()).find(|&i| self.seats[i].present && live_teams.contains(&self.team_of(i))).unwrap_or(0);
        self.phase = Phase::Over { winner: winner as u8 };
        self.pending.clear();
        let mut out = vec![];
        for i in (0..self.seats.len()).filter(|&i| self.seats[i].present) {
            let mut enemy = vec![];
            for j in (0..self.seats.len()).filter(|&j| j != i && self.seats[j].present && !self.allied(i, j)) {
                if let Some(f) = self.seats[j].fleet.as_ref() {
                    for (k, s) in f.ships.iter().enumerate() {
                        enemy.push(ShipReveal { id: wire_id(j, k), ..ShipReveal::of(k, s) });
                    }
                }
            }
            out.push(Out { to: i, msg: ServerMsg::GameOver { you_won: live_teams.contains(&self.team_of(i)), enemy } });
            out.push(Out { to: i, msg: ServerMsg::Phase(self.phase) });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Orient;
    use crate::rules::Mode;

    fn arena(players: u8, teams: u8, random_place: bool, realtime: bool, board: i8) -> Arena {
        let rules = RuleSet { players, teams, random_place, realtime, board, moving: true, specials: true, ..RuleSet::for_mode(Mode::Arena) };
        Arena::new("ARNA".into(), rules, 11)
    }

    fn has<F: Fn(&ServerMsg) -> bool>(outs: &[Out], to: usize, f: F) -> bool {
        outs.iter().any(|o| o.to == to && f(&o.msg))
    }

    #[test]
    fn fleets_fit_their_zones() {
        for players in 2..=8u8 {
            for board in 8..=16i8 {
                let rules = RuleSet { players, board, ..RuleSet::for_mode(Mode::Arena) }.sanitized();
                let kinds = rules.standard_fleet();
                for slot in 0..players as usize {
                    let mut rng = Rng::new(slot as u64 + 1);
                    let f = Fleet::scatter_in(&mut rng, &kinds, board, rules.zone(slot), &HashSet::new());
                    assert!(f.is_some(), "players {players} board {board} slot {slot} fleet {kinds:?}");
                }
                let cells: usize = kinds.iter().map(|k| k.len() as usize).sum();
                assert!(cells * players as usize * 10 <= (board as usize * board as usize) * 5, "too crowded: {players} on {board}");
            }
        }
    }

    #[test]
    fn eight_players_on_a_shared_sea_never_overlap() {
        let mut a = arena(8, 0, true, false, 16);
        for _ in 0..8 {
            a.add_player(false, 0).unwrap();
        }
        assert!(a.add_player(false, 0).is_err());
        let outs = a.handle(0, ClientMsg::StartGame, 0);
        assert_eq!(a.phase(), Phase::Battle);
        assert!(has(&outs, 7, |m| matches!(m, ServerMsg::ArenaTurn { .. })));
        let mut seen = HashSet::new();
        for seat in &a.seats {
            for s in &seat.fleet.as_ref().unwrap().ships {
                for c in s.cells() {
                    assert!(seen.insert(c), "two ships share {c:?}");
                }
            }
        }
    }

    #[test]
    fn only_the_host_starts_and_a_turn_belongs_to_one_captain() {
        let mut a = arena(4, 0, true, false, 12);
        for _ in 0..3 {
            a.add_player(false, 0).unwrap();
        }
        let no = a.handle(1, ClientMsg::StartGame, 0);
        assert!(has(&no, 1, |m| matches!(m, ServerMsg::Error { .. })));
        a.handle(0, ClientMsg::StartGame, 0);
        let who = a.turn;
        let other = (who + 1) % 3;
        let bad = a.handle(other, ClientMsg::Fire { ship: 0, target: Coord::new(0, 0) }, 10);
        assert!(has(&bad, other, |m| matches!(m, ServerMsg::Error { .. })));
        let shot = a.handle(who, ClientMsg::Fire { ship: 0, target: Coord::new(0, 0) }, 10);
        // everyone sees the bomb, only the shooter knows which ship
        for i in 0..3 {
            assert!(has(&shot, i, |m| matches!(m, ServerMsg::ArenaShot { ship, .. } if ship.is_some() == (i == who))));
        }
        let done = a.tick(10 + a.rules.flight_ms);
        assert!(has(&done, other, |m| matches!(m, ServerMsg::ArenaResolved { .. })));
        assert!(has(&done, other, |m| matches!(m, ServerMsg::ArenaTurn { who: w, .. } if *w as usize != who)));
    }

    #[test]
    fn manual_deployment_stays_in_the_zone() {
        let mut a = arena(2, 0, false, false, 10);
        a.add_player(false, 0).unwrap();
        a.add_player(false, 0).unwrap();
        a.handle(0, ClientMsg::StartGame, 0);
        assert_eq!(a.phase(), Phase::Placement);
        let kinds = a.rules.standard_fleet();
        let (zx, zy, _, _) = a.rules.zone(1);
        let ps = |dx: i8| -> Vec<Placement> {
            kinds.iter().enumerate().map(|(i, k)| Placement { id: i as u8, kind: *k, origin: Coord::new(dx, i as i8), orient: Orient::H }).collect()
        };
        let _ = (zx, zy);
        // slot 1's zone starts at x = 5: putting a fleet at x = 0 must be refused
        let bad = a.handle(1, ClientMsg::PlaceFleet { ships: ps(0) }, 0);
        assert!(has(&bad, 1, |m| matches!(m, ServerMsg::Error { .. })));
        let ok = a.handle(1, ClientMsg::PlaceFleet { ships: ps(zx) }, 0);
        assert!(has(&ok, 1, |m| matches!(m, ServerMsg::Fleet(_))));
        a.handle(0, ClientMsg::PlaceFleet { ships: ps(0) }, 0);
        assert_eq!(a.phase(), Phase::Battle);
    }

    #[test]
    fn teams_need_two_sides_and_share_positions() {
        let mut a = arena(4, 2, true, false, 12);
        for _ in 0..4 {
            a.add_player(false, 0).unwrap();
        }
        // seats alternate teams 0,1,0,1
        let outs = a.handle(0, ClientMsg::StartGame, 0);
        assert!(has(&outs, 0, |m| matches!(m, ServerMsg::Allies(v) if v.len() == a.rules.standard_fleet().len())));
        assert!(!a.allied(0, 1));
        assert!(a.allied(0, 2));
    }

    #[test]
    fn leaving_players_can_end_the_battle() {
        let mut a = arena(3, 0, true, false, 12);
        for _ in 0..3 {
            a.add_player(false, 0).unwrap();
        }
        a.handle(0, ClientMsg::StartGame, 0);
        a.remove_player(1, 5);
        assert_eq!(a.phase(), Phase::Battle);
        let outs = a.remove_player(2, 6);
        assert!(matches!(a.phase(), Phase::Over { winner: 0 }));
        assert!(has(&outs, 0, |m| matches!(m, ServerMsg::GameOver { you_won: true, .. })));
    }

    /// Computer captains alone, every shape of arena: each game has to finish.
    #[test]
    fn bots_finish_arenas() {
        for (seed, players, teams, random_place, realtime, board) in [
            (1u64, 8u8, 0u8, true, false, 16i8),
            (2, 8, 4, true, false, 14),
            (3, 5, 2, false, false, 10),
            (4, 3, 0, true, true, 12),
            (5, 8, 2, false, true, 12),
            (6, 2, 0, false, false, 8),
        ] {
            let rules = RuleSet { players, teams, random_place, realtime, board, moving: realtime, specials: realtime, ..RuleSet::for_mode(Mode::Arena) };
            let mut a = Arena::new("BOTS".into(), rules, seed);
            for _ in 0..players {
                a.add_player(true, 0).unwrap();
            }
            a.handle(0, ClientMsg::StartGame, 0);
            let mut now = 0;
            while !matches!(a.phase(), Phase::Over { .. }) {
                now += 50;
                a.tick(now);
                assert!(now < 60_000_000, "arena seed {seed} never ended (phase {:?})", a.phase());
            }
        }
    }
}
