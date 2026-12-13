//! Ridgeline simulation core.
//!
//! Pure, deterministic, headless. One world clock; 1 tick = 0.25 s; metres and
//! men at 1:1. Bevy never writes here: the game reads state and sends
//! [`Command`]s, which are applied at tick boundaries and logged for replay.
//!
//! Tick pipeline (fixed order, see ARCHITECTURE.md):
//! `formation → fire → morale → battalion movement → works → soldiers`.
//! Perception and command slot in ahead of fire in M3.

use rl_core::{Fx, ONE, Rng, StateHasher, Stream, V2, ZERO, fx, fxi, stream_seed};
use rl_rules::{Loadout, Rules, Unlock, WorkKind};
use rl_world::{Ground, World};
use std::sync::Arc;

pub mod artillery;
pub mod campaign;
pub mod politics;
pub mod combat;
pub mod custom;
pub mod dispatch;
pub mod drill;
pub mod command;
pub mod formation;
pub mod march;
pub mod oob;
pub mod replay;
pub mod marshal;
pub mod roads;
pub mod save;
pub mod scenario;
pub mod smoke;
pub mod trial;
pub mod training;
pub mod pathing;
pub(crate) mod crowd;
pub mod weather;
pub mod will;
pub mod operational;
pub mod logistics;
pub mod prof;
pub mod testkit;
pub use combat::Morale;
pub use command::{Contact, Courier, Directive, Intent, Officer};
pub use formation::{Formation, SlotParams};
pub use drill::{Drill, FireControl, FireMode};

pub const TICKS_PER_SEC: i64 = 4;
/// Works can be laid out this far from one of the side's units, metres.
pub const WORK_REACH_M: i64 = 1000;

pub fn dt() -> Fx {
    fx(1, TICKS_PER_SEC)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    French,
    Allied,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::French, Side::Allied];
    pub fn idx(self) -> usize {
        self as usize
    }
    pub fn foe(self) -> Side {
        match self {
            Side::French => Side::Allied,
            Side::Allied => Side::French,
        }
    }
}

/// How each side did its damage: men struck by the shooter's arm
/// (`Arm as usize`), and enemy battalions broken by shock or by fire
/// (fire, threat and losses wearing resolve away).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub kills: [[u32; 3]; 2],
    pub routs_shock: [u32; 2],
    pub routs_fire: [u32; 2],
    /// M11: enemy men struck by skirmishers beyond musket range, and enemy
    /// battalions broken by a cavalry charge.
    pub screen_hits: [u32; 2],
    pub routs_horse: [u32; 2],
}

/// The arm of service of a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Arm {
    Infantry,
    Cavalry,
    Artillery,
}

impl Arm {
    /// Half-width and half-height (metres) of one man, or one horse and rider,
    /// as a target. A horse is wider and taller than a man on foot.
    pub fn body(self) -> (Fx, Fx) {
        match self {
            Arm::Cavalry => (fx(5, 10), fx(12, 10)),
            _ => (fx(3, 10), fx(85, 100)),
        }
    }

    /// Speed factor a charge of this arm brings to shock.
    pub fn charge_speed(self) -> Fx {
        match self {
            Arm::Infantry => ONE,
            Arm::Cavalry => fx(15, 10),
            Arm::Artillery => ZERO,
        }
    }
}

/// One side's army-wide state: its doctrines and the rules they produce.
#[derive(Clone, Debug)]
pub struct Army {
    pub name: String,
    pub loadout: Loadout,
    pub rules: Rules,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoldierState {
    Ok,
    Down,
    /// Fell out on the march (campaign straggling): not on the field at all.
    Gone,
}

/// Struct-of-arrays soldier store: 100k+ men stay cache friendly.
#[derive(Clone, Debug, Default)]
pub struct Soldiers {
    pub pos: Vec<V2>,
    pub facing: Vec<V2>,
    pub bn: Vec<u32>,
    /// Index of this man's slot within his battalion's formation.
    pub slot: Vec<u32>,
    pub state: Vec<SoldierState>,
    /// Personal step-length variation, per mille (950..1050).
    pub stride: Vec<i32>,
    /// Cartridges left.
    pub ammo: Vec<u16>,
    /// Ticks until loaded.
    pub reload: Vec<u16>,
    /// Tick of this man's last shot (u64::MAX: never). For muzzle flashes.
    pub fired: Vec<u64>,
}

impl Soldiers {
    pub fn len(&self) -> usize {
        self.pos.len()
    }
    pub fn is_empty(&self) -> bool {
        self.pos.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct Battalion {
    pub id: u32,
    pub side: Side,
    pub kind: Arm,
    pub name: String,
    pub formation: Formation,
    /// Formation being formed and the ticks left in the manoeuvre.
    pub changing: Option<(Formation, u32)>,
    pub slots: SlotParams,
    pub pos: V2,
    pub facing: V2,
    pub dest: Option<V2>,
    /// Work this battalion has been told to dig.
    pub task: Option<u32>,
    /// First soldier index and count (soldiers of a battalion are contiguous).
    pub first: u32,
    pub men: u32,
    /// Order in the ranks, 0..1. Drives slot error and falls under fire.
    pub cohesion: Fx,
    /// Willingness to stay, 0..1. The main morale state.
    pub resolve: Fx,
    pub morale: Morale,
    /// Smoothed incoming fire per man.
    pub suppression: Fx,
    /// Experience and spirit, ~0.7..1.3: divides the stress it takes.
    pub quality: Fx,
    pub target: Option<u32>,
    pub alive: u32,
    /// Fire received this tick (cleared by the morale step).
    pub shots_in: u32,
    pub hits_in: u32,
    /// Tick of the last shot fired by anyone in the battalion.
    pub volley_tick: u64,
    /// No new shock test before this tick (a charge takes time to re-form).
    pub shock_ready: u64,
    pub shocks_lost: u32,
    pub charge: Option<Charge>,
    /// Tick this unit last came under fire.
    pub last_fire_in: u64,
    /// Mean cover of the works its men stand behind (re-measured every 4 s).
    pub shelter: Fx,
    /// Far from the enemy: men not stepped one by one (see `march`).
    pub aggregated: bool,
    /// In column on a road.
    pub road: Option<Box<march::RoadMarch>>,
    /// On reaching its destination, face this way and form line.
    pub arrive: Option<V2>,
    /// Campaign: 0..1, how hungry the men are; whether in reach of supply.
    pub hunger: Fx,
    pub supplied: bool,
    /// M9: the corps the battalion belongs to (0 for the first, or only, one).
    pub corps: u8,
    /// How its officers control its fire, and where it is in the volley cycle.
    pub fire: FireControl,
    /// Men standing when the ranks last closed (see `drill::close_ranks`).
    pub closed: u32,
    /// Waypoints round deep water before `dest` (see `pathing`); empty when
    /// the way is straight.
    pub path: Vec<V2>,
    /// The destination `path` was planned for.
    pub path_for: Option<V2>,
    /// Ticks this unit has spent working its way round friends without a
    /// clear road; past a minute it presses on through them.
    pub jam: u32,
}

/// A field work: placed as a blueprint, built by labour.
#[derive(Clone, Debug)]
pub struct Work {
    pub id: u32,
    pub side: Side,
    pub kind: WorkKind,
    pub pos: V2,
    /// Direction the work faces (toward the enemy).
    pub facing: V2,
    pub done_mh: Fx,
    pub need_mh: Fx,
}

impl Work {
    /// 0..1 completion.
    pub fn progress(&self) -> Fx {
        (self.done_mh / self.need_mh.max(ONE)).min(ONE)
    }
    pub fn complete(&self) -> bool {
        self.done_mh >= self.need_mh
    }
    /// Cover it gives now: a half-built redoubt gives half cover.
    pub fn cover(&self) -> Fx {
        self.kind.cover() * self.progress()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    MoveTo { bn: u32, to: V2 },
    Halt { bn: u32 },
    SetFormation { bn: u32, formation: Formation },
    /// Place a blueprint. The work exists at 0% until someone digs it.
    PlaceWork { side: Side, kind: WorkKind, pos: V2, facing: V2 },
    /// March a battalion to a work and dig until it is complete.
    Dig { bn: u32, work: u32 },
    /// Cavalry: work round to the target's weakest face, then charge home.
    Charge { bn: u32, target: u32 },
    /// Order from headquarters: spoken within earshot, else a courier rides.
    Send { side: Side, bn: u32, directive: Directive },
    /// Give an officer an intent; his brain turns it into orders.
    SetIntent { officer: u32, intent: Intent },
    /// March by road to the road nearest `to`, then leave the road, go to
    /// `spot` and form line facing `facing`. Far from the enemy the unit
    /// marches as a column aggregate; near it, straight across country.
    RoadMarch { bn: u32, to: V2, spot: V2, facing: V2 },
    /// Campaign: start a building in a town the side holds.
    Build { side: Side, town: u32, building: campaign::Building },
    /// Campaign: raise a regiment of `kind` at a town the side holds.
    Raise { side: Side, town: u32, kind: Arm },
    /// Campaign: spend doctrine points on `DOCTRINES[doctrine]`.
    Adopt { side: Side, doctrine: u8 },
    /// M7: draw the flank company of each listed battalion (up to six;
    /// `u32::MAX` ends the list) into one combined elite battalion.
    FormElites { side: Side, from: [u32; 6] },
    /// M7: dress a battalion: coat, facings and headgear.
    Dress { bn: u32, coat: custom::Rgb, facings: custom::Rgb, headgear: custom::Headgear },
    /// M9: march (or stop marching) at the forced pace.
    ForcedMarch { bn: u32, on: bool },
    /// M9: fill a battalion's packs with four days' bread (in supply only).
    IssueBread { bn: u32 },
    /// M9: send a train's camp followers away.
    CutFollowers { side: Side, train: u32 },
    /// Fire at will, by battalion volley, or by rank.
    SetFire { bn: u32, mode: FireMode },
    /// M14: answer a demand from the government or a patron's mission.
    Answer { side: Side, task: u32, reply: politics::Reply },
    /// The training ground's practice tools: spawn units, set the hour or
    /// the sky, refill or remove a unit. Only on the training ground.
    Practice(training::Practice),
}

/// What struck where (see [`Sim::impacts`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpactKind {
    /// A round shot's first graze: earth thrown up in a fountain.
    Graze,
    /// A ricochet striking the ground again, smaller each time.
    Bounce,
    /// Canister: a cone of balls kicking up the ground round the target.
    Canister,
    /// A musket ball striking the ground (a sample of the misses).
    Ball,
    /// A man struck down.
    Hit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Impact {
    /// Tick the shot was fired.
    pub tick: u64,
    pub kind: ImpactKind,
    /// Where it was fired from and where it struck.
    pub from: V2,
    pub at: V2,
}

/// Impacts older than this many ticks are dropped.
pub const IMPACT_TTL: u64 = 12 * TICKS_PER_SEC as u64;
/// At most this many impacts are kept.
pub const IMPACT_CAP: usize = 6000;

/// A cavalry charge in progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Charge {
    pub target: u32,
    /// Direction from the target to the start line of the charge.
    pub approach: V2,
    pub galloping: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    NoSuchUnit,
    NoSuchWork,
    /// The army lacks the doctrine that unlocks this work.
    Locked,
    /// Works cannot go in water or marsh.
    BadGround,
    NotYours,
    /// Only cavalry charge, and only at an enemy.
    CannotCharge,
    NoSuchOfficer,
    /// Campaign commands outside a campaign.
    NoCampaign,
    NoSuchTown,
    CannotAfford,
    /// Already built, building, or adopted.
    Busy,
    /// A work placed out of reach of the side's troops.
    TooFar,
    /// M14: no such demand or mission.
    NoSuchTask,
    /// Practice tools work only on the training ground.
    NotTraining,
}

#[derive(Clone, Debug)]
pub struct ClockParams {
    /// Seconds after midnight when the scenario starts.
    pub start_s: i64,
    pub day_of_year: u16,
    /// Latitude in hundredths of a degree (50.68 N = 5068).
    pub latitude_e2: i32,
}

#[derive(Clone)]
pub struct Sim {
    pub world: Arc<World>,
    pub tick: u64,
    pub clock: ClockParams,
    pub armies: [Army; 2],
    pub bns: Vec<Battalion>,
    pub soldiers: Soldiers,
    pub works: Vec<Work>,
    /// Every accepted command, with the tick it took effect: the replay.
    pub log: Vec<(u64, Command)>,
    /// Running totals per side (index by `Side::idx`): balls fired, men struck.
    pub shots: [u64; 2],
    pub hits: [u64; 2],
    pub officers: Vec<Officer>,
    pub couriers: Vec<Courier>,
    /// What each side's headquarters believes about the enemy.
    pub belief: [Vec<Contact>; 2],
    /// Reports on the road: (side, arrival tick, contact).
    pub reports: Vec<(Side, u64, Contact)>,
    pub delivered: u64,
    pub captured: u64,
    /// M9: columns that took another road round a jam.
    pub rerouted: u64,
    /// Seed for this battle's RNG streams (defaults to the world seed).
    pub seed: u64,
    /// The road network, as a graph.
    pub roads: Arc<roads::RoadNet>,
    /// Sim level of detail: aggregate units far from the enemy. Off in the
    /// small tactical test scenarios, where every man always matters.
    pub lod: bool,
    /// M9: ticks the current step covers (1, or `OP_TICKS` on a quiet day).
    pub(crate) op_k: i64,
    /// M9: baggage trains, bread, shoes, teams and stragglers.
    pub logistics: logistics::Logistics,
    /// M9: allow quiet minute-long steps (on by default; tests turn it off
    /// to compare against tick-by-tick).
    pub op_step: bool,
    /// Powder smoke over the field, drifting with the wind.
    pub smoke: smoke::SmokeField,
    /// How each side has done its damage.
    pub tally: Tally,
    /// The campaign layer, when this sim is a campaign.
    pub campaign: Option<campaign::Campaign>,
    /// terrain: sky, temperature, mud, snow and floods (see `weather.rs`).
    pub weather: weather::Weather,
    /// S2: each side's army will in the battle being fought, and how every
    /// battle so far ended.
    pub will: will::ArmyWill,
    /// M7: nations, uniforms, officer traits and elite companies.
    pub custom: custom::Custom,
    /// M8: a marshal's orders riding to his units.
    pub dispatch: dispatch::Dispatches,
    /// The training ground's dummies and drill, when this sim is a drill.
    pub training: Option<training::Training>,
    /// Where shot struck in the last few seconds: for the renderer and the
    /// sound only (not hashed, not saved; nothing in the sim reads it).
    pub impacts: Vec<Impact>,
    drill_rng: Rng,
    fire_rng: Rng,
    morale_rng: Rng,
    command_rng: Rng,
    /// Each battalion's slot offsets for its formation, so the soldier step
    /// need not work them out for every man every tick. Derived data: not
    /// hashed, rebuilt whenever the formation or slot shape differs.
    slot_cache: Vec<SlotCache>,
    /// Whether deep water lies within each battalion's reach (see
    /// `pathing`), re-measured every 4 s. Derived data: not hashed.
    wet_cache: Vec<bool>,
}

/// Slot offsets `(right, forward)` for one battalion's formation and shape.
#[derive(Clone, Debug, Default)]
struct SlotCache {
    key: Option<(Formation, SlotParams)>,
    offsets: Vec<(Fx, Fx)>,
}

impl Sim {
    pub fn new(world: Arc<World>, clock: ClockParams, armies: [Army; 2]) -> Sim {
        let seed = world.params.seed;
        let smoke = smoke::SmokeField::new(world.battle_site().0, seed);
        let roads = Arc::new(roads::RoadNet::build(&world));
        Sim {
            slot_cache: Vec::new(),
            wet_cache: Vec::new(),
            roads,
            lod: false,
            op_k: 1,
            logistics: logistics::Logistics::default(),
            op_step: true,
            smoke,
            tally: Tally::default(),
            campaign: None,
            weather: weather::Weather::fixed(seed),
            will: will::ArmyWill::default(),
            custom: custom::Custom::default(),
            dispatch: dispatch::Dispatches::default(),
            training: None,
            impacts: Vec::new(),
            world,
            tick: 0,
            clock,
            armies,
            bns: Vec::new(),
            soldiers: Soldiers::default(),
            works: Vec::new(),
            log: Vec::new(),
            shots: [0; 2],
            hits: [0; 2],
            officers: Vec::new(),
            couriers: Vec::new(),
            belief: [Vec::new(), Vec::new()],
            reports: Vec::new(),
            delivered: 0,
            captured: 0,
            rerouted: 0,
            seed,
            drill_rng: Rng::new(stream_seed(seed, Stream::Drill, 0)),
            fire_rng: Rng::new(stream_seed(seed, Stream::Fire, 0)),
            morale_rng: Rng::new(stream_seed(seed, Stream::Morale, 0)),
            command_rng: Rng::new(stream_seed(seed, Stream::Command, 0)),
        }
    }

    /// Same world, different battle: reseed every stream. Call before adding units.
    pub fn with_seed(mut self, seed: u64) -> Sim {
        self.seed = seed;
        self.drill_rng = Rng::new(stream_seed(seed, Stream::Drill, 0));
        self.fire_rng = Rng::new(stream_seed(seed, Stream::Fire, 0));
        self.morale_rng = Rng::new(stream_seed(seed, Stream::Morale, 0));
        self.command_rng = Rng::new(stream_seed(seed, Stream::Command, 0));
        self.smoke = smoke::SmokeField::new(self.world.battle_site().0, seed);
        // terrain: a fixed sky stays fixed; a changing one is re-rolled for the new seed.
        if self.weather.dynamic {
            self.enable_weather(None);
        }
        self
    }

    /// terrain: let the weather change with the hours, starting from what the
    /// season makes likely (`None`), or hold a named sky (`Some`). Call before
    /// the first step; scenarios built for measurement leave the default, a
    /// still summer day.
    pub fn enable_weather(&mut self, sky: Option<weather::Sky>) {
        let h: i64 = self.world.height_at(self.world.battle_site().0).to_num();
        // history: a warmer or colder island (the player's climate slider)
        // reads as the battle standing that much lower or higher.
        let h = h - self.world.climate.temp_offset_c10 as i64 * 1_000 / 65;
        let hour = self.clock.start_s / 3600 % 24;
        let (day, lat) = (self.clock.day_of_year, self.clock.latitude_e2);
        self.weather = match sky {
            None => weather::Weather::dynamic(self.seed, day, lat, h, hour),
            Some(k) => weather::Weather::preset(self.seed, k, day, lat, h, hour),
        };
    }

    /// terrain: the ground as the weather has left it.
    pub fn conditions(&self) -> rl_world::Conditions {
        self.weather.conditions()
    }

    pub fn rules(&self, side: Side) -> &Rules {
        &self.armies[side.idx()].rules
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_battalion(
        &mut self,
        side: Side,
        name: &str,
        pos: V2,
        facing: V2,
        formation: Formation,
        companies: u32,
        per_company: u32,
    ) -> u32 {
        self.add_unit(side, Arm::Infantry, name, pos, facing, formation, companies, per_company)
    }

    /// Add a unit of any arm. For artillery, `companies` is guns and
    /// `per_company` the crew of each; for cavalry, squadrons and troopers.
    #[allow(clippy::too_many_arguments)]
    pub fn add_unit(
        &mut self,
        side: Side,
        kind: Arm,
        name: &str,
        pos: V2,
        facing: V2,
        formation: Formation,
        companies: u32,
        per_company: u32,
    ) -> u32 {
        let id = self.bns.len() as u32;
        if id == 0 {
            // The smoke grid sits over the first unit placed: the battle.
            self.smoke.recentre(pos);
        }
        let men = companies * per_company;
        let first = self.soldiers.len() as u32;
        let slots = match kind {
            Arm::Infantry => SlotParams::new(self.rules(side), companies, per_company),
            Arm::Cavalry => artillery::cavalry_slots(companies, per_company),
            Arm::Artillery => artillery::battery_slots(companies, per_company),
        };
        let facing = facing.norm();
        for s in 0..men {
            let (r, f) = slots.slot(formation, s);
            self.soldiers.pos.push(pos + V2::local_to_world(facing, r, f));
            self.soldiers.facing.push(facing);
            self.soldiers.bn.push(id);
            self.soldiers.slot.push(s);
            self.soldiers.state.push(SoldierState::Ok);
            self.soldiers.stride.push(950 + self.drill_rng.below(101) as i32);
            let ammo = match kind {
                Arm::Artillery if s % per_company == 0 => artillery::GUN_ROUNDS,
                Arm::Infantry => self.armies[side.idx()].rules.cartridges as u16,
                _ => 0,
            };
            self.soldiers.ammo.push(ammo);
            self.soldiers.reload.push(0);
            self.soldiers.fired.push(u64::MAX);
        }
        let quality = fx(7, 10) + self.morale_rng.unit() * fx(6, 10);
        self.bns.push(Battalion {
            id,
            side,
            kind,
            name: name.to_string(),
            formation,
            changing: None,
            slots,
            pos,
            facing,
            dest: None,
            task: None,
            first,
            men,
            cohesion: fx(9, 10),
            resolve: ONE,
            morale: Morale::Steady,
            suppression: ZERO,
            quality,
            target: None,
            alive: men,
            shots_in: 0,
            hits_in: 0,
            volley_tick: u64::MAX,
            shock_ready: 0,
            shocks_lost: 0,
            charge: None,
            last_fire_in: 0,
            shelter: ZERO,
            aggregated: false,
            road: None,
            arrive: None,
            hunger: ZERO,
            supplied: true,
            corps: 0,
            fire: FireControl { fired: u64::MAX, ..FireControl::default() },
            closed: men,
            path: Vec::new(),
            path_for: None,
            jam: 0,
        });
        id
    }

    /// Validate and apply a command at the current tick. Only accepted
    /// commands are logged, so a replay never re-validates.
    pub fn apply(&mut self, cmd: Command) -> Result<(), Rejection> {
        self.check(cmd)?;
        self.log.push((self.tick, cmd));
        self.exec(cmd);
        Ok(())
    }

    /// The side a command acts for, when it names one or acts on a unit,
    /// officer or work of one side.
    pub fn owner(&self, cmd: Command) -> Option<Side> {
        let bn = |b: u32| self.bns.get(b as usize).map(|b| b.side);
        match cmd {
            Command::MoveTo { bn: b, .. }
            | Command::Halt { bn: b }
            | Command::SetFormation { bn: b, .. }
            | Command::RoadMarch { bn: b, .. }
            | Command::Charge { bn: b, .. }
            | Command::Dig { bn: b, .. } => bn(b),
            Command::SetIntent { officer, .. } => self.officers.get(officer as usize).map(|o| o.side),
            Command::PlaceWork { side, .. }
            | Command::Send { side, .. }
            | Command::Build { side, .. }
            | Command::Raise { side, .. }
            | Command::Adopt { side, .. }
            | Command::FormElites { side, .. } => Some(side),
            Command::Dress { bn: b, .. } | Command::ForcedMarch { bn: b, .. } | Command::IssueBread { bn: b } | Command::SetFire { bn: b, .. } => bn(b),
            Command::CutFollowers { side, .. } | Command::Answer { side, .. } => Some(side),
            Command::Practice(_) => None,
        }
    }

    /// Apply a command for a player: refused with `NotYours` unless it acts
    /// for `side`. Clients (and, later, lockstep peers) go through this; the
    /// log stays a list of commands every peer can re-check.
    pub fn apply_as(&mut self, side: Side, cmd: Command) -> Result<(), Rejection> {
        if self.owner(cmd).is_some_and(|s| s != side) {
            return Err(Rejection::NotYours);
        }
        self.apply(cmd)
    }

    fn check(&self, cmd: Command) -> Result<(), Rejection> {
        let bn_ok = |bn: u32| if (bn as usize) < self.bns.len() { Ok(()) } else { Err(Rejection::NoSuchUnit) };
        match cmd {
            Command::MoveTo { bn, .. } | Command::Halt { bn } | Command::SetFormation { bn, .. } | Command::RoadMarch { bn, .. } | Command::SetFire { bn, .. } => bn_ok(bn),
            Command::PlaceWork { side, kind, pos, .. } => {
                if !self.rules(side).can_build(kind) {
                    return Err(Rejection::Locked);
                }
                // Works are laid out by men on the spot: within a kilometre
                // of one of the side's units.
                if !self.bns.iter().any(|b| b.side == side && b.alive > 0 && b.pos.dist(pos) < fxi(WORK_REACH_M)) {
                    return Err(Rejection::TooFar);
                }
                match self.world.ground_at(pos) {
                    Ground::Sea | Ground::River | Ground::Marsh | Ground::Lake | Ground::Swamp | Ground::Bridge | Ground::Ford => {
                        Err(Rejection::BadGround)
                    }
                    _ => Ok(()),
                }
            }
            Command::Charge { bn, target } => {
                bn_ok(bn)?;
                bn_ok(target)?;
                let (a, d) = (&self.bns[bn as usize], &self.bns[target as usize]);
                if a.kind != Arm::Cavalry || a.side == d.side { Err(Rejection::CannotCharge) } else { Ok(()) }
            }
            Command::Send { side, bn, directive } => {
                bn_ok(bn)?;
                if self.bns[bn as usize].side != side {
                    return Err(Rejection::NotYours);
                }
                let inner = match directive {
                    Directive::Move(to) => Command::MoveTo { bn, to },
                    Directive::Halt => Command::Halt { bn },
                    Directive::Form(formation) => Command::SetFormation { bn, formation },
                    Directive::Charge(target) => Command::Charge { bn, target },
                    Directive::Dig(work) => Command::Dig { bn, work },
                };
                self.check(inner)
            }
            Command::SetIntent { officer, .. } => {
                if (officer as usize) < self.officers.len() { Ok(()) } else { Err(Rejection::NoSuchOfficer) }
            }
            Command::Dig { bn, work } => {
                bn_ok(bn)?;
                let w = self.works.get(work as usize).ok_or(Rejection::NoSuchWork)?;
                if w.side != self.bns[bn as usize].side { Err(Rejection::NotYours) } else { Ok(()) }
            }
            Command::Build { .. } | Command::Raise { .. } | Command::Adopt { .. } => self.check_campaign(cmd),
            Command::FormElites { side, from } => {
                let ok = from
                    .iter()
                    .filter(|&&p| p != u32::MAX)
                    .filter(|&&p| {
                        self.bns.get(p as usize).is_some_and(|b| {
                            b.side == side && b.kind == Arm::Infantry && b.alive > 0 && b.slots.companies > 2 && !b.aggregated && b.road.is_none()
                        })
                    })
                    .count();
                if ok >= 2 { Ok(()) } else { Err(Rejection::NoSuchUnit) }
            }
            Command::Dress { bn, .. } => {
                bn_ok(bn)?;
                if self.custom.dressed { Ok(()) } else { Err(Rejection::Locked) }
            }
            Command::ForcedMarch { bn, .. } => {
                bn_ok(bn)?;
                if self.logistics.enabled { Ok(()) } else { Err(Rejection::Locked) }
            }
            Command::IssueBread { bn } => {
                bn_ok(bn)?;
                if self.can_issue_bread(bn) { Ok(()) } else { Err(Rejection::Locked) }
            }
            Command::Answer { side, task, reply } => self.check_answer(side, task, reply),
            Command::Practice(p) => self.check_practice(p),
            Command::CutFollowers { side, train } => match self.logistics.trains.get(train as usize) {
                Some(t) if t.side == side && t.followers && !t.taken => Ok(()),
                _ => Err(Rejection::Locked),
            },
        }
    }

    fn exec(&mut self, cmd: Command) {
        match cmd {
            Command::MoveTo { bn, to } => {
                let b = &mut self.bns[bn as usize];
                b.dest = Some(to);
                b.task = None;
                b.charge = None;
                b.road = None;
                b.arrive = None;
            }
            Command::Halt { bn } => {
                let b = &mut self.bns[bn as usize];
                b.dest = None;
                b.task = None;
                b.charge = None;
                b.road = None;
                b.arrive = None;
            }
            Command::RoadMarch { bn, to, spot, facing } => self.begin_road_march(bn, to, spot, facing),
            Command::Send { side, bn, directive } => {
                let from = self.hq_pos(side);
                self.dispatch(side, from, bn, directive);
            }
            Command::SetIntent { officer, intent } => self.set_intent(officer, intent),
            Command::Charge { bn, target } => {
                let approach = self.weakest_face(target as usize, self.bns[bn as usize].pos);
                let b = &mut self.bns[bn as usize];
                b.task = None;
                b.charge = Some(Charge { target, approach, galloping: false });
            }
            Command::SetFormation { bn, formation } => {
                let from = self.bns[bn as usize].formation;
                if from != formation {
                    let secs = formation::change_seconds(self.rules(self.bns[bn as usize].side), from, formation);
                    self.bns[bn as usize].changing = Some((formation, (secs * TICKS_PER_SEC) as u32));
                }
            }
            Command::PlaceWork { side, kind, pos, facing } => {
                let need = fxi(self.rules(side).man_hours(kind));
                let id = self.works.len() as u32;
                self.works.push(Work { id, side, kind, pos, facing: facing.norm(), done_mh: ZERO, need_mh: need });
            }
            Command::Build { .. } | Command::Raise { .. } | Command::Adopt { .. } => self.exec_campaign(cmd),
            Command::FormElites { side, from } => {
                let parents: Vec<u32> = from.iter().copied().filter(|&p| p != u32::MAX).collect();
                let n = self.custom.elites.iter().filter(|(e, _)| self.bns[*e as usize].side == side).count() + 1;
                let name = format!("{} Combined Grenadiers", ordinal(n));
                self.form_elites(side, &parents, &name);
            }
            Command::ForcedMarch { bn, on } => {
                self.sync_logistics();
                self.logistics.forced[bn as usize] = on;
            }
            Command::IssueBread { bn } => self.issue_bread(bn),
            Command::SetFire { bn, mode } => {
                let fc = &mut self.bns[bn as usize].fire;
                fc.mode = mode;
                fc.stage = drill::Stage::Loading;
                fc.until = 0;
                fc.rank = 0;
            }
            Command::CutFollowers { train, .. } => self.logistics.trains[train as usize].followers = false,
            Command::Answer { side, task, reply } => self.exec_answer(side, task, reply),
            Command::Practice(p) => self.exec_practice(p),
            Command::Dress { bn, coat, facings, headgear } => {
                if let Some(u) = self.custom.uniforms.get_mut(bn as usize) {
                    u.coat = coat;
                    u.facings = facings;
                    u.headgear = headgear;
                }
            }
            Command::Dig { bn, work } => {
                let w = &self.works[work as usize];
                // Dig from just behind the work, facing the same way.
                let spot = w.pos - w.facing.scale(fxi(8));
                let b = &mut self.bns[bn as usize];
                b.dest = Some(spot);
                b.task = Some(work);
            }
        }
    }

    pub fn step(&mut self) {
        // M9: on a quiet campaign day one step covers a whole minute.
        let k = if self.quiet() { operational::OP_TICKS } else { 1 };
        prof::step(k != 1);
        self.op_k = k as i64;
        // terrain: the sky and the ground first, so every system sees this tick's weather.
        // Hour of the day: the clock runs on past 24 h in a campaign.
        let hour = self.time_of_day_s() / 3600 % 24;
        phase!(0, for t in 0..k {
            self.weather.step(self.tick + t, hour);
        });
        phase!(1, self.campaign_step());
        phase!(2, self.report_step());
        phase!(3, self.officer_step());
        phase!(4, self.courier_step());
        phase!(5, self.dispatch_step());
        phase!(6, self.custom_step());
        phase!(7, self.formation_step());
        // On a quiet campaign day every unit is a column aggregate: no one
        // can shoot, charge or be frightened, so skip the battle systems.
        // M9: a quiet minute has no one in reach of the enemy.
        if k == 1 && (!self.lod || self.bns.iter().any(|b| !b.aggregated && b.alive > 0)) {
            phase!(8, self.fire_step());
            phase!(9, self.shock_step());
            phase!(10, {
                self.morale_step();
                self.close_ranks_step();
            });
        }
        phase!(11, self.will_step());
        phase!(12, self.march_step());
        phase!(13, self.train_step());
        phase!(14, self.battalion_move_step());
        phase!(15, self.works_step());
        if k == 1 {
            phase!(16, self.soldier_step());
            phase!(17, self.smoke_step());
        } else {
            phase!(17, self.place_men());
        }
        self.tick += k;
        self.op_k = 1;
    }

    /// Formation changes are manoeuvres: men walk to new slots while the
    /// battalion halts.
    fn formation_step(&mut self) {
        let recovery = [self.armies[0].rules.cohesion_recovery, self.armies[1].rules.cohesion_recovery];
        let dtk = self.dtk();
        let mut reformed = Vec::new();
        for b in &mut self.bns {
            if let Some((f, left)) = b.changing {
                if b.formation != f {
                    b.formation = f;
                    b.cohesion = (b.cohesion - fx(15, 100)).max(fx(3, 10));
                    // Men who have lost comrades close up in the new shape.
                    if b.alive < b.men && b.kind != Arm::Artillery {
                        reformed.push(b.id as usize);
                    }
                }
                // M9: a quiet minute counts down a minute's drill.
                let k = self.op_k as u32;
                b.changing = if left <= k { None } else { Some((f, left - k)) };
            } else if b.dest.is_none() {
                b.cohesion = (b.cohesion + recovery[b.side.idx()] * dtk).min(fx(95, 100));
            }
        }
        for i in reformed {
            self.close_ranks(i);
        }
    }

    /// Steer charging cavalry: ride to the start line off the target's
    /// weakest face, then gallop home at whatever is there.
    fn charge_step(&mut self) {
        for i in 0..self.bns.len() {
            let Some(mut c) = self.bns[i].charge else { continue };
            let t = &self.bns[c.target as usize];
            if t.alive == 0 || t.morale == Morale::Routing || self.bns[i].morale >= Morale::Wavering {
                self.bns[i].charge = None;
                self.bns[i].dest = None;
                continue;
            }
            let tpos = t.pos;
            let start = tpos + c.approach.scale(fxi(140));
            let b = &mut self.bns[i];
            if !c.galloping && b.pos.dist(start) < fxi(25) {
                c.galloping = true;
            }
            // Gallop through the target's position: a charge does not stop short.
            b.dest = Some(if c.galloping { tpos - c.approach.scale(fxi(40)) } else { start });
            b.charge = Some(c);
        }
    }

    fn battalion_move_step(&mut self) {
        self.charge_step();
        // Routes round water, for every unit whose destination has changed.
        for i in 0..self.bns.len() {
            if self.bns[i].dest != self.bns[i].path_for {
                self.plan_route(i);
            }
        }
        let world = self.world.clone();
        let cond = self.weather.conditions();
        let paces = [&self.armies[0].rules, &self.armies[1].rules].map(|r| (r.pace_line, r.pace_column, r.pace_square));
        let approach_pct = [self.armies[0].rules.cav_approach_pct, self.armies[1].rules.cav_approach_pct];
        // M11: horse artillery trots with the cavalry.
        let gun_pace = [&self.armies[0].rules, &self.armies[1].rules]
            .map(|r| if r.has(Unlock::HorseArtillery) { fx(rl_rules::HORSE_GUN_PACE_DM, 10) } else { fx(8, 10) });
        let mut arrived = Vec::new();
        let (dtk, k) = (self.dtk(), self.op_k);
        // M9: forced marches, bare feet and gun teams set the pace.
        let march_k: Vec<Fx> = if self.logistics.enabled { (0..self.bns.len()).map(|i| self.march_k(i)).collect() } else { Vec::new() };
        // Where every formed unit stands, so friends give way to each other.
        let feet = crowd::feet(&self.bns);
        for b in &mut self.bns {
            if b.changing.is_some() {
                continue;
            }
            let Some(dest) = b.dest else { continue };
            // Round water: head for the next waypoint, then the destination.
            if let Some(&w) = b.path.first()
                && b.pos.dist(w) < pathing::waypoint_m()
            {
                b.path.remove(0);
            }
            let dest = b.path.first().copied().unwrap_or(dest);
            let to = dest - b.pos;
            if to.len() < fx(15, 10) && b.path.is_empty() {
                b.dest = None;
                if let Some(f) = b.arrive.take() {
                    b.facing = f;
                    arrived.push(b.id);
                }
                continue;
            }
            let want = to.norm();
            // Wheel toward the destination; a line wheels slowly.
            let turn = match b.formation {
                _ if b.kind == Arm::Cavalry => fx(25, 100),
                Formation::Line => fx(4, 100),
                Formation::Column => fx(16, 100),
                Formation::Square => fx(8, 100),
            };
            // M9: in a quiet minute the wheel is long done.
            b.facing = if k > 1 { want } else { (b.facing + (want - b.facing).scale(turn)).norm() };
            if b.facing.dot(want) < fx(7, 10) {
                continue; // still wheeling
            }
            let (pl, pc, ps) = paces[b.side.idx()];
            let base = match b.formation {
                _ if b.kind == Arm::Cavalry => match (b.morale, b.charge) {
                    (Morale::Routing, _) => fxi(6),
                    (_, Some(Charge { galloping: true, .. })) => fxi(8),
                    // M11: trained squadrons trot to the start line.
                    (_, Some(_)) => fx(35, 10) * fx(approach_pct[b.side.idx()], 100),
                    _ => fx(35, 10),
                },
                _ if b.kind == Arm::Artillery => gun_pace[b.side.idx()],
                _ if b.morale == Morale::Routing => pc * fx(13, 10),
                Formation::Line => pl,
                Formation::Column => pc,
                Formation::Square => ps,
            };
            // Even wading out of water a unit makes some way.
            // terrain: mud, snow and floods from the weather.
            let mut going = Fx::from_num(world.going_in(b.pos, &cond).max(10)) / fxi(100);
            if b.kind == Arm::Artillery && cond.mud_pct > 30 && world.road_class_at(b.pos) < 3 {
                // Guns sink to the axles off the metalled roads.
                going *= fx(7, 10);
            }
            let ahead = b.pos + want.scale(fxi(8));
            let grade = (world.height_at(ahead) - world.height_at(b.pos)) / fxi(8);
            let slope_k = (ONE - grade.max(ZERO) * fxi(3) - grade.min(ZERO).abs()).max(fx(3, 10));
            let lk = march_k.get(b.id as usize).copied().unwrap_or(ONE);
            let step = base * going * slope_k * dtk * lk;
            let mut next = b.pos.approach(dest, step);
            // Friends in the way: the oblique step round them, or a halt.
            if crowd::gives_way(b) {
                let (w, d) = b.slots.half_extent(b.formation);
                let wet = |p: V2| !b.aggregated && b.road.is_none() && pathing::deep_water(&world, p);
                let way = crowd::give_way(&feet, b.id as usize, b.side, b.pos, b.facing, w, d, dest, wet);
                b.jam = if way == crowd::Way::Ahead { 0 } else { b.jam + 1 };
                match way {
                    // Jammed a minute: press on through (a passage of lines).
                    _ if b.jam > crowd::JAM_TICKS => {}
                    crowd::Way::Ahead => {}
                    crowd::Way::Step(dir) => next = b.pos + dir.scale(step),
                    crowd::Way::Hold => continue,
                    crowd::Way::Halt => {
                        b.dest = None;
                        b.path.clear();
                        b.jam = 0;
                        if let Some(f) = b.arrive.take() {
                            b.facing = f;
                            arrived.push(b.id);
                        }
                        continue;
                    }
                }
            }
            // Never march from dry ground into deep water (aggregates and
            // road columns are abstract: the march module moves them).
            if !b.aggregated && b.road.is_none() && pathing::deep_water(&world, next) && !pathing::deep_water(&world, b.pos) {
                continue;
            }
            b.pos = next;
            if going < fx(8, 10) {
                b.cohesion = (b.cohesion - fx(k, 800)).max(fx(3, 10));
            }
        }
        // Arrived at the end of a march: deploy into line.
        for bn in arrived {
            self.exec(Command::SetFormation { bn, formation: Formation::Line });
        }
    }

    /// Labour: a halted battalion within 40 m of its work adds men × time.
    fn works_step(&mut self) {
        let per_tick = self.dtk() / fxi(3600);
        for b in &mut self.bns {
            let Some(wid) = b.task else { continue };
            if b.dest.is_some() || b.changing.is_some() {
                continue;
            }
            let w = &mut self.works[wid as usize];
            if b.pos.dist(w.pos) > fxi(40) {
                continue;
            }
            b.facing = w.facing;
            w.done_mh = (w.done_mh + fxi(b.men as i64) * per_tick).min(w.need_mh);
            if w.complete() {
                b.task = None;
            }
        }
    }

    fn soldier_step(&mut self) {
        let cond = self.weather.conditions();
        let s = &mut self.soldiers;
        let world = &self.world;
        let epoch = (self.tick / 40) as i64;
        // Ground going as a fraction, for every value `going_in` gives.
        let going_frac: [Fx; 256] = std::array::from_fn(|g| Fx::from_num(g as i64) / fxi(100));
        self.slot_cache.resize_with(self.bns.len(), SlotCache::default);
        for (b, c) in self.bns.iter().zip(&mut self.slot_cache) {
            if b.aggregated || c.key == Some((b.formation, b.slots)) {
                continue;
            }
            c.key = Some((b.formation, b.slots));
            let n = b.slots.companies * b.slots.per_company;
            c.offsets = (0..n).map(|k| b.slots.slot(b.formation, k)).collect();
        }
        // Water near each unit, re-measured every 4 s (and for new units).
        let fresh = self.tick.is_multiple_of(16) || self.wet_cache.len() != self.bns.len();
        if fresh {
            self.wet_cache = self
                .bns
                .iter()
                .map(|b| !b.aggregated && pathing::water_within(world, b.pos, (b.slots.line_frontage() / fxi(2)).to_num::<i64>() + 60))
                .collect();
        }
        let wet_cache = &self.wet_cache;
        let cache = &self.slot_cache;
        // Hot loop: a battle steps every man four times a second. Each
        // battalion's constants are hoisted, and the gap's length is taken
        // once and reused where `norm` and `approach` would take it again.
        // The arithmetic is the same, operation for operation, so the result
        // is bit-identical to the plain version (the golden hashes check it).
        for (b, c) in self.bns.iter().zip(cache).filter(|(b, _)| !b.aggregated) {
            // Slot error grows as cohesion falls: a shaken unit looks ragged.
            let err = (ONE - b.cohesion) * fx(12, 10);
            let (pace_far, pace_near) = match b.kind {
                Arm::Cavalry => (fxi(10), fxi(8)),
                _ => (fx(25, 10), fx(16, 10)),
            };
            // Deep water within the unit's reach: then no man is sent to a
            // place under water (he closes on the centre line instead).
            let wet_near = wet_cache[b.id as usize];
            for k in b.first as usize..(b.first + b.men) as usize {
                if s.state[k] != SoldierState::Ok {
                    continue;
                }
                let sl = s.slot[k];
                let (r, f) = match c.offsets.get(sl as usize) {
                    Some(&o) => o,
                    None => b.slots.slot(b.formation, sl),
                };
                // lattice / 32768 is exact in Q32.32, so a shift gives the same bits.
                let jitter = V2::new(
                    Fx::from_bits(rl_core::lattice(k as u64, epoch, 0) << 17),
                    Fx::from_bits(rl_core::lattice(k as u64, epoch, 1) << 17),
                )
                .scale(err);
                let mut target = b.pos + V2::local_to_world(b.facing, r, f) + jitter;
                // Looking 36 m ahead, so the files close up before the bank.
                if wet_near && (0..=3i64).any(|a| pathing::deep_water(world, target + b.facing.scale(fxi(a * 12)))) {
                    target = b.pos + V2::local_to_world(b.facing, ZERO, f);
                    if pathing::deep_water(world, target) {
                        target = b.pos;
                    }
                }
                let gap = target - s.pos[k];
                if gap == V2::ZERO {
                    // On his mark: he stays and faces his slot's way.
                    let (fr, ff) = b.slots.slot_facing(b.formation, s.slot[k]);
                    s.facing[k] = V2::local_to_world(b.facing, fr, ff);
                    continue;
                }
                let d = gap.len();
                let pace = if d > fxi(3) { pace_far } else { pace_near };
                let g = world.going_in(s.pos[k], &cond).max(10);
                let going = if g < 256 { going_frac[g as usize] } else { Fx::from_num(g) / fxi(100) };
                let step = pace * going * Fx::from_num(s.stride[k]) / fxi(1000) * dt();
                // V2::approach, with its length already known.
                let next = if d <= step { target } else { s.pos[k] + gap.scale(step / d) };
                // A man never steps from dry ground into deep water: he waits
                // on the bank until his way is clear.
                if wet_near && pathing::deep_water(world, next) && !pathing::deep_water(world, s.pos[k]) {
                    continue;
                }
                s.pos[k] = next;
                s.facing[k] = if d > fx(5, 10) {
                    // V2::norm, likewise (d > 0.5 > 0.001 here).
                    V2::new(gap.x / d, gap.y / d)
                } else {
                    let (fr, ff) = b.slots.slot_facing(b.formation, s.slot[k]);
                    V2::local_to_world(b.facing, fr, ff)
                };
            }
        }
    }

    /// Seconds after midnight on the world clock.
    pub fn time_of_day_s(&self) -> i64 {
        self.clock.start_s + self.tick as i64 / TICKS_PER_SEC
    }

    /// Canonical hash of all sim state that matters for the future.
    pub fn hash(&self) -> u64 {
        let mut h = StateHasher::default();
        h.u64(self.tick);
        h.u64(self.smoke.total());
        h.fx(self.smoke.wind.x);
        h.fx(self.smoke.wind.y);
        self.weather.hash_into(&mut h);
        self.will.hash_into(&mut h);
        self.custom.hash_into(&mut h);
        self.dispatch.hash_into(&mut h);
        self.logistics.hash_into(&mut h);
        if let Some(t) = &self.training {
            t.hash_into(&mut h);
        }
        for a in &self.armies {
            for id in &a.loadout.picked {
                h.bytes(id.as_bytes());
            }
        }
        for b in &self.bns {
            h.u64(b.id as u64);
            h.u64(b.formation as u64);
            h.v2(b.pos);
            h.v2(b.facing);
            h.fx(b.cohesion);
            h.u64(b.changing.map_or(0, |(f, t)| ((f as u64) << 32) | t as u64));
            h.u64(b.task.map_or(u64::MAX, |w| w as u64));
            h.fx(b.resolve);
            h.fx(b.suppression);
            h.u64(b.morale as u64 | (b.alive as u64) << 8 | (b.kind as u64) << 40);
            h.u64(b.last_fire_in);
            h.fx(b.shelter);
            h.u64(b.aggregated as u64 | (b.arrive.is_some() as u64) << 1);
            if let Some(r) = &b.road {
                h.fx(r.head);
                h.fx(r.length);
                h.u64(r.blocked);
                h.u64(r.route.nodes.len() as u64);
            }
            if let Some(c) = b.charge {
                h.u64(c.target as u64 | (c.galloping as u64) << 32);
                h.v2(c.approach);
            }
            for &w in &b.path {
                h.v2(w);
            }
            h.u64(b.jam as u64);
        }
        for o in &self.officers {
            h.v2(o.pos);
            h.u64(o.next_think);
        }
        for c in &self.couriers {
            h.v2(c.pos);
            h.u64(c.to as u64);
        }
        for side in &self.belief {
            for c in side {
                h.u64(c.bn as u64 | (c.strength as u64) << 32 | (c.formation as u64) << 56 | (c.shaken as u64) << 60);
                h.v2(c.pos);
                h.u64(c.seen);
            }
        }
        h.u64(self.reports.len() as u64);
        for w in &self.works {
            h.u64(w.kind as u64);
            h.v2(w.pos);
            h.fx(w.done_mh);
        }
        for b in &self.bns {
            h.fx(b.hunger);
            h.fx(b.quality);
            h.u64(b.corps as u64);
        }
        if let Some(c) = &self.campaign {
            for t in &c.towns {
                h.u64(t.owner.map_or(9, |s| s as u64) | (t.built[0] as u64) << 4 | (t.built[1] as u64) << 5 | (t.built[2] as u64) << 6);
                h.u64(t.works.map_or(0, |(b, s, l)| 1 | (b as u64) << 1 | (s as u64) << 3 | (l as u64) << 8));
                h.u64(t.fortified as u64);
                h.u64(t.garrison as u64 | (t.raided as u64) << 20 | t.siege.map_or(0, |(s, h)| 1 | (s as u64) << 1 | (h as u64) << 2) << 32);
            }
            for p in &c.purse {
                h.u64(p.recruits as u64 | (p.money as u64) << 24 | (p.points as u64) << 48 | (p.merit as u64) << 58);
            }
            for m in &c.marshals {
                h.u64(m.objective.map_or(u64::MAX, |o| o as u64) ^ (m.fighting as u64) << 40);
                h.u64(m.standoff.unwrap_or(u64::MAX));
                m.hash_into(&mut h);
            }
            if let Some(p) = &c.politics {
                p.hash_into(&mut h);
            }
        }
        for k in 0..self.soldiers.len() {
            h.v2(self.soldiers.pos[k]);
            h.u64(self.soldiers.state[k] as u64 | (self.soldiers.ammo[k] as u64) << 8 | (self.soldiers.reload[k] as u64) << 24);
        }
        h.finish()
    }

    /// Re-run a scenario from its command log.
    pub fn replay(start: Sim, log: &[(u64, Command)], ticks: u64) -> Sim {
        let mut sim = start;
        let mut next = sim.log.len().min(log.len());
        while sim.tick < ticks {
            while next < log.len() && log[next].0 == sim.tick {
                sim.apply(log[next].1).expect("logged commands were accepted once");
                next += 1;
            }
            sim.step();
        }
        sim
    }
}

/// 1st, 2nd, 3rd, 4th...
pub fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}
