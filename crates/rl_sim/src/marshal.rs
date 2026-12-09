//! The marshal: the computer's commander of one side on campaign (M8's
//! marshal half).
//!
//! Two brains share the `Marshal` record:
//!
//! - **Grand** (the default) plays to win with the player's information
//!   only. It never reads the enemy's units, purse or orders: what it knows
//!   of the enemy is its side's belief (what its own men have seen and
//!   reported, see `command.rs`), kept as **intel** so a sighting is
//!   remembered for days after headquarters has stopped acting on it.
//!   Town owners and the two capitals are public, as banners on the map are
//!   to the player. Each hour on the march (every two minutes in battle) it
//!   runs the economy (doctrine, building in parallel, raising whatever the
//!   purse allows), sends horse to raid the enemy's towns and find his army,
//!   detaches battalions to take weakly held towns away from the enemy, and
//!   moves the main army: on the enemy's army when it is believed clearly
//!   stronger, on his capital when his army is away, otherwise on the next
//!   town, falling back to concentrate when weaker. In battle it fights as
//!   the M6 marshal did, with every judgement made on belief.
//! - **Classic** is the M6 marshal, unchanged, which read the truth. It is
//!   kept only as the baseline the grand marshal is measured against
//!   (`ridgeline trial`).
//!
//! Marshal orders are checked and executed but not logged (like an
//! officer's), so a replay re-derives them. All marshal state is hashed.

use crate::campaign::{Building, HOUR, Path, STANDOFF_MIN, THREAT_PER_MILLE, Town, raise_cost};
use crate::march::RESOLVE_M;
use crate::{Arm, Command, Contact, Formation, Intent, Morale, Side, Sim, TICKS_PER_SEC};
use rl_core::{ONE, StateHasher, V2, ZERO, fx, fxi};
use rl_rules::{DOCTRINES, doctrine};

/// Which brain runs a marshal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Brain {
    /// The M6 marshal: reads the truth; the measuring baseline.
    Classic,
    /// Plays to win on belief alone.
    Grand,
}

impl Brain {
    pub fn name(self) -> &'static str {
        match self {
            Brain::Classic => "classic",
            Brain::Grand => "grand",
        }
    }
    pub fn parse(s: &str) -> Option<Brain> {
        [Brain::Classic, Brain::Grand].into_iter().find(|b| b.name() == s)
    }
}

/// An enemy unit as the marshal remembers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sighting {
    pub bn: u32,
    pub kind: Arm,
    pub pos: V2,
    pub strength: u32,
    pub seen: u64,
    pub routing: bool,
    /// The sighting before this one (at least a minute older), to tell
    /// whether the unit is coming on.
    pub prev: V2,
    pub prev_seen: u64,
}

/// A task away from the main army.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Foot sent to take a weakly held town.
    Detached { town: u32 },
    /// Horse sent to raid an enemy town (and see what is about).
    Raid { town: u32 },
    /// Foot or guns that have shot away their ammunition, sent back to a
    /// town of ours out of the enemy's reach to refill from the train.
    Refit { town: u32 },
}

impl Role {
    pub fn town(self) -> u32 {
        match self {
            Role::Detached { town } | Role::Raid { town } | Role::Refit { town } => town,
        }
    }
}

/// Intel is forgotten after three days.
pub const INTEL_TICKS: u64 = 72 * HOUR;
/// Intel older than this does not locate the enemy's army.
pub const MASS_TICKS: u64 = 36 * HOUR;
/// The grand marshal thinks this often in battle...
pub const FIGHT_THINK_TICKS: u64 = 2 * 60 * TICKS_PER_SEC as u64;
/// ...and this often on the march.
pub const MARCH_THINK_TICKS: u64 = HOUR;
/// Enemy units within this distance of one another count as one body.
const MASS_M: i64 = 2_500;
/// A believed-stronger army is sought out when ours is this much stronger, %.
const SEEK_PCT: u64 = 140;
const MINUTE: u64 = 60 * TICKS_PER_SEC as u64;

/// Fighting power of `men` of an arm: a gun's crew is worth far more than
/// as many foot, a trooper a little more.
pub fn power(kind: Arm, men: u32) -> u64 {
    match kind {
        Arm::Infantry => men as u64,
        Arm::Cavalry => men as u64 * 6 / 5,
        Arm::Artillery => men as u64 * 6,
    }
}

impl crate::campaign::Marshal {
    pub(crate) fn hash_into(&self, h: &mut StateHasher) {
        h.u64(self.brain as u64 | (self.corps as u64) << 4 | (self.roles.len() as u64) << 8 | (self.intel.len() as u64) << 32);
        h.u64(self.next_think);
        for k in &self.intel {
            h.u64(k.bn as u64 | (k.kind as u64) << 32 | (k.routing as u64) << 40 | (k.strength as u64) << 41);
            h.v2(k.pos);
            h.v2(k.prev);
            h.u64(k.seen);
            h.u64(k.prev_seen);
        }
        for &(bn, r) in &self.roles {
            let tag = match r {
                Role::Detached { .. } => 1u64,
                Role::Raid { .. } => 2,
                Role::Refit { .. } => 3,
            };
            h.u64(bn as u64 | tag << 32 | (r.town() as u64) << 40);
        }
    }
}

/// Power-weighted centre of `(pos, power)`.
fn centre_of(items: &[(V2, u64)]) -> Option<V2> {
    let total: u64 = items.iter().map(|&(_, w)| w.max(1)).sum();
    if items.is_empty() {
        return None;
    }
    let t = fxi(total as i64);
    Some(items.iter().fold(V2::ZERO, |a, &(p, w)| a + p.scale(fxi(w.max(1) as i64) / t)))
}

impl Sim {
    /// One marshal's turn, by its brain.
    pub(crate) fn marshal_think(&mut self, m: usize) {
        match self.campaign.as_ref().expect("campaign").marshals[m].brain {
            Brain::Classic => self.classic_think(m),
            Brain::Grand => self.grand_think(m),
        }
    }

    /// Issue an order as the marshal: checked, not logged (a replay
    /// re-derives it).
    pub(crate) fn order(&mut self, cmd: Command) -> bool {
        // M8: orders beyond earshot of the marshal ride as dispatches.
        let Some(side) = self.owner(cmd) else { return false };
        // The same order already on its way is not written out again: a
        // marshal who re-thinks every two minutes in battle would otherwise
        // bury his units in riders.
        let to = crate::dispatch::destination(&cmd);
        let riding = self.dispatch.riding.iter().any(|d| {
            d.side == side
                && d.cmd == cmd
                || (d.side == side
                    && std::mem::discriminant(&d.cmd) == std::mem::discriminant(&cmd)
                    && to.is_some_and(|t| crate::dispatch::destination(&d.cmd).is_some_and(|p| p.dist(t) < fxi(150)))
                    && crate::dispatch::unit_of(&d.cmd) == crate::dispatch::unit_of(&cmd))
        });
        if riding {
            return true;
        }
        let hq = self.order_hq(side, &cmd);
        self.marshal_order(side, hq, cmd)
    }

    /// Where a marshal's order to a unit rides from. M9: the marshal of the
    /// unit's own corps. M11: only if the army has the corps system;
    /// otherwise every order rides from the army's headquarters.
    pub fn order_hq(&self, side: Side, cmd: &Command) -> V2 {
        let corps_system = self.rules(side).has(rl_rules::Unlock::CorpsSystem);
        let corps_hq = crate::dispatch::unit_of(cmd)
            .filter(|_| corps_system)
            .and_then(|bn| self.corps_officer(side, self.bns[bn as usize].corps))
            .map(|o| self.officers[o as usize].pos);
        corps_hq.unwrap_or_else(|| self.marshal_hq(side))
    }

    /// The classic (M6) marshal's six-hourly decisions: doctrine,
    /// building, raising, and where the army goes. It reads the truth about
    /// the enemy; kept as the baseline the grand marshal is measured against.
    fn classic_think(&mut self, m: usize) {
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let s = side.idx();

        // 1. Doctrine: next on the path, else the cheapest open one.
        let picked = self.armies[s].loadout.picked.clone();
        let next = mar
            .path
            .doctrines()
            .iter()
            .copied()
            .find(|id| !picked.contains(id))
            .or_else(|| self.armies[s].loadout.available().iter().min_by_key(|d| d.cost).map(|d| d.id));
        if let Some(id) = next
            && let Some(ix) = DOCTRINES.iter().position(|d| d.id == id)
            && doctrine(id).is_some()
        {
            self.order(Command::Adopt { side, doctrine: ix as u8 });
        }

        // 2. Build: barracks at home, a depot near the front, an academy.
        let centre = self.army_centre(side);
        let c = self.campaign.as_ref().expect("campaign");
        let busy = c.towns.iter().any(|t| t.works.is_some_and(|(_, w, _)| w == side));
        if !busy {
            let mine: Vec<(usize, &Town)> = c.towns.iter().enumerate().filter(|(_, t)| t.owner == Some(side)).collect();
            let best = mine.iter().min_by_key(|(i, t)| (t.rank, *i)).map(|(i, _)| *i);
            let has = |b: Building| mine.iter().any(|(_, t)| t.has(b));
            let front = centre.and_then(|cp| {
                mine.iter().filter(|(_, t)| !t.has(Building::Depot)).min_by_key(|(_, t)| t.pos.dist(cp)).map(|(i, _)| *i)
            });
            let depot_far = centre.is_some_and(|cp| {
                !mine.iter().any(|(_, t)| t.has(Building::Depot) && t.pos.dist(cp) < fxi(self.armies[s].rules.supply_range_m) * fx(7, 10))
            });
            let want = if !has(Building::Barracks) {
                best.map(|i| (i, Building::Barracks))
            } else if depot_far {
                front.map(|i| (i, Building::Depot))
            } else if !has(Building::Academy) {
                best.map(|i| (i, Building::Academy))
            } else {
                None
            };
            if let Some((t, b)) = want {
                self.order(Command::Build { side, town: t as u32, building: b });
            }
        }

        // 3. Raise: the arm furthest below the path's mix.
        let mut have = [0u32; 3];
        for b in self.bns.iter().filter(|b| b.side == side && b.alive > 0) {
            have[b.kind as usize] += 1;
        }
        let mix = mar.path.mix();
        let kind = [Arm::Infantry, Arm::Cavalry, Arm::Artillery]
            .into_iter()
            .min_by_key(|&k| (have[k as usize] * 1000 / mix[k as usize], k as u8))
            .expect("three arms");
        let c = self.campaign.as_ref().expect("campaign");
        let home = c
            .towns
            .iter()
            .enumerate()
            .filter(|(_, t)| t.owner == Some(side) && (t.has(Building::Barracks) || t.rank == 0))
            .min_by_key(|(i, t)| (!t.has(Building::Barracks), *i))
            .map(|(i, _)| i as u32);
        if let Some(town) = home {
            self.order(Command::Raise { side, town, kind });
        }

        // 4. Operations.
        let Some(centre) = centre else { return };
        // The enemy that matters is the enemy near us, not the centre of his
        // whole army: a patrol 2 km off is not a battle, and a split army is
        // attacked where it actually stands.
        let near_foes: Vec<(V2, u32)> = self
            .bns
            .iter()
            .filter(|b| b.side != side && b.alive > 0 && b.morale != Morale::Routing && b.pos.dist(centre) < fxi(RESOLVE_M))
            .map(|b| (b.pos, b.alive))
            .collect();
        let near_men: u64 = near_foes.iter().map(|&(_, n)| n as u64).sum();
        let own_men: u64 =
            self.bns.iter().filter(|b| b.side == side && b.alive > 0 && b.morale != Morale::Routing).map(|b| b.alive as u64).sum();
        let enemy_near = near_men > 0 && near_men * 1000 >= own_men * THREAT_PER_MILLE;
        let enemy = if enemy_near {
            let n = fxi(near_foes.len() as i64);
            Some(near_foes.iter().fold(V2::ZERO, |a, &(p, _)| a + p.scale(ONE / n)))
        } else {
            self.army_centre(side.foe())
        };
        let o = mar.officer as usize;
        let mine: Vec<u32> =
            self.bns.iter().filter(|b| b.side == side && b.alive > 0 && b.morale != Morale::Routing).map(|b| b.id).collect();
        if enemy_near && self.army_broken(side) {
            // Beaten: fall back on the nearest town of ours away from the
            // enemy, there to rally, refill and drill.
            self.officers[o].intent = None;
            let foe = enemy.unwrap_or(centre);
            let c = self.campaign.as_ref().expect("campaign");
            let refuge = c
                .towns
                .iter()
                .enumerate()
                .filter(|(_, t)| t.owner == Some(side) && t.pos.dist(foe) > centre.dist(foe))
                .min_by_key(|(i, t)| (t.pos.dist(centre), *i))
                .or_else(|| c.towns.iter().enumerate().max_by_key(|(i, t)| (t.pos.dist(foe), *i)))
                .map(|(_, t)| t.pos);
            if let Some(tp) = refuge {
                let facing = (foe - tp).norm();
                let right = V2::local_to_world(facing, ONE, ZERO);
                let all: Vec<u32> = self.bns.iter().filter(|b| b.side == side && b.alive > 0).map(|b| b.id).collect();
                let n = all.len() as i64;
                for (k, id) in all.into_iter().enumerate() {
                    let spot = tp + right.scale(fxi(160) * (fxi(2 * k as i64 - (n - 1)) / fxi(2))) - facing.scale(fxi(300));
                    self.order(Command::RoadMarch { bn: id, to: tp, spot, facing });
                }
            }
            let c = self.campaign.as_mut().expect("campaign");
            c.marshals[m].objective = None;
            c.marshals[m].fighting = false;
            c.marshals[m].standoff = None;
            c.retreats[s] += 1;
            return;
        } else if enemy_near {
            // Battle: the officer fights it; guns come up, horse watches its chance.
            let foe = enemy.unwrap_or(centre);
            let to = (foe - centre).norm();
            // Is the enemy's foot coming on? (Most of it moving our way.)
            let (mut foot, mut coming) = (0, 0);
            for b in self.bns.iter().filter(|b| b.side != side && b.kind == Arm::Infantry && b.alive > 0) {
                foot += 1;
                if b.dest.is_some_and(|d| d.dist(centre) < b.pos.dist(centre)) {
                    coming += 1;
                }
            }
            // A standoff: neither side has come on for a while. The stronger
            // side goes in, whatever its school prefers.
            let since = mar.standoff.unwrap_or(self.tick);
            let stalled = coming * 2 <= foot
                && self.tick.saturating_sub(since) >= STANDOFF_MIN * 60 * crate::TICKS_PER_SEC as u64
                && own_men >= near_men;
            let attack = mar.path.attacks(coming * 2 > foot) || stalled;
            let standoff = if attack || coming * 2 > foot { None } else { Some(since) };
            self.campaign.as_mut().expect("campaign").marshals[m].standoff = standoff;
            let intent = if attack {
                Intent::Attack { objective: foe }
            } else {
                Intent::Hold { at: centre, facing: to, dig: self.rules(side).can_build(rl_rules::WorkKind::Trench) }
            };
            let same = match (self.officers[o].intent, intent) {
                (Some(Intent::Attack { objective: a }), Intent::Attack { objective: b }) => a.dist(b) < fxi(250),
                (Some(Intent::Hold { .. }), Intent::Hold { .. }) => true,
                _ => false,
            };
            if !mar.fighting || !same {
                self.officers[o].intent = Some(intent);
                for k in 0..self.officers[o].sent.len() {
                    self.officers[o].sent[k] = None;
                }
            }
            for id in mine {
                let b = &self.bns[id as usize];
                match b.kind {
                    Arm::Artillery => {
                        let near = self.nearest_foe(id);
                        if let Some(p) = near {
                            let d = p.dist(b.pos);
                            // A battery that stands keeps its ground while it can reach;
                            // one supporting an attack keeps 550 m off.
                            let far = if mar.path == Path::Guns { fxi(950) } else { fxi(700) };
                            if d > far || d < fxi(300) {
                                let spot = p - (p - b.pos).norm().scale(fxi(550));
                                self.order(Command::MoveTo { bn: id, to: spot });
                            } else if b.dest.is_some() {
                                self.order(Command::Halt { bn: id });
                            }
                        }
                    }
                    Arm::Cavalry if b.charge.is_none() => {
                        // M11: the horse path's cavalry rides boldly too.
                        let bold = matches!(mar.path, Path::Shock | Path::Horse);
                        let reach = if bold { fxi(1200) } else { fxi(600) };
                        let pos = b.pos;
                        let prey = self
                            .bns
                            .iter()
                            .filter(|e| e.side != side && e.alive > 0 && !e.aggregated && e.pos.dist(pos) < reach)
                            .filter(|e| e.formation != Formation::Square && (e.kind == Arm::Artillery || e.morale >= Morale::Shaken || bold))
                            .min_by_key(|e| e.pos.dist(pos))
                            .map(|e| e.id);
                        if let Some(t) = prey {
                            self.order(Command::Charge { bn: id, target: t });
                        }
                    }
                    _ => {}
                }
            }
        } else {
            // An attacking marshal at least as strong as the enemy goes for
            // his army; otherwise march on the nearest town not ours (an
            // enemy town counts nearer).
            self.officers[o].intent = None;
            let men = |s: Side| -> u64 { self.bns.iter().filter(|b| b.side == s).map(|b| b.alive as u64).sum() };
            let bold = mar.path.attacks(false) && men(side) * 10 >= men(side.foe()) * 9;
            let c = self.campaign.as_ref().expect("campaign");
            let town = c
                .towns
                .iter()
                .enumerate()
                .filter(|(_, t)| t.owner != Some(side))
                .min_by_key(|(i, t)| {
                    let d = t.pos.dist(centre).to_num::<i64>();
                    let bias = if t.owner.is_some() { 3 } else { 4 } + t.rank as i64;
                    (d * bias, *i)
                })
                .map(|(i, t)| (i as u32, t.pos));
            // Seek the enemy: march on the town nearest his army.
            let hunt = if bold {
                enemy.and_then(|e| c.towns.iter().enumerate().min_by_key(|(i, t)| (t.pos.dist(e), *i)).map(|(i, t)| (i as u32, t.pos)))
            } else {
                None
            };
            // A town of ours under siege or raided comes first: relieve it.
            let relieve = c
                .towns
                .iter()
                .enumerate()
                .filter(|(_, t)| t.owner == Some(side) && (t.raided > 0 || t.siege.is_some_and(|(w, _)| w != side)))
                .min_by_key(|(i, t)| (t.pos.dist(centre), *i))
                .map(|(i, t)| (i as u32, t.pos));
            let Some((ti, tp)) = relieve.or(hunt).or(town) else { return };
            let fresh = mar.objective != Some(ti);
            let facing = enemy.map_or((tp - centre).norm(), |e| (e - tp).norm());
            let right = V2::local_to_world(facing, ONE, ZERO);
            let n = mine.len() as i64;
            for (k, id) in mine.into_iter().enumerate() {
                let b = &self.bns[id as usize];
                let idle = b.road.is_none() && b.dest.is_none();
                if fresh || idle {
                    let off = fxi(160) * (fxi(2 * k as i64 - (n - 1)) / fxi(2));
                    let spot = tp + right.scale(off) - facing.scale(fxi(if b.kind == Arm::Infantry { 0 } else { 250 }));
                    if b.pos.dist(spot) > fxi(60) {
                        self.order(Command::RoadMarch { bn: id, to: tp, spot, facing });
                    }
                }
            }
            let c = self.campaign.as_mut().expect("campaign");
            c.marshals[m].objective = Some(ti);
            c.marshals[m].standoff = None;
        }
        let c = self.campaign.as_mut().expect("campaign");
        c.marshals[m].fighting = enemy_near;
    }

    fn nearest_foe(&self, id: u32) -> Option<V2> {
        let b = &self.bns[id as usize];
        self.bns
            .iter()
            .filter(|o| o.side != b.side && o.alive > 0 && o.morale != Morale::Routing)
            .map(|o| o.pos)
            .min_by_key(|p| p.dist(b.pos))
    }

    // ---------------------------------------------------------------- grand

    fn grand_think(&mut self, m: usize) {
        self.update_intel(m);
        // M9: with several corps a side, the first marshal keeps the purse.
        let c = self.campaign.as_ref().expect("campaign");
        if !c.marshals[..m].iter().any(|o| o.side == c.marshals[m].side) {
            self.grand_economy(m);
        }
        let fighting = self.grand_operations(m);
        let c = self.campaign.as_mut().expect("campaign");
        let think = c.think_ticks.max(1);
        let gap = if fighting { think.min(FIGHT_THINK_TICKS) } else { think.min(MARCH_THINK_TICKS) };
        let mar = &mut c.marshals[m];
        mar.fighting = fighting;
        mar.next_think = self.tick + gap;
    }

    /// Fold the side's belief into the marshal's intel, forget what is
    /// old, and strike off what our own men have since looked for and not
    /// found.
    fn update_intel(&mut self, m: usize) {
        let side = self.campaign.as_ref().expect("campaign").marshals[m].side;
        let tick = self.tick;
        let mut intel = std::mem::take(&mut self.campaign.as_mut().expect("campaign").marshals[m].intel);
        for c in &self.belief[side.idx()] {
            match intel.iter_mut().find(|k| k.bn == c.bn) {
                Some(k) => {
                    if c.seen > k.seen {
                        if c.seen >= k.seen + MINUTE {
                            k.prev = k.pos;
                            k.prev_seen = k.seen;
                        }
                        k.pos = c.pos;
                        k.seen = c.seen;
                        k.strength = c.strength;
                        k.routing = c.routing;
                        k.kind = c.kind;
                    }
                }
                None => intel.push(Sighting {
                    bn: c.bn,
                    kind: c.kind,
                    pos: c.pos,
                    strength: c.strength,
                    seen: c.seen,
                    routing: c.routing,
                    prev: c.pos,
                    prev_seen: c.seen,
                }),
            }
        }
        // Our men standing where the enemy was, and not seeing him for ten
        // minutes in daylight: he has gone.
        let day = (5..21).contains(&(self.time_of_day_s() / 3600 % 24));
        let ours: Vec<V2> = self.bns.iter().filter(|b| b.side == side && b.alive > 0).map(|b| b.pos).collect();
        intel.retain(|k| {
            let fresh = tick.saturating_sub(k.seen) < 10 * MINUTE;
            tick.saturating_sub(k.seen) < INTEL_TICKS && (fresh || !day || !ours.iter().any(|p| p.dist(k.pos) < fxi(500)))
        });
        self.campaign.as_mut().expect("campaign").marshals[m].intel = intel;
    }

    /// The enemy's main body as intel places it: the heaviest group of
    /// units no older than `max_age`. (centre, power).
    fn enemy_mass(&self, m: usize, max_age: u64) -> Option<(V2, u64)> {
        let intel = &self.campaign.as_ref().expect("campaign").marshals[m].intel;
        let live: Vec<&Sighting> = intel.iter().filter(|k| !k.routing && self.tick.saturating_sub(k.seen) < max_age).collect();
        let mut best: Option<(u64, u32, Vec<(V2, u64)>)> = None;
        for k in &live {
            let group: Vec<(V2, u64)> =
                live.iter().filter(|o| o.pos.dist(k.pos) < fxi(MASS_M)).map(|o| (o.pos, power(o.kind, o.strength))).collect();
            let p: u64 = group.iter().map(|g| g.1).sum();
            if best.as_ref().is_none_or(|b| p > b.0 || p == b.0 && k.bn < b.1) {
                best = Some((p, k.bn, group));
            }
        }
        let (p, _, group) = best?;
        Some((centre_of(&group)?, p))
    }

    /// Known enemy power (intel no older than `max_age`) within `r` of `p`.
    fn intel_power_near(&self, m: usize, p: V2, r: i64, max_age: u64) -> u64 {
        self.campaign.as_ref().expect("campaign").marshals[m]
            .intel
            .iter()
            .filter(|k| !k.routing && self.tick.saturating_sub(k.seen) < max_age && k.pos.dist(p) < fxi(r))
            .map(|k| power(k.kind, k.strength))
            .sum()
    }

    /// Our own power: men by arm, weighted by their quality.
    fn own_power(&self, units: &[u32]) -> u64 {
        units
            .iter()
            .map(|&u| {
                let b = &self.bns[u as usize];
                let q = (b.quality * fxi(1000)).to_num::<i64>().max(0) as u64;
                power(b.kind, b.alive) * q / 1000
            })
            .sum()
    }

    fn officer_drop(&mut self, o: usize, bn: u32) {
        let off = &mut self.officers[o];
        if let Some(k) = off.units.iter().position(|&u| u == bn) {
            off.units.remove(k);
            off.sent.remove(k);
            off.works.remove(k);
        }
    }

    fn officer_take(&mut self, o: usize, bn: u32) {
        if self.bns[bn as usize].kind != Arm::Infantry {
            return;
        }
        let off = &mut self.officers[o];
        if !off.units.contains(&bn) {
            off.units.push(bn);
            off.sent.push(None);
            off.works.push(Vec::new());
        }
    }

    /// Doctrine, building and raising.
    fn grand_economy(&mut self, m: usize) {
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let s = side.idx();

        // 1. Doctrine: next on the path; against an enemy strong in horse,
        // squares first; else the cheapest open one.
        let picked = self.armies[s].loadout.picked.clone();
        let horse: u64 = mar.intel.iter().filter(|k| k.kind == Arm::Cavalry).map(|k| k.strength as u64).sum();
        let all: u64 = mar.intel.iter().map(|k| k.strength as u64).sum();
        let open = self.armies[s].loadout.available();
        let square_first = horse * 5 > all && open.iter().any(|d| d.id == "drill_square");
        let next = if square_first {
            Some("drill_square")
        } else {
            mar.path
                .doctrines()
                .iter()
                .copied()
                .find(|id| !picked.contains(id))
                .or_else(|| open.iter().min_by_key(|d| (d.cost, d.id)).map(|d| d.id))
        };
        for _ in 0..3 {
            let Some(id) = next else { break };
            let Some(ix) = DOCTRINES.iter().position(|d| d.id == id) else { break };
            if doctrine(id).is_none() || !self.order(Command::Adopt { side, doctrine: ix as u8 }) {
                break;
            }
        }

        let Some(c) = self.campaign.as_ref() else { return };
        if c.towns.is_empty() {
            return;
        }
        // A town is safe to invest in when no enemy has been seen within
        // 4 km of it for a day.
        let threat_t: Vec<bool> = c.towns.iter().map(|t| self.intel_power_near(m, t.pos, 4_000, 24 * HOUR) > 0).collect();
        let main: Vec<u32> = self.main_units(m);
        let centre = self.centre_of_units(&main).or_else(|| self.corps_centre(side, mar.corps));
        let foe_home = c.homes[side.foe().idx()].map(|h| c.towns[h as usize].pos);

        // 2. Build, in parallel, keeping money back for the next regiment.
        for _ in 0..3 {
            let c = self.campaign.as_ref().expect("campaign");
            let p = c.purse[s];
            let reserve = if p.recruits >= 600 {
                300
            } else if p.recruits >= 400 {
                150
            } else {
                0
            };
            let mine: Vec<(usize, &Town)> =
                c.towns.iter().enumerate().filter(|(_, t)| t.owner == Some(side) && t.works.is_none()).collect();
            let all_mine = c.towns.iter().filter(|t| t.owner == Some(side));
            let academies = all_mine.clone().filter(|t| t.has(Building::Academy) || t.works.is_some_and(|w| w.0 == Building::Academy)).count();
            let towns0 = all_mine.clone().filter(|t| t.rank == 0).count();
            // Rearmost first for what takes days to pay (away from the
            // enemy's capital).
            let rear = |t: &Town| foe_home.map_or(0, |h| -(t.pos.dist(h).to_num::<i64>()));
            let unsupplied = main.iter().any(|&u| !self.bns[u as usize].supplied);
            // Short of recruits, barracks pay (they double a town's); short
            // of money, only an academy (doctrine) is worth taking from the
            // regiments, and only once the army is under way.
            let short_of_men = p.recruits < 600;
            let day = self.tick / (24 * HOUR);
            let barracks = |rank: u8| {
                mine.iter()
                    .filter(|(i, t)| t.rank == rank && !t.has(Building::Barracks) && !threat_t[*i])
                    .min_by_key(|(i, t)| (rear(t), *i))
                    .map(|(i, _)| (*i, Building::Barracks))
            };
            let want: Option<(usize, Building)> = barracks(0)
                .or_else(|| {
                    unsupplied
                        .then(|| {
                            centre.and_then(|cp| {
                                mine.iter()
                                    .filter(|(_, t)| !t.has(Building::Depot))
                                    .min_by_key(|(i, t)| (t.pos.dist(cp), *i))
                                    .map(|(i, _)| (*i, Building::Depot))
                            })
                        })
                        .flatten()
                })
                .or_else(|| if short_of_men { barracks(1) } else { None })
                .or_else(|| {
                    (academies < 1 + towns0 / 3 && (day >= 2 || p.money >= 1500))
                        .then(|| {
                            mine.iter()
                                .filter(|(i, t)| !t.has(Building::Academy) && !threat_t[*i])
                                .min_by_key(|(i, t)| (t.rank, rear(t), *i))
                                .map(|(i, _)| (*i, Building::Academy))
                        })
                        .flatten()
                });
            let Some((t, b)) = want else { break };
            if p.money < b.cost() + reserve || !self.order(Command::Build { side, town: t as u32, building: b }) {
                break;
            }
        }

        // 3. Raise all the purse allows: the arm furthest below the path's
        // mix (but always horse enough to scout and raid), at the town
        // nearest the army that may raise and is not threatened.
        for _ in 0..6 {
            let mut have = [0u32; 3];
            for b in self.bns.iter().filter(|b| b.side == side && b.alive > 0) {
                have[b.kind as usize] += 1;
            }
            let mix = mar.path.mix();
            let mut kind = [Arm::Infantry, Arm::Cavalry, Arm::Artillery]
                .into_iter()
                .min_by_key(|&k| (have[k as usize] * 1000 / mix[k as usize], k as u8))
                .expect("three arms");
            if have[Arm::Cavalry as usize] < 2 {
                kind = Arm::Cavalry;
            }
            let p = self.campaign.as_ref().expect("campaign").purse[s];
            let (r, money, _, _) = raise_cost(kind);
            if p.recruits < r || p.money < money {
                // Short of men but flush with money: guns need few men.
                let (gr, gm, _, _) = raise_cost(Arm::Artillery);
                if p.recruits >= gr && p.money >= gm + 600 && have[2] < have[0] {
                    kind = Arm::Artillery;
                } else {
                    break;
                }
            }
            let c = self.campaign.as_ref().expect("campaign");
            let town = c
                .towns
                .iter()
                .enumerate()
                .filter(|(_, t)| t.owner == Some(side) && (t.has(Building::Barracks) || t.rank == 0))
                .min_by_key(|(i, t)| (threat_t[*i], centre.map_or(0, |cp| t.pos.dist(cp).to_num::<i64>()), *i))
                .map(|(i, _)| i as u32);
            let Some(town) = town else { break };
            if !self.order(Command::Raise { side, town, kind }) {
                break;
            }
        }
    }

    /// Our standing units with no task of their own.
    fn main_units(&self, m: usize) -> Vec<u32> {
        let mar = &self.campaign.as_ref().expect("campaign").marshals[m];
        self.bns
            .iter()
            .filter(|b| Sim::in_corps(b, mar) && b.alive > 0 && b.morale != Morale::Routing && !mar.roles.iter().any(|r| r.0 == b.id))
            .map(|b| b.id)
            .collect()
    }

    fn centre_of_units(&self, units: &[u32]) -> Option<V2> {
        let items: Vec<(V2, u64)> = units.iter().map(|&u| (self.bns[u as usize].pos, self.bns[u as usize].alive as u64)).collect();
        centre_of(&items)
    }

    /// Fresh belief: enemy units headquarters acts on now, not running.
    fn fresh_foes(&self, side: Side) -> Vec<Contact> {
        self.belief[side.idx()].iter().copied().filter(|c| !c.routing).collect()
    }

    /// Where the armies go. Returns whether the main army is in battle.
    fn grand_operations(&mut self, m: usize) -> bool {
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let s = side.idx();
        let o = mar.officer as usize;

        // Tasks end with the unit.
        let roles: Vec<(u32, Role)> = mar
            .roles
            .iter()
            .copied()
            .filter(|&(u, _)| self.bns[u as usize].alive > 0 && self.bns[u as usize].morale != Morale::Routing)
            .collect();
        self.campaign.as_mut().expect("campaign").marshals[m].roles = roles;

        let foes = self.fresh_foes(side);
        self.upkeep_roles(m, &foes);
        self.refit(m);
        let mut main = self.main_units(m);
        if main.is_empty() {
            // Everyone is away: the detachments are the army.
            let all: Vec<(u32, Role)> = std::mem::take(&mut self.campaign.as_mut().expect("campaign").marshals[m].roles);
            for (u, _) in all {
                self.officer_take(o, u);
            }
            main = self.main_units(m);
        }
        let Some(centre) = self.centre_of_units(&main) else { return false };
        let own = self.own_power(&main);
        let near: Vec<Contact> = foes.iter().copied().filter(|c| c.pos.dist(centre) < fxi(RESOLVE_M)).collect();
        let threat: u64 = near.iter().map(|c| power(c.kind, c.strength)).sum();
        // A battle: a real part of his army near, or anything of his close
        // enough to fight now (a remnant is finished off, not ignored).
        let close = near.iter().any(|c| main.iter().any(|&u| self.bns[u as usize].pos.dist(c.pos) < fxi(1_200)));
        let enemy_near = threat > 0 && (threat * 1000 >= own * THREAT_PER_MILLE || close);


        if enemy_near && self.army_broken(side) {
            self.grand_retreat(m, centre, &near, true);
            return false;
        }
        // S2: an army whose will gave out has lost the battle and leaves
        // the field, even with men still standing (counted once).
        if enemy_near && self.left_field(side, HOUR) {
            let fresh = self.tick.saturating_sub(self.will.last().map_or(0, |v| v.ended)) <= FIGHT_THINK_TICKS;
            self.grand_retreat(m, centre, &near, fresh);
            return false;
        }
        if enemy_near {
            // What we have seen of him here lately counts, not only what
            // is in view this minute.
            let threat = threat.max(self.intel_power_near(m, centre, RESOLVE_M, 6 * HOUR));
            self.grand_battle(m, &main, centre, own, &near, threat);
            self.raid(m, enemy_near);
            return true;
        }
        self.officers[o].intent = None;
        self.detach(m, centre);
        self.raid(m, enemy_near);
        self.march_main(m, centre, own);
        let c = self.campaign.as_mut().expect("campaign");
        c.marshals[m].standoff = None;
        let _ = s;
        false
    }

    /// Share of a unit's firepower that still has ammunition, per mille:
    /// men with cartridges for foot, guns with rounds for a battery.
    pub fn ammo_share(&self, u: u32) -> u32 {
        let b = &self.bns[u as usize];
        let (first, men) = (b.first as usize, b.men as usize);
        let (mut up, mut loaded) = (0u32, 0u32);
        match b.kind {
            Arm::Infantry => {
                for k in first..first + men {
                    if self.soldiers.state[k] == crate::SoldierState::Ok {
                        up += 1;
                        loaded += (self.soldiers.ammo[k] > 0) as u32;
                    }
                }
            }
            Arm::Artillery => {
                let per = b.slots.per_company.max(1) as usize;
                for k in (first..first + men).step_by(per) {
                    up += 1;
                    loaded += (self.soldiers.ammo[k] > 0) as u32;
                }
            }
            Arm::Cavalry => return 1000,
        }
        if up == 0 { 1000 } else { loaded * 1000 / up }
    }

    /// Send foot and guns that have shot themselves dry back to refill: to
    /// the nearest town of ours that no enemy has been seen within 7 km of
    /// for a day. At most half the main army's foot goes at once.
    fn refit(&mut self, m: usize) {
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let o = mar.officer as usize;
        let main = self.main_units(m);
        let foot = main.iter().filter(|&&u| self.bns[u as usize].kind == Arm::Infantry).count();
        let mut away = mar.roles.iter().filter(|r| matches!(r.1, Role::Refit { .. }) && self.bns[r.0 as usize].kind == Arm::Infantry).count();
        let c = self.campaign.as_ref().expect("campaign");
        let havens: Vec<(usize, V2)> = c
            .towns
            .iter()
            .enumerate()
            .filter(|(_, t)| t.owner == Some(side) && t.raided == 0 && self.intel_power_near(m, t.pos, 7_000, 24 * HOUR) == 0)
            .map(|(i, t)| (i, t.pos))
            .collect();
        if havens.is_empty() {
            return;
        }
        for u in main {
            let b = &self.bns[u as usize];
            if b.kind == Arm::Cavalry || b.charge.is_some() || self.ammo_share(u) >= 300 {
                continue;
            }
            if b.kind == Arm::Infantry && (away + 1) * 2 > foot + away {
                continue;
            }
            let pos = b.pos;
            let Some(&(ti, tp)) = havens.iter().min_by_key(|(i, p)| (p.dist(pos), *i)) else { continue };
            if b.kind == Arm::Infantry {
                away += 1;
                self.officer_drop(o, u);
            }
            let facing = (pos - tp).norm();
            self.order(Command::RoadMarch { bn: u, to: tp, spot: tp, facing });
            self.campaign.as_mut().expect("campaign").marshals[m].roles.push((u, Role::Refit { town: ti as u32 }));
        }
    }

    /// Release detachments whose town is taken or who are outmatched;
    /// keep the rest marching.
    fn upkeep_roles(&mut self, m: usize, foes: &[Contact]) {
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let o = mar.officer as usize;
        let mut keep = Vec::new();
        for &(u, r) in &mar.roles {
            let b = &self.bns[u as usize];
            let c = self.campaign.as_ref().expect("campaign");
            let t = &c.towns[r.town() as usize];
            let mine = self.own_power(&[u]);
            let danger: u64 =
                foes.iter().filter(|f| f.pos.dist(b.pos) < fxi(1_500) && f.kind != Arm::Artillery).map(|f| power(f.kind, f.strength)).sum();
            let done = match r {
                Role::Refit { .. } => t.owner != Some(side) || self.ammo_share(u) >= 800,
                Role::Detached { .. } => t.owner == Some(side),
                // A raid is done once the town is cut off; horse never
                // takes on formed foot.
                Role::Raid { .. } => t.owner != Some(side.foe()) || t.raided > 0,
            };
            let beaten = match r {
                Role::Refit { .. } => false,
                Role::Detached { .. } => danger * 10 > mine * 8,
                Role::Raid { .. } => foes.iter().any(|f| f.kind != Arm::Cavalry && f.pos.dist(b.pos) < fxi(700)) || danger > mine,
            };
            if done || beaten {
                self.officer_take(o, u);
                continue;
            }
            let idle = b.road.is_none() && b.dest.is_none();
            let (tp, pos) = (t.pos, b.pos);
            if idle && pos.dist(tp) > fxi(500) {
                let facing = (tp - pos).norm();
                self.order(Command::RoadMarch { bn: u, to: tp, spot: tp, facing });
            }
            keep.push((u, r));
        }
        self.campaign.as_mut().expect("campaign").marshals[m].roles = keep;
    }

    /// Is a town a fair mark for a small force: no enemy known within 3 km
    /// in the last day, and not where his army was last seen?
    fn unwatched(&self, m: usize, p: V2) -> bool {
        self.intel_power_near(m, p, 3_000, 24 * HOUR) == 0
    }

    /// Send single battalions to take weakly held towns, while the enemy's
    /// army is not close.
    fn detach(&mut self, m: usize, centre: V2) {
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let o = mar.officer as usize;
        let mass = self.enemy_mass(m, MASS_TICKS);
        if mass.is_some_and(|(p, _)| p.dist(centre) < fxi(6_000)) {
            return;
        }
        let main = self.main_units(m);
        let foot: Vec<u32> = main.iter().copied().filter(|&u| self.bns[u as usize].kind == Arm::Infantry).collect();
        let away = mar.roles.iter().filter(|r| matches!(r.1, Role::Detached { .. })).count();
        let budget = ((foot.len() + away) / 3).saturating_sub(away);
        if budget == 0 || foot.len() < 3 {
            return;
        }
        let c = self.campaign.as_ref().expect("campaign");
        let taken: Vec<u32> = mar.roles.iter().map(|r| r.1.town()).chain(mar.objective).collect();
        let mut marks: Vec<(i64, usize)> = c
            .towns
            .iter()
            .enumerate()
            .filter(|(i, t)| t.owner != Some(side) && !taken.contains(&(*i as u32)) && self.unwatched(m, t.pos))
            .map(|(i, t)| {
                let value = 3 - t.rank.min(2) as i64;
                let enemy = if t.owner.is_some() { 2 } else { 3 };
                (t.pos.dist(centre).to_num::<i64>() * enemy / value, i)
            })
            .collect();
        marks.sort();
        let mut free = foot.clone();
        let mut sent = 0;
        for (_, ti) in marks {
            if sent == budget {
                break;
            }
            let c = self.campaign.as_ref().expect("campaign");
            let t = &c.towns[ti];
            let (tp, garrison) = (t.pos, t.max_garrison());
            // Fresh enough and strong enough to take it with men to spare.
            let pick = free
                .iter()
                .copied()
                .filter(|&u| {
                    let b = &self.bns[u as usize];
                    b.alive * 10 >= garrison * 15 && b.alive >= 300
                })
                .min_by_key(|&u| (self.bns[u as usize].pos.dist(tp), u));
            let Some(u) = pick else { continue };
            free.retain(|&f| f != u);
            self.officer_drop(o, u);
            let facing = (tp - self.bns[u as usize].pos).norm();
            self.order(Command::RoadMarch { bn: u, to: tp, spot: tp, facing });
            self.campaign.as_mut().expect("campaign").marshals[m].roles.push((u, Role::Detached { town: ti as u32 }));
            sent += 1;
        }
    }

    /// Horse: all but one regiment (kept for the battle) ride to raid the
    /// enemy's towns, which cuts off their yield and supply, and shows
    /// what is about. In battle the horse stays.
    fn raid(&mut self, m: usize, fighting: bool) {
        if fighting {
            return;
        }
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let main = self.main_units(m);
        let horse: Vec<u32> = main.iter().copied().filter(|&u| self.bns[u as usize].kind == Arm::Cavalry).collect();
        let raiding = mar.roles.iter().filter(|r| matches!(r.1, Role::Raid { .. })).count();
        let total = horse.len() + raiding;
        let want = if total >= 2 { total - 1 } else { total };
        if raiding >= want {
            return;
        }
        let mut free = horse;
        let c = self.campaign.as_ref().expect("campaign");
        let taken: Vec<u32> = mar.roles.iter().filter(|r| matches!(r.1, Role::Raid { .. })).map(|r| r.1.town()).collect();
        let marks: Vec<(usize, V2)> = c
            .towns
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                t.owner == Some(side.foe())
                    && t.raided == 0
                    && !taken.contains(&(*i as u32))
                    && self.campaign.as_ref().expect("campaign").marshals[m]
                        .intel
                        .iter()
                        .all(|k| k.routing || k.kind == Arm::Cavalry || self.tick.saturating_sub(k.seen) > 12 * HOUR || k.pos.dist(t.pos) > fxi(1_500))
            })
            .map(|(i, t)| (i, t.pos))
            .collect();
        let mut n = raiding;
        for (ti, tp) in marks {
            if n >= want {
                break;
            }
            let Some(u) = free.iter().copied().min_by_key(|&u| (self.bns[u as usize].pos.dist(tp), u)) else { break };
            free.retain(|&f| f != u);
            let facing = (tp - self.bns[u as usize].pos).norm();
            self.order(Command::RoadMarch { bn: u, to: tp, spot: tp, facing });
            self.campaign.as_mut().expect("campaign").marshals[m].roles.push((u, Role::Raid { town: ti as u32 }));
            n += 1;
        }
    }

    /// Choose where the main army goes and send it.
    fn march_main(&mut self, m: usize, centre: V2, own: u64) {
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let c = self.campaign.as_ref().expect("campaign");
        let mass = self.enemy_mass(m, MASS_TICKS);
        // Believed enemy power, with a margin for what we have not seen.
        let ratio = mass.map(|(_, p)| own * 100 / (p * 11 / 10).max(1));
        let strong = ratio.is_none_or(|r| r >= SEEK_PCT);
        let taken: Vec<u32> = mar.roles.iter().filter(|r| matches!(r.1, Role::Detached { .. })).map(|r| r.1.town()).collect();
        let foe_home = c.homes[side.foe().idx()].filter(|&h| c.towns[h as usize].owner == Some(side.foe()));

        // A town of ours under siege comes first, if we can beat the besiegers.
        let relieve = c
            .towns
            .iter()
            .enumerate()
            .filter(|(_, t)| t.owner == Some(side) && t.siege.is_some_and(|(w, _)| w != side))
            .filter(|(_, t)| self.intel_power_near(m, t.pos, 1_500, 6 * HOUR) * SEEK_PCT < own * 100)
            .min_by_key(|(i, t)| (t.pos.dist(centre), *i))
            .map(|(i, t)| (i as u32, t.pos));
        // Seek battle: his army, where last seen, when we are clearly stronger.
        let battle = match (mass, ratio) {
            (Some((p, _)), Some(r)) if r >= SEEK_PCT => {
                // Come up to a kilometre short of him and deploy; with
                // odds of two to one, march straight at him.
                let short = if r >= 200 { p } else { p - (p - centre).norm().scale(fxi(1_000)) };
                c.towns.iter().enumerate().min_by_key(|(i, t)| (t.pos.dist(p), *i)).map(|(i, _)| (i as u32, short))
            }
            _ => None,
        };
        // Go for the throat: his capital, when his army is known to be
        // elsewhere (or gone).
        let throat = foe_home.and_then(|h| {
            let hp = c.towns[h as usize].pos;
            let away = match mass {
                Some((p, _)) => p.dist(hp) > fxi(5_000),
                None => self.intel_power_near(m, hp, 3_000, MASS_TICKS) == 0 && !mar.intel.is_empty(),
            };
            (away && (strong || self.intel_power_near(m, hp, 3_000, MASS_TICKS) == 0)).then_some((h, hp))
        });
        // Otherwise the next town: enemy towns count nearer, larger ones
        // too; when weaker, keep clear of his army.
        let town = c
            .towns
            .iter()
            .enumerate()
            .filter(|(i, t)| t.owner != Some(side) && !taken.contains(&(*i as u32)))
            .filter(|(_, t)| strong || mass.is_none_or(|(p, _)| t.pos.dist(p) > fxi(4_000)))
            .min_by_key(|(i, t)| {
                let d = t.pos.dist(centre).to_num::<i64>();
                let bias = if t.owner.is_some() { 3 } else { 4 } + t.rank as i64;
                (d * bias, *i)
            })
            .map(|(i, t)| (i as u32, t.pos));
        // Nothing safe to take: stand and grow at our town nearest his army
        // but out of his reach (6 km), where recruits drill and pouches are
        // refilled.
        let stand = match mass {
            Some((p, _)) if !strong => c
                .towns
                .iter()
                .enumerate()
                .filter(|(_, t)| t.owner == Some(side))
                .min_by_key(|(i, t)| (t.pos.dist(p) < fxi(2 * RESOLVE_M + 500), t.pos.dist(p), *i))
                .map(|(i, t)| (i as u32, t.pos)),
            _ => None,
        };
        // His army standing at his capital, and ours clearly stronger:
        // march on the capital itself; the battle comes there.
        let siege = foe_home.and_then(|h| {
            let hp = c.towns[h as usize].pos;
            // Or what is left of his army about the capital is plainly
            // beaten by ours, close by, wherever the rest of him is.
            let beaten = hp.dist(centre) < fxi(8_000) && self.intel_power_near(m, hp, 3_000, 12 * HOUR) * SEEK_PCT < own * 100;
            match (mass, strong) {
                (Some((p, _)), true) if p.dist(hp) < fxi(2_500) => Some((h, hp)),
                _ if beaten => Some((h, hp)),
                _ => None,
            }
        });
        let goal = relieve.or(siege).or(battle).or(throat).or(town).or(stand).or_else(|| {
            // No towns at all (a single battle): go at him.
            mass.filter(|_| strong).map(|(p, _)| (u32::MAX, p))
        });
        let Some((ti, tp)) = goal else { return };
        let fresh = mar.objective != Some(ti) || ti == u32::MAX;
        let facing = mass.map_or((tp - centre).norm(), |(p, _)| (p - tp).norm());
        let facing = if facing == V2::ZERO { V2::from_int(0, 1) } else { facing };
        let main = self.main_units(m);
        let spots = self.camp_spots(&main, tp, facing);
        for (id, spot) in main.into_iter().zip(spots) {
            let b = &self.bns[id as usize];
            let idle = b.road.is_none() && b.dest.is_none();
            if (fresh || idle) && b.pos.dist(spot) > fxi(60) {
                self.order(Command::RoadMarch { bn: id, to: tp, spot, facing });
            }
        }
        let c = self.campaign.as_mut().expect("campaign");
        c.marshals[m].objective = (ti != u32::MAX).then_some(ti);
    }

    /// Beaten: fall back on the nearest town of ours away from the enemy.
    /// Where each unit of an army stands around `at`, facing `facing`:
    /// foot in lines of eight, 250 m apart; guns in front of the first
    /// line; horse on the wings.
    fn camp_spots(&self, units: &[u32], at: V2, facing: V2) -> Vec<V2> {
        let right = V2::local_to_world(facing, ONE, ZERO);
        let foot: Vec<u32> = units.iter().copied().filter(|&u| self.bns[u as usize].kind == Arm::Infantry).collect();
        let per_row = 8i64;
        let rows = (foot.len() as i64 + per_row - 1) / per_row;
        let (mut guns, mut horse) = (0i64, 0i64);
        units
            .iter()
            .map(|&u| match self.bns[u as usize].kind {
                Arm::Infantry => {
                    let k = foot.iter().position(|&f| f == u).unwrap_or(0) as i64;
                    let (row, col) = (k / per_row, k % per_row);
                    let in_row = if row + 1 < rows { per_row } else { foot.len() as i64 - row * per_row };
                    at + right.scale(fxi(160) * (fxi(2 * col - (in_row - 1)) / fxi(2))) - facing.scale(fxi(250 * row))
                }
                Arm::Artillery => {
                    let s = if guns % 2 == 0 { ONE } else { -ONE };
                    let p = at + right.scale(fxi(120 + 160 * (guns / 2)) * s) + facing.scale(fxi(60));
                    guns += 1;
                    p
                }
                Arm::Cavalry => {
                    let s = if horse % 2 == 0 { ONE } else { -ONE };
                    let p = at + right.scale(fxi(780 + 200 * (horse / 2)) * s) - facing.scale(fxi(150));
                    horse += 1;
                    p
                }
            })
            .collect()
    }

    /// `beaten`: the army broke (a lost battle); else it chose to go.
    fn grand_retreat(&mut self, m: usize, centre: V2, near: &[Contact], beaten: bool) {
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let o = mar.officer as usize;
        self.officers[o].intent = None;
        let items: Vec<(V2, u64)> = near.iter().map(|c| (c.pos, power(c.kind, c.strength))).collect();
        let foe = centre_of(&items).unwrap_or(centre);
        let c = self.campaign.as_ref().expect("campaign");
        let refuge = c
            .towns
            .iter()
            .enumerate()
            .filter(|(_, t)| t.owner == Some(side) && t.pos.dist(foe) > centre.dist(foe))
            .min_by_key(|(i, t)| (t.pos.dist(centre), *i))
            .or_else(|| c.towns.iter().enumerate().max_by_key(|(i, t)| (t.pos.dist(foe), *i)))
            .map(|(_, t)| t.pos)
            .or_else(|| {
                // No towns: back off a kilometre and a half.
                let away = (centre - foe).norm();
                (away != V2::ZERO).then(|| centre + away.scale(fxi(1_500)))
            });
        if let Some(tp) = refuge {
            let facing = (foe - tp).norm();
            let right = V2::local_to_world(facing, ONE, ZERO);
            let all: Vec<u32> = self.main_units(m);
            let n = all.len() as i64;
            for (k, id) in all.into_iter().enumerate() {
                let spot = tp + right.scale(fxi(160) * (fxi(2 * k as i64 - (n - 1)) / fxi(2))) - facing.scale(fxi(300));
                self.order(Command::RoadMarch { bn: id, to: tp, spot, facing });
            }
        }
        let c = self.campaign.as_mut().expect("campaign");
        c.marshals[m].objective = None;
        c.marshals[m].standoff = None;
        if beaten {
            c.retreats[side.idx()] += 1;
        }
    }

    /// Fight the battle the officer is in: attack or hold, guns up, horse
    /// at whatever is shaken or unprotected. Every judgement on belief.
    fn grand_battle(&mut self, m: usize, main: &[u32], centre: V2, own: u64, near: &[Contact], threat: u64) {
        let mar = self.campaign.as_ref().expect("campaign").marshals[m].clone();
        let side = mar.side;
        let o = mar.officer as usize;
        let items: Vec<(V2, u64)> = near.iter().map(|c| (c.pos, power(c.kind, c.strength))).collect();
        let foe = centre_of(&items).unwrap_or(centre);
        let to = (foe - centre).norm();
        // Is his foot coming on? Most of it closer than when seen before.
        let (mut foot, mut coming) = (0, 0);
        for c in near.iter().filter(|c| c.kind == Arm::Infantry) {
            foot += 1;
            if let Some(k) = mar.intel.iter().find(|k| k.bn == c.bn)
                && self.tick.saturating_sub(k.prev_seen) < 10 * MINUTE
                && k.pos.dist(centre) + fxi(20) < k.prev.dist(centre)
            {
                coming += 1;
            }
        }
        let ratio = own * 100 / threat.max(1);
        let since = mar.standoff.unwrap_or(self.tick);
        let stalled = coming * 2 <= foot && self.tick.saturating_sub(since) >= STANDOFF_MIN * MINUTE && own >= threat;
        // Our foot nearly out of cartridges: the bayonet, or nothing.
        let (mut up, mut dry) = (0u64, 0u64);
        for &id in main.iter().filter(|&&id| self.bns[id as usize].kind == Arm::Infantry) {
            let b = &self.bns[id as usize];
            for k in b.first as usize..(b.first + b.men) as usize {
                if self.soldiers.state[k] == crate::SoldierState::Ok {
                    up += 1;
                    dry += (self.soldiers.ammo[k] == 0) as u64;
                }
            }
        }
        let spent = up > 0 && dry * 10 >= up * 6;
        let on_campaign = !self.campaign.as_ref().expect("campaign").towns.is_empty();
        let guns = main.iter().any(|&id| self.bns[id as usize].kind == Arm::Artillery);
        let held = self.tick.saturating_sub(since);
        let attack = if on_campaign {
            // On campaign a battle is chosen, not stumbled into. Against an
            // enemy who stands, the guns work first for half an hour, then
            // the foot goes in, but only with the odds; a weaker army
            // refuses battle and falls back to grow. One who comes on is
            // received standing, unless the odds are long.
            if coming * 2 > foot {
                ratio >= 200 || mar.path == Path::Shock && ratio >= 130
            } else {
                // Once the assault is going in, it goes on while the odds hold.
                let assaulting = matches!(self.officers[o].intent, Some(Intent::Attack { .. })) && mar.fighting;
                let prepared = !guns || held >= 30 * MINUTE;
                (prepared && ratio >= 120) || assaulting && ratio >= 100 || held >= 3 * STANDOFF_MIN * MINUTE && ratio >= 100 || spent && ratio >= 80
            }
        } else {
            (mar.path.attacks(coming * 2 > foot) && ratio >= 60) || stalled || ratio >= 150 || spent && ratio >= 80
        };
        if on_campaign && !attack && coming * 2 <= foot && ratio < 85 {
            // Too weak to attack and not attacked: break off.
            self.grand_retreat(m, centre, near, false);
            return;
        }
        let standoff = if attack || coming * 2 > foot { None } else { Some(since) };
        self.campaign.as_mut().expect("campaign").marshals[m].standoff = standoff;
        // Attack what stands between us and the town we came for (his
        // capital, say), else the nearest part of his line; never the
        // middle of his army, nor a handful of stragglers while formed
        // bodies stand.
        let c = self.campaign.as_ref().expect("campaign");
        let goal = mar.objective.and_then(|t| c.towns.get(t as usize)).filter(|t| t.owner != Some(side)).map(|t| t.pos);
        let bodies: Vec<&Contact> = {
            let formed: Vec<&Contact> = near.iter().filter(|c| c.strength >= 100).collect();
            if formed.is_empty() { near.iter().collect() } else { formed }
        };
        let at_goal: Vec<(V2, u64)> = goal
            .map(|g| bodies.iter().filter(|e| e.pos.dist(g) < fxi(1_000)).map(|e| (e.pos, power(e.kind, e.strength))).collect())
            .unwrap_or_default();
        // The nearest of them and those standing with it: the centre of
        // two bodies a kilometre apart is empty ground.
        let at_goal: Vec<(V2, u64)> = at_goal
            .iter()
            .min_by_key(|(p, _)| p.dist(centre))
            .map(|&(first, _)| at_goal.iter().copied().filter(|(p, _)| p.dist(first) < fxi(600)).collect())
            .unwrap_or_default();
        let objective = centre_of(&at_goal).unwrap_or_else(|| {
            bodies
                .iter()
                .filter(|c| c.kind == Arm::Infantry)
                .min_by_key(|c| (c.pos.dist(centre), c.bn))
                .map_or(foe, |c| {
                    let close: Vec<(V2, u64)> =
                        near.iter().filter(|e| e.pos.dist(c.pos) < fxi(600)).map(|e| (e.pos, power(e.kind, e.strength))).collect();
                    centre_of(&close).unwrap_or(c.pos)
                })
        });
        // Stand out of musket shot while the guns work.
        let at = if on_campaign && objective.dist(centre) < fxi(600) { objective - to.scale(fxi(700)) } else { centre };
        let intent = if attack {
            Intent::Attack { objective }
        } else {
            Intent::Hold { at, facing: to, dig: self.rules(side).can_build(rl_rules::WorkKind::Trench) }
        };
        let same = match (self.officers[o].intent, intent) {
            (Some(Intent::Attack { objective: a }), Intent::Attack { objective: b }) => a.dist(b) < fxi(250),
            (Some(Intent::Hold { .. }), Intent::Hold { .. }) => true,
            _ => false,
        };
        if !mar.fighting || !same {
            self.officers[o].intent = Some(intent);
            for k in 0..self.officers[o].sent.len() {
                self.officers[o].sent[k] = None;
            }
        }
        for &id in main {
            let b = &self.bns[id as usize];
            let pos = b.pos;
            match b.kind {
                Arm::Artillery => {
                    let nearest = near.iter().filter(|c| c.kind != Arm::Cavalry).map(|c| c.pos).min_by_key(|p| p.dist(pos));
                    if let Some(p) = nearest {
                        let d = p.dist(pos);
                        // A battery that stands keeps its ground while it can
                        // reach; one supporting an attack keeps 550 m off.
                        let far = if mar.path == Path::Guns { fxi(950) } else { fxi(700) };
                        if d > far || d < fxi(300) {
                            let spot = p - (p - pos).norm().scale(fxi(550));
                            self.order(Command::MoveTo { bn: id, to: spot });
                        } else if b.dest.is_some() {
                            self.order(Command::Halt { bn: id });
                        }
                    }
                }
                Arm::Cavalry if b.charge.is_none() => {
                    let reach = if matches!(mar.path, Path::Shock | Path::Horse) { fxi(1200) } else { fxi(700) };
                    let prey = near
                        .iter()
                        .filter(|e| e.pos.dist(pos) < reach && e.formation != Formation::Square)
                        .filter(|e| {
                            e.kind == Arm::Artillery
                                || e.shaken
                                || e.strength < 100
                                || matches!(mar.path, Path::Shock | Path::Horse) && e.kind != Arm::Cavalry
                                || e.kind == Arm::Cavalry && e.strength * 10 < self.bns[id as usize].alive * 8
                        })
                        .min_by_key(|e| (!e.shaken, e.pos.dist(pos), e.bn))
                        .map(|e| e.bn);
                    if let Some(t) = prey {
                        self.order(Command::Charge { bn: id, target: t });
                    } else if b.dest.is_none() && pos.dist(centre) > fxi(900) {
                        // Come back to the army's flank.
                        let right = V2::local_to_world(to, ONE, ZERO);
                        let side_k = if (id % 2) == 0 { ONE } else { -ONE };
                        let spot = centre + right.scale(fxi(700) * side_k) - to.scale(fxi(200));
                        self.order(Command::MoveTo { bn: id, to: spot });
                    }
                }
                Arm::Infantry => {
                    // Foot the officer does not command (raised since, or
                    // back from a detachment) is taken under his orders.
                    self.officer_take(o, id);
                }
                _ => {}
            }
            // Units far from the field (new regiments, men back from a
            // refit) march to it.
            let b = &self.bns[id as usize];
            if b.pos.dist(centre) > fxi(RESOLVE_M) && b.road.is_none() && b.dest.is_none() {
                let spot = centre - to.scale(fxi(400));
                self.order(Command::RoadMarch { bn: id, to: spot, spot, facing: to });
            }
        }
    }
}
