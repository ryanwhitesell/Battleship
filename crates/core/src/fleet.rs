use crate::geom::{Coord, Dir, Orient, BOARD};
use crate::rng::Rng;
use crate::rules::{RuleSet, MAX_SHIPS};
use crate::ship::{Ship, ShipKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub id: u8,
    pub kind: ShipKind,
    pub origin: Coord,
    pub orient: Orient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MoveAction {
    Shift(Dir),
    Rotate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Impact {
    Miss,
    Hit,
    /// Hit that finished off ship `id`.
    Sunk(u8),
}

#[derive(Clone, Debug)]
pub struct Fleet {
    pub ships: Vec<Ship>,
    /// Width and height of the board this fleet sails on.
    pub board: i8,
}

impl Default for Fleet {
    fn default() -> Self {
        Fleet { ships: vec![], board: BOARD }
    }
}

impl Fleet {
    /// Builds a fleet from a client's placements, checking its make-up and layout. Ship ids
    /// are the positions 0..n.
    pub fn from_placements(ps: &[Placement], rules: &RuleSet) -> Result<Fleet, &'static str> {
        if ps.len() > MAX_SHIPS {
            return Err("too many ships");
        }
        let mut slots: Vec<Option<Ship>> = vec![None; ps.len()];
        for p in ps {
            let id = p.id as usize;
            if id >= slots.len() || slots[id].is_some() {
                return Err("bad ship id");
            }
            slots[id] = Some(Ship::new(p.kind, p.origin, p.orient));
        }
        let mut ships = Vec::with_capacity(slots.len());
        for s in slots {
            ships.push(s.ok_or("place every ship")?);
        }
        let kinds: Vec<ShipKind> = ships.iter().map(|s| s.kind).collect();
        rules.check_fleet(&kinds)?;
        for (i, s) in ships.iter().enumerate() {
            for c in s.cells() {
                if !c.on(rules.board) {
                    return Err("ship off the board");
                }
                for (j, o) in ships.iter().enumerate() {
                    if i != j && o.segment_at(c).is_some() {
                        return Err("ships overlap");
                    }
                }
            }
        }
        Ok(Fleet { ships, board: rules.board })
    }

    /// A random make-up that is legal under `rules`.
    pub fn random_kinds(rng: &mut Rng, rules: &RuleSet) -> Vec<ShipKind> {
        if rules.budget == 0 {
            return rules.standard_fleet();
        }
        let mut kinds: Vec<ShipKind> = vec![];
        loop {
            let spent: u16 = kinds.iter().map(|k| k.cost()).sum();
            let cells: usize = kinds.iter().map(|k| k.len() as usize).sum();
            let options: Vec<ShipKind> = ShipKind::CATALOG
                .iter()
                .copied()
                .filter(|k| rules.allows(*k))
                .filter(|k| spent + k.cost() <= rules.budget && cells + k.len() as usize <= rules.cell_limit())
                // no more than two of any one class, so random fleets stay varied
                .filter(|k| kinds.iter().filter(|x| *x == k).count() < 2)
                .collect();
            if options.is_empty() || kinds.len() >= MAX_SHIPS {
                break;
            }
            kinds.push(options[rng.range(options.len() as u64) as usize]);
        }
        kinds.sort_by_key(|k| std::cmp::Reverse(k.cost()));
        kinds
    }

    /// Scatters `kinds` over a board without overlaps.
    pub fn scatter(rng: &mut Rng, kinds: &[ShipKind], board: i8) -> Fleet {
        'again: loop {
            let mut ships: Vec<Ship> = Vec::with_capacity(kinds.len());
            for &kind in kinds {
                let mut placed = false;
                for _ in 0..400 {
                    let orient = if rng.chance(0.5) { Orient::H } else { Orient::V };
                    let origin = Coord::new(rng.range(board as u64) as i8, rng.range(board as u64) as i8);
                    let probe = Ship::new(kind, origin, orient);
                    if probe.cells().iter().all(|&c| c.on(board) && ships.iter().all(|s| s.segment_at(c).is_none())) {
                        ships.push(probe);
                        placed = true;
                        break;
                    }
                }
                if !placed {
                    continue 'again;
                }
            }
            return Fleet { ships, board };
        }
    }

    /// Scatters `kinds` inside `zone` (x, y, w, h) without touching `taken`. Falls back to
    /// stacking ships in rows, which always works for the zones arenas hand out.
    pub fn scatter_in(rng: &mut Rng, kinds: &[ShipKind], board: i8, zone: (i8, i8, i8, i8), taken: &std::collections::HashSet<Coord>) -> Option<Fleet> {
        let inside = |c: Coord| c.on(board) && c.x >= zone.0 && c.x < zone.0 + zone.2 && c.y >= zone.1 && c.y < zone.1 + zone.3;
        for _ in 0..80 {
            let mut ships: Vec<Ship> = Vec::with_capacity(kinds.len());
            for &kind in kinds {
                let mut placed = false;
                for _ in 0..200 {
                    let orient = if rng.chance(0.5) { Orient::H } else { Orient::V };
                    let origin = Coord::new(zone.0 + rng.range(zone.2 as u64) as i8, zone.1 + rng.range(zone.3 as u64) as i8);
                    let probe = Ship::new(kind, origin, orient);
                    if probe.cells().iter().all(|&c| inside(c) && !taken.contains(&c) && ships.iter().all(|s| s.segment_at(c).is_none())) {
                        ships.push(probe);
                        placed = true;
                        break;
                    }
                }
                if !placed {
                    break;
                }
            }
            if ships.len() == kinds.len() {
                return Some(Fleet { ships, board });
            }
        }
        // rows, left to right, top to bottom
        let mut ships: Vec<Ship> = Vec::with_capacity(kinds.len());
        let (mut x, mut y) = (zone.0, zone.1);
        for &kind in kinds {
            if x + kind.len() as i8 > zone.0 + zone.2 {
                x = zone.0;
                y += 1;
            }
            let probe = Ship::new(kind, Coord::new(x, y), Orient::H);
            if !probe.cells().iter().all(|&c| inside(c) && !taken.contains(&c)) {
                return None;
            }
            x += kind.len() as i8;
            ships.push(probe);
        }
        Some(Fleet { ships, board })
    }

    pub fn random(rng: &mut Rng, rules: &RuleSet) -> Fleet {
        let kinds = Fleet::random_kinds(rng, rules);
        Fleet::scatter(rng, &kinds, rules.board)
    }

    pub fn placements(&self) -> Vec<Placement> {
        self.ships
            .iter()
            .enumerate()
            .map(|(i, s)| Placement { id: i as u8, kind: s.kind, origin: s.origin, orient: s.orient })
            .collect()
    }

    /// Could ship `id` sit at (origin, orient) without leaving the board or
    /// touching another ship (wrecks included)?
    pub fn can_place(&self, id: usize, origin: Coord, orient: Orient) -> bool {
        let Some(me) = self.ships.get(id) else { return false };
        let probe = Ship::new(me.kind, origin, orient);
        probe.cells().iter().all(|&c| {
            c.on(self.board)
                && self
                    .ships
                    .iter()
                    .enumerate()
                    .all(|(j, s)| j == id || s.segment_at(c).is_none())
        })
    }

    pub fn try_move(&mut self, id: usize, action: MoveAction) -> Result<(), &'static str> {
        let s = *self.ships.get(id).ok_or("no such ship")?;
        if s.is_sunk() {
            return Err("that ship is sunk");
        }
        let (origin, orient) = match action {
            MoveAction::Shift(d) => {
                let (dx, dy) = d.delta();
                (s.origin.offset(dx, dy), s.orient)
            }
            MoveAction::Rotate => (s.origin, s.orient.flip()),
        };
        if !self.can_place(id, origin, orient) {
            return Err("blocked");
        }
        let ship = &mut self.ships[id];
        ship.origin = origin;
        ship.orient = orient;
        Ok(())
    }

    /// Resolve a bomb landing on `c` against the fleet as it stands *now*.
    pub fn impact(&mut self, c: Coord) -> Impact {
        for (id, s) in self.ships.iter_mut().enumerate() {
            if let Some(seg) = s.segment_at(c) {
                if s.is_sunk() {
                    return Impact::Hit; // pounding a wreck
                }
                s.damage |= 1 << seg;
                return if s.is_sunk() { Impact::Sunk(id as u8) } else { Impact::Hit };
            }
        }
        Impact::Miss
    }

    /// Squares within `radius` of `center` that hold part of a ship still afloat.
    pub fn sonar(&self, center: Coord, radius: i8) -> Vec<Coord> {
        let mut found = vec![];
        for s in self.ships.iter().filter(|s| !s.is_sunk()) {
            for c in s.cells() {
                if (c.x - center.x).abs() <= radius && (c.y - center.y).abs() <= radius {
                    found.push(c);
                }
            }
        }
        found
    }

    pub fn all_sunk(&self) -> bool {
        !self.ships.is_empty() && self.ships.iter().all(|s| s.is_sunk())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::Mode;

    fn classic() -> RuleSet {
        RuleSet::for_mode(Mode::Classic)
    }

    fn line_fleet() -> Fleet {
        // Ship i sits on row 2*i, origin x=0, horizontal.
        let ps: Vec<Placement> = (0..5)
            .map(|i| Placement { id: i, kind: ShipKind::CLASSIC[i as usize], origin: Coord::new(0, 2 * i as i8), orient: Orient::H })
            .collect();
        Fleet::from_placements(&ps, &classic()).unwrap()
    }

    fn custom(board: i8, budget: u16) -> RuleSet {
        RuleSet { board, budget, ..RuleSet::for_mode(Mode::Custom) }.sanitized()
    }

    #[test]
    fn random_fleets_are_always_valid() {
        for seed in 0..300 {
            let mut rng = Rng::new(seed);
            for rules in [classic(), RuleSet::for_mode(Mode::Kids), custom(8, 90), custom(12, 0), custom(16, 45), custom(16, 0)] {
                let f = Fleet::random(&mut rng, &rules);
                Fleet::from_placements(&f.placements(), &rules).expect("valid");
            }
        }
    }

    #[test]
    fn rejects_overlap_and_off_board() {
        let mut ps = line_fleet().placements();
        ps[1].origin = Coord::new(0, 0);
        assert!(Fleet::from_placements(&ps, &classic()).is_err());
        let mut ps = line_fleet().placements();
        ps[0].origin = Coord::new(8, 0); // carrier len 5 runs off the edge
        assert!(Fleet::from_placements(&ps, &classic()).is_err());
        assert!(Fleet::from_placements(&ps[..4], &classic()).is_err());
    }

    #[test]
    fn classic_cannot_be_altered_and_budgets_are_enforced() {
        let bent = RuleSet { board: 16, moving: true, pings: 50, ..classic() }.sanitized();
        assert_eq!(bent, classic());
        let rules = custom(10, 12);
        assert!(rules.check_fleet(&[ShipKind::Carrier, ShipKind::Destroyer]).is_ok());
        assert!(rules.check_fleet(&[ShipKind::Carrier, ShipKind::Battleship]).is_err());
        assert!(custom(8, 90).check_fleet(&[ShipKind::Dreadnought; 4]).is_err()); // 24 squares on a 19-square limit
    }

    #[test]
    fn small_craft_sizes() {
        assert_eq!(ShipKind::Patrol.len(), 2);
        assert_eq!(ShipKind::Tug.len(), 1);
        assert!(RuleSet::for_mode(Mode::Kids).standard_fleet().contains(&ShipKind::Tug));
    }

    #[test]
    fn sonar_sees_only_what_is_still_afloat_nearby() {
        let mut f = line_fleet();
        assert_eq!(f.sonar(Coord::new(0, 9), 1).len(), 2);
        f.impact(Coord::new(0, 8));
        f.impact(Coord::new(1, 8));
        assert!(f.sonar(Coord::new(0, 9), 1).is_empty());
    }

    #[test]
    fn destroyer_sinks_after_two_hits() {
        let mut f = line_fleet();
        assert_eq!(f.impact(Coord::new(0, 8)), Impact::Hit);
        assert_eq!(f.impact(Coord::new(1, 8)), Impact::Sunk(4));
        assert_eq!(f.impact(Coord::new(5, 9)), Impact::Miss);
        assert!(!f.all_sunk());
    }

    #[test]
    fn damage_travels_with_a_moved_ship() {
        let mut f = line_fleet();
        f.impact(Coord::new(0, 8));
        f.try_move(4, MoveAction::Shift(Dir::Down)).unwrap();
        // old cell is open water now, the wound moved to the new row
        assert_eq!(f.impact(Coord::new(0, 8)), Impact::Miss);
        assert_eq!(f.impact(Coord::new(1, 9)), Impact::Sunk(4));
    }

    #[test]
    fn moves_are_blocked_by_edges_and_ships() {
        let mut f = line_fleet();
        assert!(f.try_move(0, MoveAction::Shift(Dir::Up)).is_err());
        assert!(f.try_move(0, MoveAction::Shift(Dir::Left)).is_err());
        // Carrier at row 0, rotating vertical would hit ships on rows 2,4...
        assert!(f.try_move(0, MoveAction::Rotate).is_err());
        assert!(f.try_move(0, MoveAction::Shift(Dir::Right)).is_ok());
    }

    #[test]
    fn switched_off_ship_types_stay_out_of_every_fleet() {
        let without = |mode, off: &[ShipKind]| {
            let mut r = RuleSet::for_mode(mode);
            for k in off {
                r.ships &= !(1 << *k as u8);
            }
            r.sanitized()
        };
        let off = [ShipKind::Carrier, ShipKind::Tug];
        for mode in [Mode::Classic, Mode::Kids, Mode::Tactics, Mode::Chaos, Mode::Custom, Mode::Arena] {
            let r = without(mode, &off);
            let fleet = r.standard_fleet();
            assert!(!fleet.is_empty() && fleet.iter().all(|k| !off.contains(k)), "{mode:?} {fleet:?}");
        }
        // a preset left with none of its usual ships still gets something that fits
        let r = without(Mode::Kids, &[ShipKind::Battleship, ShipKind::Cruiser, ShipKind::Patrol, ShipKind::Tug]);
        assert!(!r.standard_fleet().is_empty() && r.standard_fleet().iter().all(|k| r.allows(*k)));
        // points games refuse a switched-off type and never build one at random
        let mut custom = without(Mode::Custom, &off);
        custom.budget = 40;
        assert!(custom.check_fleet(&[ShipKind::Carrier]).is_err());
        let mut rng = crate::rng::Rng::new(7);
        for _ in 0..50 {
            assert!(Fleet::random_kinds(&mut rng, &custom).iter().all(|k| !off.contains(k)));
        }
        // nothing switched on means everything is
        let mut none = RuleSet::for_mode(Mode::Classic);
        none.ships = 0;
        assert_eq!(none.sanitized(), RuleSet::for_mode(Mode::Classic));
    }

    #[test]
    fn any_single_ship_type_can_still_be_deployed() {
        let mut rng = crate::rng::Rng::new(11);
        for only in ShipKind::CATALOG {
            for mode in [Mode::Classic, Mode::Kids, Mode::Tactics, Mode::Chaos, Mode::Custom, Mode::Arena] {
                let mut r = RuleSet::for_mode(mode);
                r.ships = 1 << only as u8;
                let r = r.sanitized();
                let fleet = r.standard_fleet();
                assert!(!fleet.is_empty(), "{mode:?} {only:?}");
                if mode == Mode::Arena {
                    for slot in 0..r.players as usize {
                        let zone = r.zone(slot);
                        let placed = Fleet::scatter_in(&mut rng, &fleet, r.board, zone, &Default::default());
                        assert!(placed.is_some(), "{mode:?} {only:?} zone {zone:?}");
                    }
                } else {
                    assert_eq!(Fleet::scatter(&mut rng, &fleet, r.board).ships.len(), fleet.len());
                }
            }
        }
    }
}
