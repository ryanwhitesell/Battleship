use crate::geom::{Coord, Dir, Orient, BOARD};
use crate::rng::Rng;
use crate::ship::{Ship, ShipKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub id: u8,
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

#[derive(Clone, Debug, Default)]
pub struct Fleet {
    pub ships: Vec<Ship>,
}

impl Fleet {
    pub fn from_placements(ps: &[Placement]) -> Result<Fleet, &'static str> {
        if ps.len() != ShipKind::ALL.len() {
            return Err("place every ship");
        }
        let mut slots: [Option<Ship>; 5] = [None; 5];
        for p in ps {
            let id = p.id as usize;
            if id >= slots.len() || slots[id].is_some() {
                return Err("bad ship id");
            }
            slots[id] = Some(Ship::new(ShipKind::ALL[id], p.origin, p.orient));
        }
        let mut ships = Vec::with_capacity(5);
        for s in slots {
            ships.push(s.ok_or("place every ship")?);
        }
        for (i, s) in ships.iter().enumerate() {
            for c in s.cells() {
                if !c.in_bounds() {
                    return Err("ship off the board");
                }
                for (j, o) in ships.iter().enumerate() {
                    if i != j && o.segment_at(c).is_some() {
                        return Err("ships overlap");
                    }
                }
            }
        }
        Ok(Fleet { ships })
    }

    pub fn random(rng: &mut Rng) -> Fleet {
        let mut ships: Vec<Ship> = Vec::with_capacity(5);
        for kind in ShipKind::ALL {
            loop {
                let orient = if rng.chance(0.5) { Orient::H } else { Orient::V };
                let origin = Coord::new(rng.range(BOARD as u64) as i8, rng.range(BOARD as u64) as i8);
                let probe = Ship::new(kind, origin, orient);
                let ok = probe
                    .cells()
                    .iter()
                    .all(|&c| c.in_bounds() && ships.iter().all(|s| s.segment_at(c).is_none()));
                if ok {
                    ships.push(probe);
                    break;
                }
            }
        }
        Fleet { ships }
    }

    pub fn placements(&self) -> Vec<Placement> {
        self.ships
            .iter()
            .enumerate()
            .map(|(i, s)| Placement { id: i as u8, origin: s.origin, orient: s.orient })
            .collect()
    }

    /// Could ship `id` sit at (origin, orient) without leaving the board or
    /// touching another ship (wrecks included)?
    pub fn can_place(&self, id: usize, origin: Coord, orient: Orient) -> bool {
        let Some(me) = self.ships.get(id) else { return false };
        let probe = Ship::new(me.kind, origin, orient);
        probe.cells().iter().all(|&c| {
            c.in_bounds()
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

    pub fn all_sunk(&self) -> bool {
        !self.ships.is_empty() && self.ships.iter().all(|s| s.is_sunk())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_fleet() -> Fleet {
        // Ship i sits on row 2*i, origin x=0, horizontal.
        let ps: Vec<Placement> = (0..5)
            .map(|i| Placement { id: i, origin: Coord::new(0, 2 * i as i8), orient: Orient::H })
            .collect();
        Fleet::from_placements(&ps).unwrap()
    }

    #[test]
    fn random_fleets_are_always_valid() {
        for seed in 0..500 {
            let mut rng = Rng::new(seed);
            let f = Fleet::random(&mut rng);
            Fleet::from_placements(&f.placements()).expect("valid");
        }
    }

    #[test]
    fn rejects_overlap_and_off_board() {
        let mut ps = line_fleet().placements();
        ps[1].origin = Coord::new(0, 0);
        assert!(Fleet::from_placements(&ps).is_err());
        let mut ps = line_fleet().placements();
        ps[0].origin = Coord::new(8, 0); // carrier len 5 runs off the edge
        assert!(Fleet::from_placements(&ps).is_err());
        assert!(Fleet::from_placements(&ps[..4]).is_err());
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
}
