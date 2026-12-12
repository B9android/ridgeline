//! The march: columns on roads, and the sim's level of detail.
//!
//! Far from the enemy a battalion is an **aggregate**: its men are not
//! stepped one by one. On a road it is a length of road with a head and a
//! tail. Columns take road space: a head cannot advance into road another
//! column holds, so columns queue behind each other and jam at crossroads.
//! When the head reaches the end of its road the column files off, which
//! takes as long as the column takes to pass, then walks to its spot and
//! forms line.
//!
//! Whether a unit is aggregated depends only on sim state (distance to the
//! nearest enemy), never on the camera, so replays stay deterministic. Men
//! are **resolved** within 3 km of an enemy and folded back beyond 5 km.

use crate::roads::Route;
use crate::{Arm, Formation, Morale, Sim, SoldierState, TICKS_PER_SEC};
use rl_core::{Fx, V2, ZERO, fx, fxi};
use std::collections::BTreeMap;

/// Men are resolved within this distance of an enemy...
pub const RESOLVE_M: i64 = 3_000;
/// ...and folded back into an aggregate beyond this one.
pub const AGGREGATE_M: i64 = 5_000;
/// Average road pace including the customary halts: about 3.2 km/h.
pub fn road_pace() -> Fx {
    fx(9, 10)
}
/// Clear road a head keeps to the column in front.
const GAP_M: i64 = 20;
/// M9: a column blocked this long looks for another road round the jam.
pub const REROUTE_AFTER_S: i64 = 600;
/// ...taking a detour of at most half as far again.
const DETOUR_MAX_PCT: i64 = 150;

/// A column on the road.
#[derive(Clone, Debug)]
pub struct RoadMarch {
    pub route: Route,
    /// Distance of the head along the route. Past the end: filing off.
    pub head: Fx,
    pub length: Fx,
    /// Where to stand once off the road, and which way to face.
    pub spot: V2,
    pub facing: V2,
    /// M9: ticks the head has stood blocked without a break.
    pub blocked: u64,
}

impl RoadMarch {
    pub fn tail(&self) -> Fx {
        self.head - self.length
    }
}

/// Road space a unit takes in column of route, with the gap behind it.
pub fn column_length(kind: Arm, men: u32, guns: u32) -> Fx {
    match kind {
        // Three files, a pace and a bit per rank.
        Arm::Infantry => fxi(men as i64 / 3) * fx(12, 10) + fxi(60),
        // Twos, a horse length and more per rank.
        Arm::Cavalry => fxi(men as i64 / 2) * fxi(3) + fxi(60),
        // Gun, limber, caissons and teams.
        Arm::Artillery => fxi(guns as i64 * 60) + fxi(60),
    }
}

impl Sim {
    /// Distance from battalion `i` to the nearest standing enemy unit.
    pub fn nearest_enemy(&self, i: usize) -> Fx {
        let b = &self.bns[i];
        self.bns
            .iter()
            .filter(|o| o.side != b.side && o.alive > 0)
            .map(|o| o.pos.dist(b.pos))
            .min()
            .unwrap_or(Fx::MAX)
    }

    /// Start a road march (see `Command::RoadMarch`).
    pub(crate) fn begin_road_march(&mut self, bn: u32, to: V2, spot: V2, facing: V2) {
        let i = bn as usize;
        let route = self.roads.route(self.bns[i].pos, to);
        let far = !self.enemy_near(i, fxi(RESOLVE_M));
        let b = &mut self.bns[i];
        b.task = None;
        b.charge = None;
        b.arrive = Some(facing.norm());
        match route {
            Some(route) if self.lod && far && route.path.len() >= 2 => {
                b.aggregated = true;
                b.formation = Formation::Column;
                b.changing = None;
                b.dest = None;
                let length = column_length(b.kind, b.alive, b.slots.companies);
                let (p, d) = route.at(ZERO);
                b.pos = p;
                b.facing = d;
                b.road = Some(Box::new(RoadMarch { route, head: ZERO, length, spot, facing: facing.norm(), blocked: 0 }));
            }
            // Near the enemy (or with no road) men go straight across country.
            _ => {
                b.road = None;
                b.dest = Some(spot);
            }
        }
    }

    /// Fold battalion `i`'s men into an aggregate.
    fn aggregate(&mut self, i: usize) {
        self.bns[i].aggregated = true;
    }

    /// Put battalion `i`'s men back on the ground: along the road behind the
    /// head if it is in column on a road, else in their places.
    pub(crate) fn resolve(&mut self, i: usize) {
        let b = &mut self.bns[i];
        b.aggregated = false;
        let (first, men) = (b.first as usize, b.men as usize);
        if let Some(r) = b.road.take() {
            b.formation = Formation::Column;
            b.dest = Some(r.spot);
            let alive = (first..first + men).filter(|&k| self.soldiers.state[k] == SoldierState::Ok).count().max(1);
            let ranks = fxi(alive.div_ceil(3) as i64);
            let spacing = ((r.length - fxi(60)) / ranks).max(fx(8, 10));
            let mut n = 0i64;
            for k in first..first + men {
                if self.soldiers.state[k] != SoldierState::Ok {
                    continue;
                }
                let (p, d) = r.route.at(r.head.min(r.route.length()) - spacing * fxi(n / 3));
                self.soldiers.pos[k] = p + d.perp().scale(fx(8, 10) * fxi(n % 3 - 1));
                self.soldiers.facing[k] = d;
                n += 1;
            }
        } else {
            for k in first..first + men {
                if self.soldiers.state[k] != SoldierState::Ok {
                    continue;
                }
                let (r, f) = b.slots.slot(b.formation, self.soldiers.slot[k]);
                self.soldiers.pos[k] = b.pos + V2::local_to_world(b.facing, r, f);
                self.soldiers.facing[k] = b.facing;
            }
        }
    }

    /// Is any standing enemy unit within `r` of battalion `i`?
    pub fn enemy_near(&self, i: usize, r: Fx) -> bool {
        let b = &self.bns[i];
        self.bns
            .iter()
            .any(|o| o.side != b.side && o.alive > 0 && o.pos.within(b.pos, r))
    }

    /// Level of detail, from sim state only.
    fn lod_step(&mut self) {
        for i in 0..self.bns.len() {
            if self.bns[i].alive == 0 {
                continue;
            }
            let b = &self.bns[i];
            if b.aggregated && self.enemy_near(i, fxi(RESOLVE_M)) {
                self.resolve(i);
            } else if !b.aggregated
                && !self.enemy_near(i, fxi(AGGREGATE_M))
                && b.morale != Morale::Routing
                && b.charge.is_none()
                && b.changing.is_none()
                && b.task.is_none()
            {
                self.aggregate(i);
            }
        }
    }

    /// Move the columns on the roads. Runs before battalion movement.
    pub(crate) fn march_step(&mut self) {
        if self.lod && self.tick.is_multiple_of(TICKS_PER_SEC as u64) {
            self.lod_step();
        }
        // M9: a quiet minute marches in six ten-second bites, so columns in
        // a queue see the road ahead clear as the one in front moves on.
        let bites = if self.op_k > 1 { 6 } else { 1 };
        let step = road_pace() * self.dtk() / fxi(bites);
        // Each bite is a share of the step's ticks: a column blocked for one
        // bite has stood still for ten seconds, not the whole minute.
        let ticks = self.op_k as u64 / bites as u64;
        for _ in 0..bites {
            self.road_step(step, ticks);
        }
        if self.tick.is_multiple_of(TICKS_PER_SEC as u64 * 60) {
            self.reroute_jammed();
        }
    }

    /// M9: a column that has stood blocked for ten minutes takes another
    /// road round the jam if there is one not much longer; the road it has
    /// already marched stays its own.
    fn reroute_jammed(&mut self) {
        let limit = (REROUTE_AFTER_S * TICKS_PER_SEC) as u64;
        if !self.bns.iter().any(|b| b.road.as_ref().is_some_and(|r| r.blocked >= limit)) {
            return;
        }
        // A few searches a minute at most: a great jam is worked out over
        // some minutes, in battalion order.
        let mut searches = 0;
        for i in 0..self.bns.len() {
            let id = self.bns[i].id;
            let Some(r) = self.bns[i].road.as_ref() else { continue };
            if r.blocked < limit || r.head >= r.route.length() {
                continue;
            }
            if searches == 3 {
                break;
            }
            searches += 1;
            // Road other columns hold now, from where they stand.
            let mut avoid: BTreeMap<u32, i64> = BTreeMap::new();
            for o in self.bns.iter().filter(|o| o.id != id) {
                let Some(or) = &o.road else { continue };
                let (lo, hi) = (or.tail(), or.head.min(or.route.length()));
                for (j, &node) in or.route.nodes.iter().enumerate() {
                    if or.route.cum[j] >= lo && or.route.cum[j] <= hi {
                        avoid.insert(node, 5_000);
                    }
                }
            }
            // The last node the head has passed: the detour starts there.
            let j = r.route.cum.iter().rposition(|&c| c <= r.head).unwrap_or(0);
            let (from, to) = (r.route.nodes[j], *r.route.nodes.last().expect("a route has nodes"));
            let left = r.route.length() - r.route.cum[j];
            let Some(detour) = self.roads.route_nodes(from, to, &avoid) else { continue };
            let same = detour.nodes[..] == r.route.nodes[j..];
            if same || detour.length() * fxi(100) > left * fxi(DETOUR_MAX_PCT) {
                // No way round: wait, and look again in ten minutes.
                self.bns[i].road.as_mut().expect("on the road").blocked = 0;
                continue;
            }
            let r = self.bns[i].road.as_mut().expect("on the road");
            let mut nodes = r.route.nodes[..=j].to_vec();
            nodes.extend_from_slice(&detour.nodes[1..]);
            let mut path = r.route.path[..=j].to_vec();
            path.extend_from_slice(&detour.path[1..]);
            let mut cum = r.route.cum[..=j].to_vec();
            for w in path[j..].windows(2) {
                cum.push(*cum.last().expect("cum") + w[0].dist(w[1]));
            }
            r.route = Route { nodes, path, cum };
            r.blocked = 0;
            self.rerouted += 1;
        }
    }

    fn road_step(&mut self, step: Fx, ticks: u64) {
        // Who holds which bit of road (a road node), from where columns stand.
        let mut claims: BTreeMap<u32, u32> = BTreeMap::new();
        for b in &self.bns {
            let Some(r) = &b.road else { continue };
            let (lo, hi) = (r.tail(), r.head.min(r.route.length()));
            // M9: only the nodes between tail and head (cum is sorted).
            let (a, z) = (
                r.route.cum.partition_point(|&c| c < lo),
                r.route.cum.partition_point(|&c| c <= hi),
            );
            for &node in &r.route.nodes[a..z.max(a)] {
                claims.entry(node).or_insert(b.id);
            }
        }
        for i in 0..self.bns.len() {
            let id = self.bns[i].id;
            // M9: forced marches, bare feet and gun teams set the pace.
            let step = if self.logistics.enabled { step * self.march_k(i) } else { step };
            let Some(r) = self.bns[i].road.as_mut() else { continue };
            let end = r.route.length();
            if r.head < end {
                let want = (r.head + step).min(end);
                let look = want + fxi(GAP_M);
                // The first bit of road ahead that another column holds.
                let from = r.route.cum.partition_point(|&c| c < r.head);
                let block = r.route.nodes[from..]
                    .iter()
                    .zip(&r.route.cum[from..])
                    .take_while(|&(_, &c)| c <= look)
                    .find(|&(node, _)| claims.get(node).is_some_and(|&o| o != id))
                    .map(|(_, &c)| c);
                // M9: in a quiet minute close up to the column ahead rather
                // than lose the whole minute.
                let want = match block {
                    None => Some(want),
                    Some(c) if self.op_k > 1 && c - fxi(GAP_M) > r.head => Some(c - fxi(GAP_M)),
                    Some(_) => None,
                };
                if want.is_none() {
                    r.blocked += ticks;
                } else {
                    r.blocked = 0;
                }
                if let Some(want) = want {
                    r.head = want;
                    let (a, z) = (
                        r.route.cum.partition_point(|&c| c < r.tail()),
                        r.route.cum.partition_point(|&c| c <= want),
                    );
                    for &node in &r.route.nodes[a..z.max(a)] {
                        claims.entry(node).or_insert(id);
                    }
                }
            } else {
                // Filing off: the head has left the road; the rest follow.
                r.head += step;
            }
            let (p, d) = r.route.at(r.head.min(end));
            let done = r.tail() >= end;
            let spot = r.spot;
            let b = &mut self.bns[i];
            b.pos = p;
            b.facing = d;
            if done {
                b.road = None;
                b.dest = Some(spot);
            }
        }
    }

    /// Ends of a column on the road (tail, head), for drawing.
    pub fn column_ends(&self, bn: usize) -> Option<(V2, V2)> {
        let r = self.bns[bn].road.as_ref()?;
        let end = r.route.length();
        let head = r.route.at(r.head.min(end)).0;
        let tail = r.route.at(r.tail().min(end)).0;
        Some((tail, head))
    }

    /// Road still to march, metres (None if not on a road).
    pub fn road_left(&self, bn: usize) -> Option<Fx> {
        let r = self.bns[bn].road.as_ref()?;
        Some((r.route.length() - r.head).max(ZERO))
    }

    /// Done marching: off the road, at its spot, formed (or never marched).
    pub fn deployed(&self, bn: usize) -> bool {
        let b = &self.bns[bn];
        b.road.is_none() && b.dest.is_none() && b.arrive.is_none() && b.changing.is_none()
    }
}
