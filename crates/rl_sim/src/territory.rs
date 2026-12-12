//! Territory: who holds each town, why a town is or is not falling, and
//! who holds each province of the island.
//!
//! A town changes hands by siege (see `Sim::ownership_step`). This module
//! reads the same evidence the siege does, the men near the town, and
//! names the state in words the player can act on: "besieged, 2 of 4
//! hours", "too few to take it: 280 men against a garrison of 400",
//! "contested: their foot is within 800 m".
//!
//! Provinces are the political regions of the island (`rl_world::regions`),
//! each the country round a chartered town, its seat. A side holds a
//! province when it holds the seat and at least half of the province's
//! towns; a held province adds to its holder's coin and doctrine.

use crate::campaign::{Campaign, HOLD_M, Town};
use crate::{Arm, Morale, Side, Sim};
use rl_core::fxi;
use rl_world::RegionKind;

/// Men near a town, per side: (formed foot and guns, horse).
pub type Near = [(u32, u32); 2];

/// What is happening at a town this hour, as the siege rules see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TownState {
    /// Nobody about: the garrison mends.
    Quiet,
    /// The holder's own men are in the town.
    Holding,
    /// Both sides have troops near: the fight decides it, the siege waits.
    Contested,
    /// Formed foot stronger than the garrison invest it: hours held of the
    /// hours it takes.
    Siege { by: Side, hours: u32, of: u32 },
    /// Foot near the town, but no more than the garrison: it holds out.
    TooFew { by: Side, men: u32, garrison: u32 },
    /// Horse alone cannot take a town, only raid it.
    HorseOnly { by: Side },
}

impl TownState {
    /// The state in a line for a tooltip.
    pub fn describe(self, side_name: impl Fn(Side) -> &'static str) -> String {
        match self {
            TownState::Quiet => "Quiet".into(),
            TownState::Holding => "Its holder's troops are in the town".into(),
            TownState::Contested => "Contested: both sides have troops within 800 m".into(),
            TownState::Siege { by, hours, of } => format!("Besieged by the {}: {hours} of {of} h", side_name(by)),
            TownState::TooFew { by, men, garrison } => {
                format!("The {} have too few to take it: {men} foot and guns against a garrison of {garrison}", side_name(by))
            }
            TownState::HorseOnly { by } => format!("The {} horse can raid it but not take it: bring foot or guns", side_name(by)),
        }
    }
}

/// A province: the country round a seat, and the towns in it.
#[derive(Clone, Debug)]
pub struct Province {
    pub name: String,
    /// The seat, an index into `Campaign::towns`.
    pub seat: u32,
    /// Every town in the province (the seat included).
    pub towns: Vec<u32>,
    /// Centroid, metres.
    pub centre: (i32, i32),
    pub owner: Option<Side>,
}

/// Money a held province adds to each of its towns' yield, per cent.
pub const PROVINCE_MONEY_PCT: u32 = 25;
/// Doctrine merit (tenths of a point) a held province adds each day.
pub const PROVINCE_MERIT: u32 = 2;

impl Province {
    /// Who holds the province, by its towns' holders: the side that holds
    /// the seat and at least half the towns. Otherwise nobody.
    pub fn holder(&self, towns: &[Town]) -> Option<Side> {
        let seat = towns.get(self.seat as usize)?.owner?;
        let held = self.towns.iter().filter(|&&t| towns[t as usize].owner == Some(seat)).count();
        (held * 2 >= self.towns.len()).then_some(seat)
    }

    /// Towns the side still needs, beyond what it holds, to hold the
    /// province (the seat first).
    pub fn wanting(&self, towns: &[Town], side: Side) -> (bool, usize) {
        let seat = towns[self.seat as usize].owner == Some(side);
        let held = self.towns.iter().filter(|&&t| towns[t as usize].owner == Some(side)).count();
        let need = self.towns.len().div_ceil(2);
        (!seat, need.saturating_sub(held))
    }
}

/// The provinces of the island, with the campaign's towns sorted into
/// them. A town's index matches `World::settlements` (as the campaign
/// builds them), so the seat of each political region is a town.
pub fn provinces(world: &rl_world::World, towns: &[Town]) -> Vec<Province> {
    let political: Vec<&rl_world::Region> = world.regions.iter().filter(|r| r.kind == RegionKind::Political).collect();
    let mut out: Vec<Province> = Vec::new();
    for r in &political {
        let Some(seat) = r.seat.map(u32::from) else { continue };
        if towns.get(seat as usize).is_none_or(|t| t.name != world.settlements[seat as usize].name) {
            continue;
        }
        out.push(Province { name: r.name.clone(), seat, towns: Vec::new(), centre: (r.cx, r.cy), owner: None });
    }
    for (i, t) in towns.iter().enumerate() {
        let (x, y) = (t.pos.x.to_num::<i64>(), t.pos.y.to_num::<i64>());
        let Some(r) = world.region_at(x, y, RegionKind::Political) else { continue };
        // The seat's own province wins, whatever the grid says at its door.
        let k = out.iter().position(|p| p.seat as usize == i).or_else(|| out.iter().position(|p| r.seat.map(u32::from) == Some(p.seat)));
        if let Some(k) = k {
            out[k].towns.push(i as u32);
        }
    }
    for p in &mut out {
        if !p.towns.contains(&p.seat) {
            p.towns.insert(0, p.seat);
        }
        p.owner = p.holder(towns);
    }
    out
}

impl Campaign {
    /// The province a town lies in.
    pub fn province_of(&self, town: u32) -> Option<usize> {
        self.provinces.iter().position(|p| p.towns.contains(&town))
    }

    /// Provinces a side holds.
    pub fn provinces_held(&self, side: Side) -> usize {
        self.provinces.iter().filter(|p| p.owner == Some(side)).count()
    }

    /// Re-read who holds each province; log the ones that change hands.
    pub(crate) fn provinces_step(&mut self, tick: u64) {
        for (k, p) in self.provinces.iter_mut().enumerate() {
            let now = p.holder(&self.towns);
            if now != p.owner {
                p.owner = now;
                self.province_events.push((tick, k as u32, now));
            }
        }
    }
}

impl Sim {
    /// Men near a town, per side: (formed foot and guns, horse). Routing
    /// men do not count.
    pub fn near_town(&self, t: &Town) -> Near {
        let mut near = [(0u32, 0u32); 2];
        for b in &self.bns {
            if b.alive > 0 && b.morale != Morale::Routing && b.pos.dist(t.pos) < fxi(HOLD_M) {
                let n = &mut near[b.side.idx()];
                if b.kind == Arm::Cavalry {
                    n.1 += b.alive;
                } else {
                    n.0 += b.alive;
                }
            }
        }
        near
    }

    /// What is happening at a campaign town now (see [`TownState`]).
    pub fn town_state(&self, town: u32) -> Option<TownState> {
        let t = self.campaign.as_ref()?.towns.get(town as usize)?;
        Some(town_state(t, self.near_town(t)))
    }
}

/// Which side, if any, contests a town alone. A side is present with any
/// formed men near; but a few enemy horse do not stop a siege by foot: the
/// foe's horse contest it only when they are as many as the besieging foot.
pub(crate) fn alone(near: &Near) -> Option<Side> {
    let present = |s: Side| near[s.idx()].0 + near[s.idx()].1 > 0;
    let contests = |s: Side| {
        let (foot, horse) = near[s.idx()];
        let (their_foot, _) = near[s.foe().idx()];
        foot > 0 || horse > 0 && horse >= their_foot
    };
    match (present(Side::French), present(Side::Allied)) {
        (true, false) => Some(Side::French),
        (false, true) => Some(Side::Allied),
        (false, false) => None,
        // Both near: one side's foot against the other's scouts.
        (true, true) => match (contests(Side::French), contests(Side::Allied)) {
            (true, false) => Some(Side::French),
            (false, true) => Some(Side::Allied),
            _ => None,
        },
    }
}

/// The state of a town given the men near it.
pub fn town_state(t: &Town, near: Near) -> TownState {
    let present = |s: Side| near[s.idx()].0 + near[s.idx()].1 > 0;
    let alone = alone(&near);
    if let Some(o) = t.owner
        && (alone == Some(o) || alone.is_none() && !present(o.foe()))
    {
        return if present(o) { TownState::Holding } else { TownState::Quiet };
    }
    let Some(s) = alone else {
        return if present(Side::French) || present(Side::Allied) { TownState::Contested } else { TownState::Quiet };
    };
    if t.owner == Some(s) {
        return TownState::Holding;
    }
    let (foot, horse) = near[s.idx()];
    if foot > t.garrison {
        let hours = match t.siege {
            Some((w, h)) if w == s => h,
            _ => 0,
        };
        TownState::Siege { by: s, hours, of: t.capture_hours() }
    } else if foot > 0 {
        TownState::TooFew { by: s, men: foot, garrison: t.garrison }
    } else if horse > 0 {
        TownState::HorseOnly { by: s }
    } else {
        TownState::Quiet
    }
}
