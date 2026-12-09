//! Rules: the numbers the simulation runs on, and the progression layer that
//! changes them.
//!
//! - [`Rules::baseline`] is an untrained 1805-era army. Its numbers are
//!   physical (metres, seconds, man-hours) and are meant to be calibrated
//!   against period sources; cite one before changing a baseline value.
//! - [`DOCTRINES`] is the doctrine and technology tree. Every unlock is a
//!   stated change to a physical number ([`Effect`]) or a new capability
//!   ([`Unlock`]), never a hidden multiplier.
//! - [`Loadout`] is the set of doctrines one army has. [`Loadout::rules`]
//!   applies their effects in tree order, so the result is deterministic.
//!
//! The tree is data in Rust consts: type-checked, diffable and easy for agents
//! to edit. Moving it to a RON/TOML asset for modding is a later step.

use rl_core::{Fx, fx, fxi};

/// Field works that can be placed as blueprints and dug by labour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum WorkKind {
    /// A shallow trench with a parapet, 20 m long.
    Trench,
    /// Felled trees, sharpened, 20 m long. Slows formed troops and horses.
    Abatis,
    /// An earth epaulement for a 6-gun battery.
    Battery,
    /// A closed square earthwork, 30 m a side.
    Redoubt,
}

impl WorkKind {
    pub const ALL: [WorkKind; 4] = [WorkKind::Trench, WorkKind::Abatis, WorkKind::Battery, WorkKind::Redoubt];

    pub fn name(self) -> &'static str {
        match self {
            WorkKind::Trench => "trench",
            WorkKind::Abatis => "abatis",
            WorkKind::Battery => "battery",
            WorkKind::Redoubt => "redoubt",
        }
    }

    /// Labour to complete, in man-hours, before doctrine.
    pub fn base_man_hours(self) -> i64 {
        match self {
            WorkKind::Trench => 300,
            WorkKind::Abatis => 200,
            WorkKind::Battery => 900,
            WorkKind::Redoubt => 2_400,
        }
    }

    /// Footprint in metres: (frontage along the work, depth toward the enemy).
    /// Shared by placement checks and the renderer so both agree on size.
    pub fn footprint_m(self) -> (i64, i64) {
        match self {
            WorkKind::Trench => (20, 3),
            WorkKind::Abatis => (20, 4),
            WorkKind::Battery => (36, 8),
            WorkKind::Redoubt => (30, 30),
        }
    }

    /// Fraction of musket hits stopped when complete (used by fire in M1).
    pub fn cover(self) -> Fx {
        match self {
            WorkKind::Trench => fx(5, 10),
            WorkKind::Abatis => fx(1, 10),
            WorkKind::Battery => fx(6, 10),
            WorkKind::Redoubt => fx(7, 10),
        }
    }
}

/// A capability an army either has or does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unlock {
    Work(WorkKind),
    /// Battalions may detach their light company as skirmishers (M1).
    SkirmishScreen,
    /// Riflemen unit type (M1).
    Riflemen,
    /// Horse artillery unit type (M2).
    HorseArtillery,
    /// Corps headquarters: a fourth echelon of command (M3).
    CorpsSystem,
}

/// One physical number in [`Rules`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stat {
    Ranks,
    PaceLine,
    PaceColumn,
    ChangeLineColumnS,
    ChangeToSquareS,
    ReloadS,
    MisfirePct,
    MusketRange,
    MusketDispersionPct,
    StressPct,
    DigManHourScalePct,
    CourierSpeed,
    CohesionRecovery,
    ShockPct,
    GunReloadPct,
    CanisterPct,
    SupplyRangePct,
    ForagePct,
    DrillPct,
}

/// What a doctrine does. Percent values are integers so data stays exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Set an integer stat (e.g. ranks).
    Set(Stat, i64),
    /// Scale a stat by a whole percentage (90 = 10% less).
    Pct(Stat, i64),
    Unlock(Unlock),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Branch {
    InfantryDrill,
    LightTroops,
    Cavalry,
    Artillery,
    Staff,
    Logistics,
    Engineering,
    Weapons,
}

#[derive(Clone, Copy, Debug)]
pub struct Doctrine {
    pub id: &'static str,
    pub name: &'static str,
    pub branch: Branch,
    pub cost: u32,
    pub requires: &'static [&'static str],
    pub effects: &'static [Effect],
    pub blurb: &'static str,
}

/// The doctrine and technology tree. Order matters: effects apply in this order.
pub const DOCTRINES: &[Doctrine] = &[
    Doctrine {
        id: "drill_quickstep",
        name: "Quickstep drill",
        branch: Branch::InfantryDrill,
        cost: 1,
        requires: &[],
        effects: &[Effect::Pct(Stat::PaceColumn, 112), Effect::Pct(Stat::ChangeLineColumnS, 80)],
        blurb: "Columns march faster and deploy into line sooner.",
    },
    Doctrine {
        id: "drill_two_rank",
        name: "Two-rank line",
        branch: Branch::InfantryDrill,
        cost: 2,
        requires: &["drill_quickstep"],
        effects: &[Effect::Set(Stat::Ranks, 2)],
        blurb: "A wider, thinner line: every musket can fire.",
    },
    Doctrine {
        id: "drill_square",
        name: "Square drill",
        branch: Branch::InfantryDrill,
        cost: 1,
        requires: &["drill_quickstep"],
        effects: &[Effect::Pct(Stat::ChangeToSquareS, 66)],
        blurb: "Form square in 30 seconds instead of 45.",
    },
    Doctrine {
        id: "drill_musketry",
        name: "Live-fire practice",
        branch: Branch::InfantryDrill,
        cost: 2,
        requires: &[],
        effects: &[Effect::Pct(Stat::MusketDispersionPct, 80)],
        blurb: "Powder spent in training: volleys land lower and tighter.",
    },
    Doctrine {
        id: "drill_veterans",
        name: "Veteran cadres",
        branch: Branch::InfantryDrill,
        cost: 2,
        requires: &["drill_musketry"],
        effects: &[Effect::Pct(Stat::StressPct, 80)],
        blurb: "Old soldiers in every company: the ranks take more before they waver.",
    },
    Doctrine {
        id: "light_screen",
        name: "Skirmish screen",
        branch: Branch::LightTroops,
        cost: 1,
        requires: &[],
        effects: &[Effect::Unlock(Unlock::SkirmishScreen)],
        blurb: "Each battalion can throw its light company forward.",
    },
    Doctrine {
        id: "light_rifles",
        name: "Rifle companies",
        branch: Branch::LightTroops,
        cost: 2,
        requires: &["light_screen"],
        effects: &[Effect::Unlock(Unlock::Riflemen)],
        blurb: "Slow-loading, long-ranged marksmen.",
    },
    Doctrine {
        id: "art_horse",
        name: "Horse artillery",
        branch: Branch::Artillery,
        cost: 2,
        requires: &[],
        effects: &[Effect::Unlock(Unlock::HorseArtillery)],
        blurb: "Batteries that keep up with cavalry.",
    },
    Doctrine {
        id: "art_emplacements",
        name: "Gun emplacements",
        branch: Branch::Artillery,
        cost: 1,
        requires: &[],
        effects: &[Effect::Unlock(Unlock::Work(WorkKind::Battery))],
        blurb: "Dig earth epaulements for your batteries.",
    },
    Doctrine {
        id: "staff_corps",
        name: "Corps system",
        branch: Branch::Staff,
        cost: 3,
        requires: &[],
        effects: &[Effect::Unlock(Unlock::CorpsSystem), Effect::Pct(Stat::CourierSpeed, 115)],
        blurb: "Self-contained corps and faster dispatch riders.",
    },
    Doctrine {
        id: "eng_sappers",
        name: "Sapper companies",
        branch: Branch::Engineering,
        cost: 1,
        requires: &[],
        effects: &[Effect::Pct(Stat::DigManHourScalePct, 70)],
        blurb: "Trained diggers: works take 30% less labour.",
    },
    Doctrine {
        id: "eng_redoubts",
        name: "Redoubts",
        branch: Branch::Engineering,
        cost: 2,
        requires: &["eng_sappers"],
        effects: &[Effect::Unlock(Unlock::Work(WorkKind::Redoubt))],
        blurb: "Closed earthworks that anchor a line.",
    },
    Doctrine {
        id: "log_bakeries",
        name: "Field bakeries",
        branch: Branch::Logistics,
        cost: 1,
        requires: &[],
        effects: &[Effect::Pct(Stat::CohesionRecovery, 125)],
        blurb: "Fed troops recover order faster.",
    },
    Doctrine {
        id: "wpn_better_locks",
        name: "Improved locks",
        branch: Branch::Weapons,
        cost: 1,
        requires: &[],
        effects: &[Effect::Pct(Stat::MisfirePct, 60)],
        blurb: "Fewer misfires, especially in damp weather.",
    },
    Doctrine {
        id: "wpn_cartridges",
        name: "Paper cartridge drill",
        branch: Branch::Weapons,
        cost: 1,
        requires: &["wpn_better_locks"],
        effects: &[Effect::Pct(Stat::ReloadS, 85)],
        blurb: "Faster reloading.",
    },
    Doctrine {
        id: "drill_bayonet",
        name: "Pas de charge",
        branch: Branch::InfantryDrill,
        cost: 2,
        requires: &["drill_quickstep"],
        effects: &[Effect::Pct(Stat::ShockPct, 130)],
        blurb: "Columns go in at the run with drums beating: a third more weight in the charge.",
    },
    Doctrine {
        id: "art_grand_battery",
        name: "Grand battery",
        branch: Branch::Artillery,
        cost: 2,
        requires: &[],
        effects: &[Effect::Pct(Stat::GunReloadPct, 75)],
        blurb: "Trained gun crews and massed ammunition: guns serve a quarter faster.",
    },
    Doctrine {
        id: "art_heavy_canister",
        name: "Heavy canister",
        branch: Branch::Artillery,
        cost: 1,
        requires: &["art_grand_battery"],
        effects: &[Effect::Pct(Stat::CanisterPct, 140)],
        blurb: "Larger canister rounds: more balls in every blast at close range.",
    },
    Doctrine {
        id: "log_depots",
        name: "Depot network",
        branch: Branch::Logistics,
        cost: 1,
        requires: &[],
        effects: &[Effect::Pct(Stat::SupplyRangePct, 150)],
        blurb: "Magazines and wagon relays: units draw supply half as far again from a depot.",
    },
    Doctrine {
        id: "log_forage",
        name: "Living off the land",
        branch: Branch::Logistics,
        cost: 1,
        requires: &[],
        effects: &[Effect::Pct(Stat::ForagePct, 200)],
        blurb: "Requisition and foraging parties: twice the food from the country.",
    },
    Doctrine {
        id: "drill_camps",
        name: "Camps of instruction",
        branch: Branch::InfantryDrill,
        cost: 1,
        requires: &[],
        effects: &[Effect::Pct(Stat::DrillPct, 200)],
        blurb: "Regiments resting in camp drill twice as fast.",
    },
];

impl Doctrine {
    /// False for doctrines whose only effect is a unit type or system the
    /// sim does not have yet. They stay in the tree as data but are not
    /// offered, so no one spends points on nothing.
    pub fn implemented(&self) -> bool {
        self.effects.iter().any(|e| {
            !matches!(e, Effect::Unlock(Unlock::SkirmishScreen | Unlock::Riflemen | Unlock::HorseArtillery | Unlock::CorpsSystem))
        })
    }
}

pub fn doctrine(id: &str) -> Option<&'static Doctrine> {
    DOCTRINES.iter().find(|d| d.id == id)
}

/// Effective numbers for one army.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    pub ranks: u32,
    /// Width of one file and distance between ranks, metres.
    pub file_w: Fx,
    pub rank_d: Fx,
    /// Formed pace in metres per second.
    pub pace_line: Fx,
    pub pace_column: Fx,
    pub pace_square: Fx,
    /// Formation change times in seconds.
    pub change_line_column_s: i64,
    pub change_to_square_s: i64,
    pub change_from_square_s: i64,
    pub reload_s: Fx,
    pub misfire_pct: i64,
    pub musket_range: Fx,
    /// Musket dispersion in battle, milliradians (1 sigma): vertical, horizontal.
    /// Vertical dominates: men fired high, low and blind in smoke.
    pub musket_sigma_v_mrad: i64,
    pub musket_sigma_h_mrad: i64,
    /// Rounds carried per man.
    pub cartridges: u32,
    /// Percentage on how much stress a unit takes (100 = baseline).
    pub stress_pct: i64,
    /// Percentage applied to every work's man-hours.
    pub dig_man_hour_scale_pct: i64,
    /// Courier speed, metres per second.
    pub courier_speed: Fx,
    /// Cohesion regained per second while halted and dressed.
    pub cohesion_recovery: Fx,
    /// Percentages on shock impetus, gun reload time and canister balls.
    pub shock_pct: i64,
    pub gun_reload_pct: i64,
    pub canister_pct: i64,
    /// Campaign: how far a depot feeds units, metres.
    pub supply_range_m: i64,
    /// Campaign: percentage on food found by foraging.
    pub forage_pct: i64,
    /// Campaign: percentage on how fast units in camp improve.
    pub drill_pct: i64,
    pub unlocks: Vec<Unlock>,
}

impl Rules {
    /// An untrained 1805-era army. Approximate; to be sourced (see REDESIGN §2.1).
    pub fn baseline() -> Rules {
        Rules {
            ranks: 3,
            file_w: fx(60, 100),
            rank_d: fx(9, 10),
            pace_line: fx(95, 100),
            pace_column: fx(125, 100),
            pace_square: fx(25, 100),
            change_line_column_s: 90,
            change_to_square_s: 45,
            change_from_square_s: 60,
            reload_s: fxi(25),
            misfire_pct: 15,
            musket_range: fxi(200),
            musket_sigma_v_mrad: 110,
            musket_sigma_h_mrad: 20,
            cartridges: 50,
            stress_pct: 100,
            dig_man_hour_scale_pct: 100,
            courier_speed: fxi(5),
            cohesion_recovery: fx(1, 100),
            shock_pct: 100,
            gun_reload_pct: 100,
            canister_pct: 100,
            supply_range_m: 6_000,
            forage_pct: 100,
            drill_pct: 100,
            unlocks: vec![Unlock::Work(WorkKind::Trench), Unlock::Work(WorkKind::Abatis)],
        }
    }

    pub fn has(&self, u: Unlock) -> bool {
        self.unlocks.contains(&u)
    }

    pub fn can_build(&self, k: WorkKind) -> bool {
        self.has(Unlock::Work(k))
    }

    pub fn man_hours(&self, k: WorkKind) -> i64 {
        k.base_man_hours() * self.dig_man_hour_scale_pct / 100
    }

    fn apply(&mut self, e: Effect) {
        let pct = |v: Fx, p: i64| v * fxi(p) / fxi(100);
        match e {
            Effect::Unlock(u) => {
                if !self.unlocks.contains(&u) {
                    self.unlocks.push(u);
                }
            }
            Effect::Set(Stat::Ranks, v) => self.ranks = v.clamp(1, 4) as u32,
            Effect::Set(s, _) => panic!("Set is only defined for Ranks, not {s:?}"),
            Effect::Pct(s, p) => match s {
                Stat::Ranks => self.ranks = (self.ranks as i64 * p / 100).clamp(1, 4) as u32,
                Stat::PaceLine => self.pace_line = pct(self.pace_line, p),
                Stat::PaceColumn => self.pace_column = pct(self.pace_column, p),
                Stat::ChangeLineColumnS => self.change_line_column_s = self.change_line_column_s * p / 100,
                Stat::ChangeToSquareS => self.change_to_square_s = self.change_to_square_s * p / 100,
                Stat::ReloadS => self.reload_s = pct(self.reload_s, p),
                Stat::MisfirePct => self.misfire_pct = self.misfire_pct * p / 100,
                Stat::MusketRange => self.musket_range = pct(self.musket_range, p),
                Stat::MusketDispersionPct => {
                    self.musket_sigma_v_mrad = self.musket_sigma_v_mrad * p / 100;
                    self.musket_sigma_h_mrad = self.musket_sigma_h_mrad * p / 100;
                }
                Stat::StressPct => self.stress_pct = self.stress_pct * p / 100,
                Stat::DigManHourScalePct => self.dig_man_hour_scale_pct = self.dig_man_hour_scale_pct * p / 100,
                Stat::CourierSpeed => self.courier_speed = pct(self.courier_speed, p),
                Stat::CohesionRecovery => self.cohesion_recovery = pct(self.cohesion_recovery, p),
                Stat::ShockPct => self.shock_pct = self.shock_pct * p / 100,
                Stat::GunReloadPct => self.gun_reload_pct = self.gun_reload_pct * p / 100,
                Stat::CanisterPct => self.canister_pct = self.canister_pct * p / 100,
                Stat::SupplyRangePct => self.supply_range_m = self.supply_range_m * p / 100,
                Stat::ForagePct => self.forage_pct = self.forage_pct * p / 100,
                Stat::DrillPct => self.drill_pct = self.drill_pct * p / 100,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadoutError {
    Unknown(String),
    MissingPrerequisite { doctrine: &'static str, requires: &'static str },
    OverBudget { cost: u32, budget: u32 },
}

/// The doctrines one army has taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loadout {
    pub picked: Vec<&'static str>,
}

impl Loadout {
    /// Build and validate a loadout from doctrine ids against a point budget.
    pub fn new(ids: &[&str], budget: u32) -> Result<Loadout, LoadoutError> {
        let mut picked = Vec::new();
        for id in ids {
            let d = doctrine(id).ok_or_else(|| LoadoutError::Unknown(id.to_string()))?;
            if !picked.contains(&d.id) {
                picked.push(d.id);
            }
        }
        for id in &picked {
            let d = doctrine(id).expect("validated");
            for r in d.requires {
                if !picked.contains(r) {
                    return Err(LoadoutError::MissingPrerequisite { doctrine: d.id, requires: r });
                }
            }
        }
        let cost: u32 = picked.iter().map(|id| doctrine(id).expect("validated").cost).sum();
        if cost > budget {
            return Err(LoadoutError::OverBudget { cost, budget });
        }
        Ok(Loadout { picked })
    }

    /// Take one more doctrine (campaign progression: points are the
    /// campaign's business; this checks the tree).
    pub fn adopt(&mut self, id: &str) -> Result<(), LoadoutError> {
        let d = doctrine(id).ok_or_else(|| LoadoutError::Unknown(id.to_string()))?;
        if self.picked.contains(&d.id) {
            return Ok(());
        }
        if let Some(r) = d.requires.iter().find(|r| !self.picked.contains(r)) {
            return Err(LoadoutError::MissingPrerequisite { doctrine: d.id, requires: r });
        }
        self.picked.push(d.id);
        Ok(())
    }

    /// Doctrines this army could take next (prerequisites met, not yet
    /// taken, and doing something in the sim today).
    pub fn available(&self) -> Vec<&'static Doctrine> {
        DOCTRINES
            .iter()
            .filter(|d| d.implemented() && !self.picked.contains(&d.id) && d.requires.iter().all(|r| self.picked.contains(r)))
            .collect()
    }

    /// Effective rules: baseline plus every picked doctrine, applied in tree order.
    pub fn rules(&self) -> Rules {
        let mut r = Rules::baseline();
        for d in DOCTRINES.iter().filter(|d| self.picked.contains(&d.id)) {
            for &e in d.effects {
                r.apply(e);
            }
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_is_well_formed() {
        for d in DOCTRINES {
            for r in d.requires {
                let pos_req = DOCTRINES.iter().position(|x| x.id == *r).expect("prerequisite exists");
                let pos = DOCTRINES.iter().position(|x| x.id == d.id).unwrap();
                assert!(pos_req < pos, "{} must come after its prerequisite {}", d.id, r);
            }
            assert_eq!(DOCTRINES.iter().filter(|x| x.id == d.id).count(), 1, "duplicate id {}", d.id);
        }
    }

    #[test]
    fn prerequisites_are_enforced() {
        assert_eq!(
            Loadout::new(&["drill_two_rank"], 10),
            Err(LoadoutError::MissingPrerequisite { doctrine: "drill_two_rank", requires: "drill_quickstep" })
        );
        assert!(Loadout::new(&["drill_quickstep", "drill_two_rank"], 10).is_ok());
    }

    #[test]
    fn budget_is_enforced() {
        assert!(matches!(Loadout::new(&["staff_corps", "art_horse"], 4), Err(LoadoutError::OverBudget { .. })));
    }

    #[test]
    fn effects_change_physical_numbers() {
        let base = Rules::baseline();
        let r = Loadout::new(&["drill_quickstep", "drill_two_rank", "eng_sappers", "eng_redoubts"], 10).unwrap().rules();
        assert_eq!(r.ranks, 2);
        assert!(r.pace_column > base.pace_column);
        assert_eq!(r.change_line_column_s, 72);
        assert_eq!(r.man_hours(WorkKind::Redoubt), 1_680);
        assert!(r.can_build(WorkKind::Redoubt));
        assert!(!base.can_build(WorkKind::Redoubt));
    }

    #[test]
    fn order_of_picking_does_not_matter() {
        let a = Loadout::new(&["wpn_better_locks", "wpn_cartridges", "eng_sappers"], 10).unwrap().rules();
        let b = Loadout::new(&["eng_sappers", "wpn_cartridges", "wpn_better_locks"], 10).unwrap().rules();
        assert_eq!(a, b);
    }
}
