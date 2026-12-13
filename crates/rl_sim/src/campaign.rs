//! The campaign layer (M6): towns that change hands, the recruits, money and
//! doctrine points they yield, supply and foraging, camps of instruction,
//! raising new regiments, and an AI marshal for each computer-run side.
//!
//! It runs inside the same deterministic sim as the battle, on an hourly
//! clock: a campaign is a battle that lasts for weeks. Commands the player
//! gives (`Build`, `Raise`, `Adopt`) are logged like any other; the marshal's
//! orders are sim-internal (like an officer's), so a replay re-derives them.

use crate::march::RESOLVE_M;
use crate::{Arm, Command, Formation, Morale, Side, Sim, SoldierState, TICKS_PER_SEC};
use rl_core::{Fx, ONE, V2, ZERO, fx, fxi};
use rl_rules::DOCTRINES;

/// Ticks in one campaign hour.
pub const HOUR: u64 = 3600 * TICKS_PER_SEC as u64;
/// A town belongs to whoever alone has formed troops within this distance.
pub const HOLD_M: i64 = 800;
/// Any town a side owns feeds its troops within this distance; a depot
/// feeds them out to the army's supply range.
pub const TOWN_FEED_M: i64 = 2_000;
/// How often the marshal thinks, hours.
pub const MARSHAL_H: u64 = 6;
/// Minutes of standoff after which the stronger marshal attacks whatever
/// his path prefers.
pub const STANDOFF_MIN: u64 = 45;
/// A detachment near the army counts as a battle only when it is at least
/// this share of the marshal's own strength, per mille.
pub const THREAT_PER_MILLE: u64 = 250;

/// Hours a raided town gives its owner nothing (no yield, no supply).
pub const RAID_H: u32 = 24;
/// Garrison regained each hour by a town's holder, men.
pub const GARRISON_REGEN: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Building {
    /// Magazines: feeds units out to the supply range.
    Depot,
    /// Doubles the town's recruits and lets it raise regiments.
    Barracks,
    /// A doctrine point a day.
    Academy,
}

impl Building {
    pub const ALL: [Building; 3] = [Building::Depot, Building::Barracks, Building::Academy];
    pub fn name(self) -> &'static str {
        match self {
            Building::Depot => "depot",
            Building::Barracks => "barracks",
            Building::Academy => "academy",
        }
    }
    /// Cost in money.
    pub fn cost(self) -> u32 {
        match self {
            Building::Depot => 400,
            Building::Barracks => 600,
            Building::Academy => 900,
        }
    }
    /// Hours to build.
    pub fn hours(self) -> u32 {
        match self {
            Building::Depot => 36,
            Building::Barracks => 60,
            Building::Academy => 96,
        }
    }
}

/// The quality camp drill can bring a unit to: 1.0 at baseline, 1.1 with
/// camps of instruction (drill at 200%).
pub fn drill_cap(drill_pct: i64) -> Fx {
    ONE + fx((drill_pct - 100).clamp(0, 100), 1000)
}

/// What raising a regiment of each arm takes: (recruits, money, companies,
/// men per company). For artillery, companies are guns.
pub fn raise_cost(kind: Arm) -> (u32, u32, u32, u32) {
    match kind {
        Arm::Infantry => (600, 300, 6, 100),
        Arm::Cavalry => (200, 450, 2, 100),
        Arm::Artillery => (48, 500, 6, 8),
    }
}

#[derive(Clone, Debug)]
pub struct Town {
    pub name: String,
    pub pos: V2,
    /// 0 town, 1 village, 2 hamlet.
    pub rank: u8,
    pub owner: Option<Side>,
    pub built: [bool; 3],
    /// Building under way: what, for whom, hours left.
    pub works: Option<(Building, Side, u32)>,
    /// Militia and invalids holding the town for its owner (or for itself,
    /// while nobody holds it). A town is taken only by formed foot and guns
    /// stronger than this.
    pub garrison: u32,
    /// A siege in progress: the side investing the town and hours held so far.
    pub siege: Option<(Side, u32)>,
    /// Hours left during which raiders have cut the town off.
    pub raided: u32,
    /// terrain: walled or covered by a citadel: a stronger garrison and a longer siege.
    pub fortified: bool,
}

impl Town {
    pub fn new(name: String, pos: V2, rank: u8) -> Town {
        let mut t = Town { name, pos, rank, owner: None, built: [false; 3], works: None, garrison: 0, siege: None, raided: 0, fortified: false };
        t.garrison = t.max_garrison();
        t
    }
    pub fn has(&self, b: Building) -> bool {
        self.built[b as usize]
    }
    /// Full garrison: a town holds more than a hamlet.
    pub fn max_garrison(&self) -> u32 {
        let g = match self.rank {
            0 => 400,
            1 => 150,
            _ => 50,
        };
        if self.fortified { g * 2 } else { g }
    }
    /// Hours of uncontested investment it takes to make the town yield.
    pub fn capture_hours(&self) -> u32 {
        let h = match self.rank {
            0 => 6,
            1 => 4,
            _ => 2,
        };
        if self.fortified { h * 2 } else { h }
    }
    /// Recruits and money a town yields its owner each hour.
    pub fn yield_per_hour(&self) -> (u32, u32) {
        let (r, m) = match self.rank {
            0 => (8, 12),
            1 => (3, 4),
            _ => (1, 1),
        };
        (if self.has(Building::Barracks) { r * 2 } else { r }, m)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Purse {
    pub recruits: u32,
    pub money: u32,
    pub points: u32,
    /// Tenths of a doctrine point, toward the next.
    pub merit: u32,
}

/// A way of making war: the doctrines a marshal reaches for, the mix of
/// arms he raises, and how he fights when he meets the enemy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Path {
    /// Two-rank lines, musketry drill, better locks: win the firefight.
    Fire,
    /// Quick step and the bayonet, columns and horse: break them with shock.
    Shock,
    /// The grand battery: grind them down with guns, then hold.
    Guns,
    /// M11: skirmish screens and rifles: bleed them from beyond musket range.
    Light,
    /// M11: cuirassiers, lancers and horse guns: ride them down.
    Horse,
}

impl Path {
    pub const ALL: [Path; 5] = [Path::Fire, Path::Shock, Path::Guns, Path::Light, Path::Horse];
    /// The three M6 paths (nations still lean among these, so old seeds keep
    /// their armies).
    pub const CLASSIC: [Path; 3] = [Path::Fire, Path::Shock, Path::Guns];
    pub fn name(self) -> &'static str {
        match self {
            Path::Fire => "fire",
            Path::Shock => "shock",
            Path::Guns => "guns",
            Path::Light => "light",
            Path::Horse => "horse",
        }
    }
    pub fn parse(s: &str) -> Option<Path> {
        Path::ALL.into_iter().find(|p| p.name() == s)
    }
    /// Doctrines in the order this path adopts them.
    pub fn doctrines(self) -> &'static [&'static str] {
        match self {
            Path::Fire => &["drill_musketry", "wpn_better_locks", "wpn_cartridges", "drill_quickstep", "drill_camps", "drill_veterans", "drill_two_rank"],
            Path::Shock => &["drill_quickstep", "drill_bayonet", "drill_square", "log_bakeries", "drill_camps", "log_forage", "wpn_better_locks"],
            Path::Guns => &["art_grand_battery", "art_heavy_canister", "art_emplacements", "wpn_better_locks", "eng_sappers", "log_depots", "eng_redoubts"],
            Path::Light => &["light_screen", "light_rifles", "light_open_order", "wpn_powder", "wpn_better_locks", "drill_musketry", "staff_chief", "log_forage"],
            Path::Horse => &["cav_cuirassiers", "cav_rally", "cav_trot", "drill_square", "cav_lancers", "staff_chief", "art_horse", "log_forage"],
        }
    }
    /// Arms raised, as parts of (infantry, cavalry, artillery).
    pub fn mix(self) -> [u32; 3] {
        match self {
            Path::Fire => [4, 1, 1],
            Path::Shock => [3, 2, 1],
            Path::Guns => [3, 1, 2],
            Path::Light => [4, 1, 1],
            Path::Horse => [2, 3, 1],
        }
    }
    /// Officer temper: (aggression, caution).
    pub fn temper(self) -> (Fx, Fx) {
        match self {
            Path::Fire => (fx(3, 10), fx(5, 10)),
            Path::Shock => (fx(85, 100), fx(3, 10)),
            Path::Guns => (fx(3, 10), fx(6, 10)),
            Path::Light => (fx(4, 10), fx(5, 10)),
            Path::Horse => (fx(6, 10), fx(4, 10)),
        }
    }
    /// Does this path go at the enemy when it meets him, or stand? The
    /// shock path always attacks; the fire path stands to receive an attack
    /// (a line's volleys are best given halted) and goes forward against an
    /// enemy who waits; the guns path stands and lets the battery work.
    pub fn attacks(self, enemy_coming: bool) -> bool {
        match self {
            Path::Shock => true,
            Path::Fire => !enemy_coming,
            Path::Guns => false,
            // Skirmishers work best on an enemy who stands; horse waits for
            // its chance while the foot holds.
            Path::Light => !enemy_coming,
            Path::Horse => !enemy_coming,
        }
    }
}

/// The computer's commander for one side. Its brain lives in `marshal.rs`.
#[derive(Clone, Debug)]
pub struct Marshal {
    pub side: Side,
    pub path: Path,
    /// The officer who leads the infantry in battle.
    pub officer: u32,
    /// Town being marched on.
    pub objective: Option<u32>,
    pub fighting: bool,
    /// Tick since which the armies have stood facing each other without
    /// either attacking: a standoff the stronger side ends.
    pub standoff: Option<u64>,
    /// M9: the corps this marshal commands (battalions with this `corps`).
    /// The first marshal of a side (corps 0) also runs its economy.
    pub corps: u8,
    /// Which brain runs this marshal.
    pub brain: crate::marshal::Brain,
    /// Tick of the next decision (the `Grand` brain sets its own pace).
    pub next_think: u64,
    /// What the marshal knows of the enemy: every unit his men have
    /// reported, where and when last seen. Built from the side's belief
    /// only, never from the truth.
    pub intel: Vec<crate::marshal::Sighting>,
    /// Units given a task away from the main army: (unit, task).
    pub roles: Vec<(u32, crate::marshal::Role)>,
}

impl Marshal {
    /// A marshal of `path` for `side`, leading through `officer`, with the
    /// default (`Grand`) brain.
    pub fn new(side: Side, path: Path, officer: u32) -> Marshal {
        Marshal {
            side,
            path,
            officer,
            objective: None,
            fighting: false,
            standoff: None,
            corps: 0,
            brain: crate::marshal::Brain::Grand,
            next_think: 0,
            intel: Vec::new(),
            roles: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Campaign {
    pub towns: Vec<Town>,
    pub purse: [Purse; 2],
    pub marshals: Vec<Marshal>,
    /// Regiments raised, men lost to straggling, towns taken.
    pub raised: [u32; 2],
    pub stragglers: [u32; 2],
    pub taken: [u32; 2],
    /// Battles lost: times the army was broken and fell back.
    pub retreats: [u32; 2],
    /// (tick, town, new owner).
    pub events: Vec<(u64, u32, Side)>,
    /// Ticks between the marshals' decisions (six hours on campaign; a
    /// minute when a marshal runs a single battle).
    pub think_ticks: u64,
    /// Each side's capital: the town whose fall loses the campaign. Known
    /// to both sides.
    pub homes: [Option<u32>; 2],
    /// M14: governments, national will, war aims, standing, and the
    /// demands and missions written to the player.
    pub politics: Option<crate::politics::Politics>,
    /// The island's provinces and who holds them (see `territory`).
    pub provinces: Vec<crate::territory::Province>,
    /// (tick, province, new holder or none).
    pub province_events: Vec<(u64, u32, Option<Side>)>,
    /// The island divided into regions (see `territory`), and which
    /// region each place lies in.
    pub regions: Vec<crate::territory::Region>,
    pub region_map: std::sync::Arc<crate::territory::RegionGrid>,
    /// (tick, region, new holder or none).
    pub region_events: Vec<(u64, u32, Option<Side>)>,
}

impl Campaign {
    pub fn towns_held(&self, side: Side) -> usize {
        self.towns.iter().filter(|t| t.owner == Some(side)).count()
    }
}

impl Sim {
    /// Check a campaign command. `Ok` means it can be applied now.
    pub(crate) fn check_campaign(&self, cmd: Command) -> Result<(), crate::Rejection> {
        use crate::Rejection::*;
        let c = self.campaign.as_ref().ok_or(NoCampaign)?;
        match cmd {
            Command::Build { side, town, building } => {
                let t = c.towns.get(town as usize).ok_or(NoSuchTown)?;
                if t.owner != Some(side) {
                    return Err(NotYours);
                }
                if t.has(building) || t.works.is_some() {
                    return Err(Busy);
                }
                if c.purse[side.idx()].money < building.cost() {
                    return Err(CannotAfford);
                }
                Ok(())
            }
            Command::Raise { side, town, kind } => {
                let t = c.towns.get(town as usize).ok_or(NoSuchTown)?;
                if t.owner != Some(side) {
                    return Err(NotYours);
                }
                if !t.has(Building::Barracks) && t.rank > 0 {
                    return Err(Locked);
                }
                let (r, m, _, _) = raise_cost(kind);
                let p = c.purse[side.idx()];
                if p.recruits < r || p.money < m {
                    return Err(CannotAfford);
                }
                Ok(())
            }
            Command::Adopt { side, doctrine: d } => {
                let doc = DOCTRINES.get(d as usize).ok_or(Locked)?;
                let mut l = self.armies[side.idx()].loadout.clone();
                if l.picked.contains(&doc.id) {
                    return Err(Busy);
                }
                if !doc.implemented() {
                    return Err(Locked);
                }
                l.adopt(doc.id).map_err(|_| Locked)?;
                if c.purse[side.idx()].points < doc.cost {
                    return Err(CannotAfford);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn exec_campaign(&mut self, cmd: Command) {
        match cmd {
            Command::Build { side, town, building } => {
                let c = self.campaign.as_mut().expect("checked");
                c.purse[side.idx()].money -= building.cost();
                c.towns[town as usize].works = Some((building, side, building.hours()));
            }
            Command::Raise { side, town, kind } => {
                let (r, m, companies, per) = raise_cost(kind);
                let c = self.campaign.as_mut().expect("checked");
                c.purse[side.idx()].recruits -= r;
                c.purse[side.idx()].money -= m;
                c.raised[side.idx()] += 1;
                let n = c.raised[side.idx()];
                let t = &c.towns[town as usize];
                let (pos, tname) = (t.pos, t.name.clone());
                let name = match (side, kind) {
                    (Side::French, Arm::Infantry) => format!("{n}e Provisoire ({tname})"),
                    (Side::French, Arm::Cavalry) => format!("{n}e Chasseurs ({tname})"),
                    (Side::French, Arm::Artillery) => format!("{n}e Batterie ({tname})"),
                    (Side::Allied, Arm::Infantry) => format!("{n} Provisional Bn ({tname})"),
                    (Side::Allied, Arm::Cavalry) => format!("{n} Light Dragoons ({tname})"),
                    (Side::Allied, Arm::Artillery) => format!("{n} Field Battery ({tname})"),
                };
                let facing = self.toward_enemy(side, pos);
                let id = self.add_unit(side, kind, &name, pos, facing, Formation::Column, companies, per);
                // Raw recruits: drill in camp makes soldiers of them.
                self.bns[id as usize].quality = fx(6, 10);
                self.bns[id as usize].aggregated = self.lod;
                if let Some(m) = self.campaign.as_ref().and_then(|c| c.marshals.iter().find(|m| m.side == side)) {
                    let o = m.officer as usize;
                    self.officers[o].units.push(id);
                    self.officers[o].sent.push(None);
                    self.officers[o].works.push(Vec::new());
                }
            }
            Command::Adopt { side, doctrine: d } => {
                let doc = &DOCTRINES[d as usize];
                self.campaign.as_mut().expect("checked").purse[side.idx()].points -= doc.cost;
                self.adopt(side, doc.id);
            }
            _ => {}
        }
    }

    /// Take a doctrine mid-campaign: the army's rules change at once, and
    /// regiments already raised re-form to the new drill.
    pub fn adopt(&mut self, side: Side, id: &str) {
        let a = &mut self.armies[side.idx()];
        if a.loadout.adopt(id).is_err() {
            return;
        }
        a.rules = a.loadout.rules();
        let rules = a.rules.clone();
        for b in self.bns.iter_mut().filter(|b| b.side == side && b.kind == Arm::Infantry) {
            b.slots = crate::SlotParams::new(&rules, b.slots.companies, b.slots.per_company);
        }
    }

    /// Unit facing toward the nearest enemy from `pos` (or along +y).
    fn toward_enemy(&self, side: Side, pos: V2) -> V2 {
        self.bns
            .iter()
            .filter(|b| b.side != side && b.alive > 0)
            .map(|b| b.pos)
            .min_by_key(|p| p.dist(pos))
            .map_or(V2::from_int(0, 1), |p| (p - pos).norm())
    }

    /// The hourly campaign clock.
    pub(crate) fn campaign_step(&mut self) {
        let Some(c) = &self.campaign else { return };
        let think = c.think_ticks.max(1);
        // Each minute: open country changes hands, provinces follow.
        if self.tick.is_multiple_of(crate::operational::OP_TICKS) {
            self.regions_step();
        }
        if self.tick > 0 && self.tick.is_multiple_of(HOUR) {
            let hour = self.tick / HOUR;
            self.ownership_step();
            self.economy_step(hour);
            self.supply_step();
            self.logistics_hour();
            self.politics_hour(hour);
        }
        // The classic marshal thinks on the campaign's beat (every hour in
        // battle); the grand marshal keeps his own (see `marshal.rs`).
        let fighting = self.campaign.as_ref().is_some_and(|c| c.marshals.iter().any(|m| m.fighting));
        let beat = self.tick.is_multiple_of(if fighting { think.min(HOUR) } else { think });
        let n = self.campaign.as_ref().map_or(0, |c| c.marshals.len());
        for m in 0..n {
            let mar = &self.campaign.as_ref().expect("campaign").marshals[m];
            let due = match mar.brain {
                crate::marshal::Brain::Classic => beat,
                crate::marshal::Brain::Grand => self.tick >= mar.next_think,
            };
            if due {
                self.marshal_think(m);
            }
        }
    }

    /// Towns change hands by siege, not by a passing patrol. Formed foot and
    /// guns stronger than the garrison, alone near the town, invest it; after
    /// the town's capture hours it falls. Horse alone cannot take a town:
    /// it raids it, cutting off its yield and supply for a day. A holder's
    /// own formed troops near the town lift any siege.
    fn ownership_step(&mut self) {
        let Some(c) = self.campaign.as_ref() else { return };
        let near: Vec<crate::territory::Near> = c.towns.iter().map(|t| self.near_town(t)).collect();
        let Some(c) = self.campaign.as_mut() else { return };
        for (ti, t) in c.towns.iter_mut().enumerate() {
            // Men near the town per side: (foot and guns, horse).
            let near = near[ti];
            t.raided = t.raided.saturating_sub(1);
            let present = |s: Side| near[s.idx()].0 + near[s.idx()].1 > 0;
            // A few enemy scouts do not stop a siege (see `territory::alone`).
            let alone = crate::territory::alone(&near);
            // The holder's men in the town: the garrison recovers, sieges lift.
            if let Some(o) = t.owner
                && (alone == Some(o) || alone.is_none() && !present(o.foe()))
            {
                t.garrison = (t.garrison + GARRISON_REGEN).min(t.max_garrison());
                t.siege = None;
                continue;
            }
            if t.owner.is_none() && alone.is_none() {
                t.garrison = (t.garrison + GARRISON_REGEN).min(t.max_garrison());
                t.siege = None;
                continue;
            }
            let Some(s) = alone else {
                // Both sides near: the fight decides it, the siege waits.
                continue;
            };
            if t.owner == Some(s) {
                continue;
            }
            let (foot, horse) = near[s.idx()];
            if foot > t.garrison {
                let held = match t.siege {
                    Some((w, h)) if w == s => h + 1,
                    _ => 1,
                };
                if held >= t.capture_hours() {
                    t.owner = Some(s);
                    t.siege = None;
                    t.garrison = t.max_garrison() / 4;
                    t.raided = 0;
                    // Work in hand for the old owner is lost.
                    if t.works.is_some_and(|(_, w, _)| w != s) {
                        t.works = None;
                    }
                    c.taken[s.idx()] += 1;
                    c.events.push((self.tick, ti as u32, s));
                } else {
                    t.siege = Some((s, held));
                }
            } else if horse > 0 && t.owner.is_some() {
                // Raiders: the town is cut off while they are about.
                t.raided = RAID_H;
                t.siege = None;
            }
        }
    }

    fn economy_step(&mut self, hour: u64) {
        let Some(c) = self.campaign.as_mut() else { return };
        // A held province adds to the coin of every town of its holder's in it.
        let mut bonus = vec![false; c.towns.len()];
        for p in &c.provinces {
            if let Some(o) = p.owner {
                for &k in &p.towns {
                    bonus[k as usize] = c.towns[k as usize].owner == Some(o);
                }
            }
        }
        for r in c.regions.iter().filter(|r| r.town.is_none()) {
            if let Some(s) = r.owner {
                c.purse[s.idx()].money += crate::territory::REGION_MONEY;
            }
        }
        for (k, t) in c.towns.iter_mut().enumerate() {
            if let Some((b, s, left)) = t.works {
                t.works = if left <= 1 {
                    t.built[b as usize] = true;
                    None
                } else {
                    Some((b, s, left - 1))
                };
            }
            if let Some(s) = t.owner
                && t.raided == 0
            {
                let (r, m) = t.yield_per_hour();
                let m = if bonus[k] { m + m * crate::territory::PROVINCE_MONEY_PCT / 100 } else { m };
                c.purse[s.idx()].recruits += r;
                c.purse[s.idx()].money += m;
            }
        }
        if hour.is_multiple_of(24) {
            // Doctrine comes slowly: about a point every two days, more
            // with towns, an academy most of all.
            for s in Side::BOTH {
                let towns = c.towns.iter().filter(|t| t.owner == Some(s) && t.rank == 0).count() as u32;
                let academies = c.towns.iter().filter(|t| t.owner == Some(s) && t.has(Building::Academy)).count() as u32;
                let provinces = c.provinces_held(s) as u32;
                let p = &mut c.purse[s.idx()];
                p.merit += 4 + 2 * towns + 5 * academies + crate::territory::PROVINCE_MERIT * provinces;
                p.points += p.merit / 10;
                p.merit %= 10;
            }
        }
    }

    /// Feed the army: in reach of a town or depot men eat; beyond it they
    /// forage what the country gives, go hungry, and straggle. Men halted in
    /// camp, fed and far from the enemy, drill.
    fn supply_step(&mut self) {
        let Some(c) = self.campaign.as_ref() else { return };
        let feeds: Vec<(Side, V2, bool)> = c
            .towns
            .iter()
            .filter(|t| t.raided == 0)
            .filter_map(|t| t.owner.map(|s| (s, t.pos, t.has(Building::Depot))))
            .collect();
        let mut lost = [0u32; 2];
        for i in 0..self.bns.len() {
            let b = &self.bns[i];
            if b.alive == 0 {
                continue;
            }
            let side = b.side;
            let range = fxi(self.armies[side.idx()].rules.supply_range_m);
            let pos = b.pos;
            let supplied = feeds
                .iter()
                .any(|&(s, p, depot)| s == side && p.dist(pos) < if depot { range } else { fxi(TOWN_FEED_M) });
            // M9: a corps' train feeds it like a depot; out of supply the men
            // eat the bread in their packs before they go hungry.
            let supplied = supplied || self.draw_from_train(i);
            let packs = if supplied {
                self.fill_packs(i);
                false
            } else {
                self.eat_from_packs(i)
            };
            let followers = self.has_followers(i);
            let b = &self.bns[i];
            let rules = &self.armies[side.idx()].rules;
            // terrain: farms, orchards and pastures feed an army; snow buries it all.
            let found = fx(self.world.forage_percent(b.pos), 100) * self.weather.forage_share() * fx(rules.forage_pct, 100);
            // Camp drill makes soldiers of recruits, up to a line regiment's
            // standard (more with camps of instruction), and slows as the men
            // near it. Beyond that, only battle makes veterans.
            let cap = drill_cap(rules.drill_pct);
            let drill = fx(2, 1000) * fx(rules.drill_pct, 100);
            let in_town = feeds
                .iter()
                .any(|&(s, p, _)| s == side && p.dist(b.pos) < fxi(TOWN_FEED_M));
            let calm = !self.enemy_near(i, fxi(RESOLVE_M * 2));
            let b = &mut self.bns[i];
            b.supplied = supplied;
            if supplied && calm {
                // Out of contact and in reach of a magazine: pouches and
                // limbers are refilled from the train.
                let (first, men, kind) = (b.first as usize, b.men as usize, b.kind);
                let per = b.slots.per_company.max(1) as usize;
                let cartridges = rules.cartridges as u16;
                for k in first..first + men {
                    if self.soldiers.state[k] != SoldierState::Ok {
                        continue;
                    }
                    self.soldiers.ammo[k] = match kind {
                        Arm::Infantry => cartridges,
                        Arm::Artillery if (k - first) % per == 0 => crate::artillery::GUN_ROUNDS,
                        _ => self.soldiers.ammo[k],
                    };
                }
            }
            let b = &mut self.bns[i];
            if supplied {
                b.hunger = (b.hunger - fx(1, 8)).max(ZERO);
                if calm && b.dest.is_none() && b.road.is_none() && b.morale != Morale::Routing {
                    if b.quality < cap {
                        let taper = ((cap - b.quality) * fxi(5)).min(ONE);
                        b.quality = (b.quality + (drill * taper).max(fx(1, 10_000))).min(cap);
                    }
                    // M9: camp followers' kettles and canteens: faster recovery.
                    let rest = if followers { fx(8, 100) } else { fx(5, 100) };
                    b.resolve = (b.resolve + rest).min(ONE);
                    b.cohesion = (b.cohesion + rest).min(fx(9, 10));
                }
            } else if !packs {
                b.hunger = (b.hunger + (ONE - found).max(ZERO) / fxi(24)).min(ONE);
            }
            // Drafts: a battalion resting fed in one of its own towns takes in
            // recruits from the depot, 2% of its establishment an hour. They
            // are raw, so the battalion's quality is diluted.
            if supplied && calm && in_town && b.alive < b.men && b.morale != Morale::Routing && b.dest.is_none() && b.road.is_none() {
                let want = (b.men / 50).max(1).min(b.men - b.alive);
                let have = self.campaign.as_ref().map_or(0, |c| c.purse[side.idx()].recruits);
                let n = want.min(have);
                if n > 0 {
                    let (first, men, kind, pos) = (b.first as usize, b.men as usize, b.kind, b.pos);
                    let per = b.slots.per_company.max(1) as usize;
                    let cartridges = self.armies[side.idx()].rules.cartridges as u16;
                    let mut added = 0;
                    for k in first..first + men {
                        if added == n {
                            break;
                        }
                        if self.soldiers.state[k] != SoldierState::Ok {
                            self.soldiers.state[k] = SoldierState::Ok;
                            self.soldiers.pos[k] = pos;
                            self.soldiers.reload[k] = 0;
                            self.soldiers.ammo[k] = match kind {
                                Arm::Infantry => cartridges,
                                Arm::Artillery if (k - first) % per == 0 => crate::artillery::GUN_ROUNDS,
                                _ => 0,
                            };
                            added += 1;
                        }
                    }
                    let b = &mut self.bns[i];
                    let (old, new) = (fxi(b.alive as i64), fxi(added as i64));
                    b.quality = (b.quality * old + fx(6, 10) * new) / (old + new).max(ONE);
                    b.alive += added;
                    if let Some(c) = self.campaign.as_mut() {
                        c.purse[side.idx()].recruits -= added;
                    }
                }
            }
            let b = &mut self.bns[i];
            // Hungry men fall out: up to 1% an hour when starving.
            if b.hunger > fx(1, 2) {
                let n = (fxi(b.alive as i64) * (b.hunger - fx(1, 2)) * fx(2, 100)).to_num::<u32>().max(1);
                let (first, men) = (b.first as usize, b.men as usize);
                let mut gone = 0;
                for k in (first..first + men).rev() {
                    if gone == n {
                        break;
                    }
                    if self.soldiers.state[k] == SoldierState::Ok {
                        self.soldiers.state[k] = SoldierState::Gone;
                        gone += 1;
                    }
                }
                let b = &mut self.bns[i];
                b.alive -= gone;
                lost[side.idx()] += gone;
            }
        }
        let c = self.campaign.as_mut().expect("campaign");
        for s in 0..2 {
            c.stragglers[s] += lost[s];
        }
    }

    /// An army is beaten when half its foot is running at once (or nearly
    /// gone).
    pub fn army_broken(&self, side: Side) -> bool {
        let foot: Vec<&crate::Battalion> = self.bns.iter().filter(|b| b.side == side && b.kind == Arm::Infantry && b.alive > 0).collect();
        let out = foot.iter().filter(|b| b.morale == Morale::Routing || b.alive * 4 < b.men).count();
        !foot.is_empty() && out * 2 >= foot.len()
    }

    /// M9: is battalion `b` in marshal `mar`'s corps?
    pub fn in_corps(b: &crate::Battalion, mar: &Marshal) -> bool {
        b.side == mar.side && b.corps == mar.corps
    }

    /// M9: centre of one corps' standing battalions.
    pub fn corps_centre(&self, side: Side, corps: u8) -> Option<V2> {
        let live: Vec<V2> = self
            .bns
            .iter()
            .filter(|b| {
                b.side == side && b.corps == corps && b.alive > 0 && b.morale != Morale::Routing
            })
            .map(|b| b.pos)
            .collect();
        if live.is_empty() {
            return None;
        }
        let n = fxi(live.len() as i64);
        Some(live.iter().fold(V2::ZERO, |a, &p| a + p.scale(ONE / n)))
    }

    /// M9: the officer of the marshal commanding `side`'s corps `corps`.
    pub fn corps_officer(&self, side: Side, corps: u8) -> Option<u32> {
        self.campaign
            .as_ref()?
            .marshals
            .iter()
            .find(|m| m.side == side && m.corps == corps)
            .map(|m| m.officer)
    }

    /// Centre of a side's standing army.
    pub fn army_centre(&self, side: Side) -> Option<V2> {
        let live: Vec<V2> =
            self.bns.iter().filter(|b| b.side == side && b.alive > 0 && b.morale != Morale::Routing).map(|b| b.pos).collect();
        if live.is_empty() {
            return None;
        }
        let n = fxi(live.len() as i64);
        Some(live.iter().fold(V2::ZERO, |a, &p| a + p.scale(ONE / n)))
    }
}
