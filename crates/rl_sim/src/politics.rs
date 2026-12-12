//! M14 (first slice): why the war is fought, and what each side wants.
//!
//! Objectives here are wants held by people in the world, not tasks set by
//! the game (see the "Campaign Objectives Design" doc):
//!
//! - **National will.** Each nation keeps a will to go on, per mille. Lost
//!   battles, lost towns, a fallen capital, the dead and a long war wear it
//!   down; victories and war aims met build it up. When a nation's will is
//!   spent its government sues for peace, and the treaty is the campaign's
//!   result. Taking the enemy capital is the fastest road to that, not the
//!   only one.
//! - **War aims.** Two to four per nation, chosen from the generated island
//!   (farmland, ports, a claimed town) and the kind of government. Each is
//!   an [`Interest`]: a test over the campaign state that any equivalent
//!   result passes ("grain" is met by any farming towns, not one named
//!   town).
//! - **Standing.** The general's standing with their government, 0 to 100.
//!   It moves only for logged, stated causes (the [`Entry`] ledger). It sets
//!   how the government writes: a trusted general gets ends only, one in
//!   disgrace gets named towns and dates.
//! - **Tasks.** Demands from the government and missions from patrons, the
//!   named people of the towns (a quartermaster, a mayor, an engineer, a
//!   smuggler...). Each says its stakes up front. The player may accept,
//!   propose another town, decline, or ignore it (`Command::Answer`); any
//!   result that passes a task's test meets it, answered or not.
//!
//! Everything is integer and drawn from its own RNG stream, so a campaign
//! with politics replays to the same hash.

use crate::campaign::{Building, HOLD_M, HOUR};
use crate::{Arm, Morale, Side, Sim};
use rl_core::{Rng, StateHasher, Stream, V2, fxi, stream_seed};

/// One campaign day, ticks.
pub const DAY: u64 = 24 * HOUR;
/// National will at the start of a war, per mille.
pub const WILL_FULL: i32 = 1000;
/// A government whose nation's will falls to this sues for peace.
pub const WILL_SUES: i32 = 250;
/// Standing a general starts the war with.
pub const STANDING_START: i32 = 60;
/// A train this close to a town has delivered to it, metres.
pub const CONVOY_M: i64 = 1_000;
/// Most patron missions open at once, per side.
pub const MAX_PATRON_TASKS: usize = 2;
/// Days of quiet after a government demand is settled before the next.
pub const DEMAND_REST_DAYS: u64 = 2;
/// No demands or missions on the first days, while the player finds their feet.
pub const FIRST_TASK_DAY: u64 = 2;

/// The kind of government a nation has. It sets what the war is for, how
/// the people count its cost, and the tone of every demand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GovKind {
    /// Wants glory and decisive battles; hardly counts the dead.
    Emperor,
    /// Counts every man and every day; wants trade and bread.
    Assembly,
    /// Wants prestige and the dynasty's towns; patient, but touchy.
    Court,
}

impl GovKind {
    pub const ALL: [GovKind; 3] = [GovKind::Emperor, GovKind::Assembly, GovKind::Court];
    pub fn name(self) -> &'static str {
        match self {
            GovKind::Emperor => "the Emperor",
            GovKind::Assembly => "the Assembly",
            GovKind::Court => "the Court",
        }
    }
    /// Will lost per thousand men lost, per mille.
    pub fn cost_per_thousand(self) -> i32 {
        match self {
            GovKind::Emperor => 15,
            GovKind::Court => 25,
            GovKind::Assembly => 45,
        }
    }
    /// Will gained by a won battle, per mille.
    pub fn victory_gain(self) -> i32 {
        match self {
            GovKind::Emperor => 50,
            GovKind::Court => 30,
            GovKind::Assembly => 20,
        }
    }
    /// Will lost each day of war after the first week, per mille.
    pub fn weariness(self) -> i32 {
        match self {
            GovKind::Emperor => 2,
            GovKind::Court => 3,
            GovKind::Assembly => 5,
        }
    }
}

/// Something a side wants, as a test over the campaign state. The same
/// tests serve war aims, demands and patron missions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Interest {
    /// Hold this town (take it, or keep it).
    Hold { town: u32 },
    /// Hold at least `min` farming towns, any of them.
    Grain { min: u8 },
    /// Hold at least `min` ports, any of them.
    Ports { min: u8 },
    /// Our town, held and no longer besieged.
    Relieve { town: u32 },
    /// Our formed troops in the town for `hours` hours (counted in `Task::progress`).
    Garrison { town: u32, hours: u16 },
    /// A building standing in the town.
    Build { town: u32, building: Building },
    /// One of our baggage trains at the town.
    Convoy { town: u32 },
    /// One of our formed units at the town.
    Reach { town: u32 },
    /// The enemy's army beaten in battle (once more than at `Task::base`).
    BreakArmy,
    /// The enemy's capital in our hands.
    TakeCapital,
}

/// Who wants a thing done. Patrons live in towns; the government in the capital.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PatronKind {
    Government,
    Quartermaster,
    Engineer,
    Mayor,
    Merchant,
    Priest,
    Smuggler,
    Colonel,
    Deserter,
}

impl PatronKind {
    pub fn title(self) -> &'static str {
        match self {
            PatronKind::Government => "the government",
            PatronKind::Quartermaster => "Commissary",
            PatronKind::Engineer => "Capt. of Engineers",
            PatronKind::Mayor => "Mayor",
            PatronKind::Merchant => "Merchant",
            PatronKind::Priest => "Father",
            PatronKind::Smuggler => "",
            PatronKind::Colonel => "Col.",
            PatronKind::Deserter => "",
        }
    }
}

/// A named person in a town who may ask the army for something.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patron {
    pub kind: PatronKind,
    pub town: u32,
    pub name: String,
}

/// What meeting (or failing) a task is worth. Shown before the choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stakes {
    pub standing: i32,
    pub will: i32,
    pub money: u32,
    pub recruits: u32,
    pub points: u32,
    /// Captured papers: the enemy's positions as they stand, put into our belief.
    pub papers: bool,
}

impl Stakes {
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if self.standing != 0 {
            parts.push(format!("{:+} standing", self.standing));
        }
        if self.will != 0 {
            parts.push(format!("{:+} national will", self.will));
        }
        if self.money > 0 {
            parts.push(format!("{} money", self.money));
        }
        if self.recruits > 0 {
            parts.push(format!("{} recruits", self.recruits));
        }
        if self.points > 0 {
            parts.push(format!("{} doctrine pts", self.points));
        }
        if self.papers {
            parts.push("the enemy's positions".to_string());
        }
        if parts.is_empty() { "nothing".to_string() } else { parts.join(", ") }
    }
}

/// The player's answer to a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reply {
    Accept,
    /// Serve the same need with another town (government demands to hold a
    /// place or find grain).
    Instead { town: u32 },
    /// Decline. The sim judges the reason: a starving, outnumbered or
    /// beaten army declines at half the cost.
    Decline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TaskState {
    Open,
    Met,
    Failed,
    Declined,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: u32,
    pub side: Side,
    /// Index into `Politics::patrons`; `None` for the government.
    pub patron: Option<u32>,
    pub interest: Interest,
    /// The place the sender would like, when the interest leaves it open.
    pub suggestion: Option<u32>,
    pub issued: u64,
    pub deadline: u64,
    pub reward: Stakes,
    pub penalty: Stakes,
    pub reply: Option<Reply>,
    pub state: TaskState,
    /// Baseline at issue (battles the enemy had lost, for `BreakArmy`).
    pub base: u32,
    /// Hours counted so far (for `Garrison`).
    pub progress: u32,
    /// A substitute proposed by a general in doubt counts for half.
    pub halved: bool,
    /// The letter, in the sender's words.
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Aim {
    pub interest: Interest,
    /// Will gained when it is met (and lost if it is lost again), per mille.
    pub weight: i32,
    pub met: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Government {
    pub kind: GovKind,
    pub will: i32,
    pub standing: i32,
    pub aims: Vec<Aim>,
    /// Battles lost in a row.
    pub losing_streak: u32,
    pub recalled: bool,
    pub capital_lost: bool,
    /// Tick the last government demand was settled.
    pub demand_rest: u64,
}

/// Why standing or will moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cause {
    TaskMet(u32),
    TaskFailed(u32),
    TaskDeclined(u32),
    BattleWon,
    BattleLost,
    TownTaken(u32),
    TownLost(u32),
    CapitalLost,
    AimMet(u8),
    AimLost(u8),
    Casualties(u32),
    Weariness,
    Recalled,
}

impl Cause {
    pub fn describe(&self) -> String {
        match *self {
            Cause::TaskMet(t) => format!("task {t} met"),
            Cause::TaskFailed(t) => format!("task {t} failed"),
            Cause::TaskDeclined(t) => format!("task {t} declined"),
            Cause::BattleWon => "battle won".into(),
            Cause::BattleLost => "battle lost".into(),
            Cause::TownTaken(t) => format!("town {t} taken"),
            Cause::TownLost(t) => format!("town {t} lost"),
            Cause::CapitalLost => "capital lost".into(),
            Cause::AimMet(a) => format!("war aim {a} met"),
            Cause::AimLost(a) => format!("war aim {a} lost"),
            Cause::Casualties(n) => format!("{n} men lost"),
            Cause::Weariness => "a long war".into(),
            Cause::Recalled => "recalled".into(),
        }
    }
}

/// One change of standing or will, with its cause: the ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    pub tick: u64,
    pub side: Side,
    pub standing: i32,
    pub will: i32,
    pub cause: Cause,
}

/// How the war ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Terms {
    /// The capital fell and the will with it.
    Capitulation,
    /// The winner names the terms: a wide gap in will.
    Dictated,
    /// The winner keeps what it holds and its aims met.
    Favourable,
    /// Both sides spent: each keeps what it holds.
    Compromise,
}

impl Terms {
    pub fn name(self) -> &'static str {
        match self {
            Terms::Capitulation => "capitulation",
            Terms::Dictated => "a dictated peace",
            Terms::Favourable => "a favourable peace",
            Terms::Compromise => "a compromise peace",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Peace {
    pub tick: u64,
    /// The side that sued.
    pub sues: Side,
    pub terms: Terms,
    pub will: [i32; 2],
}

impl Peace {
    pub fn winner(&self) -> Option<Side> {
        (self.terms != Terms::Compromise).then(|| self.sues.foe())
    }
}

#[derive(Clone, Debug)]
pub struct Politics {
    pub govs: [Government; 2],
    pub patrons: Vec<Patron>,
    pub tasks: Vec<Task>,
    pub ledger: Vec<Entry>,
    pub peace: Option<Peace>,
    /// Per town: farmland round it, and a port.
    pub farm: Vec<bool>,
    pub port: Vec<bool>,
    /// Sides the director writes to (the player's; marshals need no letters).
    pub writes_to: [bool; 2],
    /// Per battalion: men standing at the last count.
    alive: Vec<u32>,
    verdicts_seen: usize,
    events_seen: usize,
    rng: Rng,
}

impl Politics {
    pub fn gov(&self, side: Side) -> &Government {
        &self.govs[side.idx()]
    }
    pub fn open_tasks(&self, side: Side) -> impl Iterator<Item = &Task> {
        self.tasks.iter().filter(move |t| t.side == side && t.state == TaskState::Open)
    }
    /// How the government writes to a general of this standing.
    pub fn tier(standing: i32) -> &'static str {
        match standing {
            80.. => "trusted",
            50..=79 => "in favour",
            25..=49 => "doubted",
            _ => "in disgrace",
        }
    }
    pub fn hash_into(&self, h: &mut StateHasher) {
        for g in &self.govs {
            h.u64(g.kind as u64 | (g.recalled as u64) << 8 | (g.capital_lost as u64) << 9 | (g.losing_streak as u64) << 16);
            h.u64(g.will as u32 as u64 | (g.standing as u32 as u64) << 32);
            h.u64(g.demand_rest);
            for a in &g.aims {
                h.u64(a.met as u64 | (a.weight as u32 as u64) << 1);
                hash_interest(h, a.interest);
            }
        }
        h.u64(self.tasks.len() as u64);
        for t in &self.tasks {
            h.u64(t.id as u64 | (t.side as u64) << 32 | (t.state as u64) << 40 | (t.halved as u64) << 48);
            h.u64(t.deadline ^ t.issued.rotate_left(32));
            h.u64(t.progress as u64 | (t.base as u64) << 32);
            hash_interest(h, t.interest);
            h.u64(match t.reply {
                None => 0,
                Some(Reply::Accept) => 1,
                Some(Reply::Decline) => 2,
                Some(Reply::Instead { town }) => 3 | (town as u64) << 8,
            });
        }
        h.u64(self.ledger.len() as u64);
        if let Some(p) = self.peace {
            h.u64(p.tick ^ (p.sues as u64) << 60 ^ (p.terms as u64) << 56);
        }
    }
}

fn hash_interest(h: &mut StateHasher, i: Interest) {
    let (k, a, b) = match i {
        Interest::Hold { town } => (1, town, 0),
        Interest::Grain { min } => (2, min as u32, 0),
        Interest::Ports { min } => (3, min as u32, 0),
        Interest::Relieve { town } => (4, town, 0),
        Interest::Garrison { town, hours } => (5, town, hours as u32),
        Interest::Build { town, building } => (6, town, building as u32),
        Interest::Convoy { town } => (7, town, 0),
        Interest::Reach { town } => (8, town, 0),
        Interest::BreakArmy => (9, 0, 0),
        Interest::TakeCapital => (10, 0, 0),
    };
    h.u64(k | (a as u64) << 8 | (b as u64) << 40);
}

const GIVEN: [&str; 16] = [
    "Anton", "Berthe", "Casimir", "Dora", "Emil", "Fanny", "Gaspard", "Hedwig", "Ignaz", "Jeanne", "Konrad", "Louise", "Matthias",
    "Nanette", "Otto", "Rosalie",
];
const FAMILY: [&str; 16] = [
    "Albrecht", "Brun", "Corvin", "Delorme", "Eskel", "Fournier", "Grau", "Halbach", "Imbert", "Jansky", "Kessel", "Lorand", "Marek",
    "Noyer", "Ostrow", "Pellan",
];

fn pick<T: Copy>(r: &mut Rng, xs: &[T]) -> T {
    xs[r.below(xs.len() as u64) as usize]
}

impl Sim {
    /// Start the politics of a campaign: governments, war aims and patrons,
    /// all drawn from the seed and the island. Call once the towns and
    /// marshals are in place.
    pub fn enable_politics(&mut self) {
        let Some(c) = self.campaign.as_ref() else { return };
        let mut rng = Rng::new(stream_seed(self.seed, Stream::Scenario, 0x504F_4C49));
        let n = c.towns.len();
        // Farmland: what foraging parties find round the town.
        let farm: Vec<bool> = c
            .towns
            .iter()
            .map(|t| {
                let r = fxi(500);
                let ring = [V2::from_int(0, 0), V2::new(r, fxi(0)), V2::new(-r, fxi(0)), V2::new(fxi(0), r), V2::new(fxi(0), -r)];
                let sum: i64 = ring.iter().map(|&d| self.world.forage_percent(t.pos + d)).sum();
                sum / ring.len() as i64 >= 45
            })
            .collect();
        let st = &self.world.settlements;
        let port: Vec<bool> = (0..n).map(|i| st.len() == n && st[i].port).collect();
        // Each nation's government, from its seed.
        let kinds = [0, 1].map(|_| pick(&mut rng, &GovKind::ALL));
        let mut govs = [Side::French, Side::Allied].map(|s| Government {
            kind: kinds[s.idx()],
            will: WILL_FULL,
            standing: STANDING_START,
            aims: Vec::new(),
            losing_streak: 0,
            recalled: false,
            capital_lost: false,
            demand_rest: 0,
        });
        for s in Side::BOTH {
            let kind = govs[s.idx()].kind;
            let held = |i: usize| c.towns[i].owner == Some(s);
            let mut aims = Vec::new();
            // Grain: two farming towns more than the home country has.
            let farms_held = (0..n).filter(|&i| farm[i] && held(i)).count();
            let farms_all = farm.iter().filter(|&&f| f).count();
            if farms_all > farms_held {
                let min = (farms_held + 2).min(farms_all) as u8;
                let w = if kind == GovKind::Assembly { 80 } else { 50 };
                aims.push(Aim { interest: Interest::Grain { min }, weight: w, met: false });
            }
            // A port, if the nation has none.
            let ports_held = (0..n).filter(|&i| port[i] && held(i)).count();
            if ports_held == 0 && port.iter().any(|&p| p) {
                let w = if kind == GovKind::Assembly { 70 } else { 40 };
                aims.push(Aim { interest: Interest::Ports { min: 1 }, weight: w, met: false });
            }
            // A claim: a town not ours, lost in the last war (so the people
            // say), between us and the enemy's capital.
            let home = c.homes[s.idx()].map(|h| c.towns[h as usize].pos);
            let foe_home = c.homes[s.foe().idx()];
            let mut claims: Vec<(i64, usize)> = (0..n)
                .filter(|&i| !held(i) && Some(i as u32) != foe_home && c.towns[i].rank <= 1)
                .map(|i| (home.map_or(0, |h| (c.towns[i].pos.dist(h)).to_num::<i64>()), i))
                .collect();
            claims.sort();
            if !claims.is_empty() {
                let k = rng.below(claims.len().min(3) as u64) as usize;
                let w = if kind == GovKind::Court { 80 } else { 50 };
                aims.push(Aim { interest: Interest::Hold { town: claims[k].1 as u32 }, weight: w, met: false });
            }
            // What the kind of government most wants.
            match kind {
                GovKind::Emperor => aims.push(Aim { interest: Interest::BreakArmy, weight: 80, met: false }),
                GovKind::Court => aims.push(Aim { interest: Interest::TakeCapital, weight: 100, met: false }),
                GovKind::Assembly => {}
            }
            govs[s.idx()].aims = aims;
        }
        // Patrons: one or two in each town and village, by what the town has.
        let mut patrons = Vec::new();
        for (i, t) in c.towns.iter().enumerate() {
            if t.rank > 1 {
                continue;
            }
            let mut kinds: Vec<PatronKind> = vec![PatronKind::Mayor];
            if t.rank == 0 {
                kinds.extend([PatronKind::Quartermaster, PatronKind::Engineer, PatronKind::Colonel]);
            }
            if port[i] {
                kinds.extend([PatronKind::Merchant, PatronKind::Smuggler]);
            }
            if farm[i] {
                kinds.push(PatronKind::Priest);
            }
            kinds.push(PatronKind::Deserter);
            let count = if t.rank == 0 { 2 } else { 1 };
            for _ in 0..count {
                let kind = pick(&mut rng, &kinds);
                let name = format!("{} {}", pick(&mut rng, &GIVEN), pick(&mut rng, &FAMILY));
                patrons.push(Patron { kind, town: i as u32, name });
            }
        }
        // The director writes to the player's sides: those no marshal runs.
        let writes_to = [Side::French, Side::Allied].map(|s| !c.marshals.iter().any(|m| m.side == s));
        let alive = self.bns.iter().map(|b| b.alive).collect();
        let verdicts_seen = self.will.history.len();
        let events_seen = c.events.len();
        let p = Politics {
            govs,
            patrons,
            tasks: Vec::new(),
            ledger: Vec::new(),
            peace: None,
            farm,
            port,
            writes_to,
            alive,
            verdicts_seen,
            events_seen,
            rng,
        };
        self.campaign.as_mut().expect("campaign").politics = Some(p);
    }

    fn politics(&self) -> Option<&Politics> {
        self.campaign.as_ref()?.politics.as_ref()
    }

    /// Is the interest met for `side` now? `base` and `progress` come from
    /// the task that asks it (zero for a war aim).
    pub fn interest_met(&self, side: Side, i: Interest, base: u32, progress: u32) -> bool {
        let Some(c) = &self.campaign else { return false };
        let Some(p) = &c.politics else { return false };
        let held = |t: u32| c.towns.get(t as usize).is_some_and(|t| t.owner == Some(side));
        match i {
            Interest::Hold { town } => held(town),
            Interest::Grain { min } => {
                (0..c.towns.len()).filter(|&k| p.farm[k] && c.towns[k].owner == Some(side)).count() >= min as usize
            }
            Interest::Ports { min } => {
                (0..c.towns.len()).filter(|&k| p.port[k] && c.towns[k].owner == Some(side)).count() >= min as usize
            }
            Interest::Relieve { town } => held(town) && c.towns[town as usize].siege.is_none(),
            Interest::Garrison { hours, .. } => progress >= hours as u32,
            Interest::Build { town, building } => held(town) && c.towns[town as usize].has(building),
            Interest::Convoy { town } => {
                let at = c.towns[town as usize].pos;
                self.logistics.trains.iter().any(|t| t.side == side && !t.taken && t.pos.dist(at) < fxi(CONVOY_M))
            }
            Interest::Reach { town } => self.formed_near(side, c.towns[town as usize].pos),
            Interest::BreakArmy => self.battles_lost(side.foe()) > base,
            Interest::TakeCapital => c.homes[side.foe().idx()].is_some_and(held),
        }
    }

    fn formed_near(&self, side: Side, at: V2) -> bool {
        self.bns.iter().any(|b| {
            b.side == side && b.alive > 0 && b.kind != Arm::Artillery && b.morale != Morale::Routing && b.pos.dist(at) < fxi(HOLD_M)
        })
    }

    fn battles_lost(&self, side: Side) -> u32 {
        self.will.history.iter().filter(|v| v.loser == Some(side)).count() as u32
    }

    /// Check a reply: the task must be open, unanswered and the side's.
    pub(crate) fn check_answer(&self, side: Side, task: u32, reply: Reply) -> Result<(), crate::Rejection> {
        use crate::Rejection::*;
        let p = self.politics().ok_or(NoCampaign)?;
        let t = p.tasks.iter().find(|t| t.id == task).ok_or(NoSuchTask)?;
        if t.side != side {
            return Err(NotYours);
        }
        if t.state != TaskState::Open || t.reply.is_some() {
            return Err(Busy);
        }
        if let Reply::Instead { town } = reply {
            let c = self.campaign.as_ref().expect("campaign");
            let tt = c.towns.get(town as usize).ok_or(NoSuchTown)?;
            let place = matches!(t.interest, Interest::Hold { .. } | Interest::Grain { .. } | Interest::Ports { .. });
            if t.patron.is_some() || !place || tt.owner == Some(side) {
                return Err(Locked);
            }
        }
        Ok(())
    }

    pub(crate) fn exec_answer(&mut self, side: Side, task: u32, reply: Reply) {
        let good_reason = self.has_good_reason(side);
        let tick = self.tick;
        let c = self.campaign.as_mut().expect("campaign");
        let p = c.politics.as_mut().expect("politics");
        let standing = p.govs[side.idx()].standing;
        let k = p.tasks.iter().position(|t| t.id == task).expect("checked");
        p.tasks[k].reply = Some(reply);
        match reply {
            Reply::Accept => {}
            Reply::Instead { town } => {
                // A trusted or favoured general is taken at their word; one in
                // doubt is allowed it, for half the credit.
                p.tasks[k].interest = Interest::Hold { town };
                p.tasks[k].suggestion = Some(town);
                p.tasks[k].halved = standing < 50;
            }
            Reply::Decline => {
                let t = &mut p.tasks[k];
                t.state = TaskState::Declined;
                // Patrons ask favours; declining one costs nothing at home.
                let cost = if t.patron.is_some() {
                    Stakes::default()
                } else if good_reason {
                    Stakes { standing: t.penalty.standing / 2, ..Stakes::default() }
                } else {
                    t.penalty
                };
                let id = t.id;
                if t.patron.is_none() {
                    p.govs[side.idx()].demand_rest = tick;
                }
                apply(c, side, cost, tick, Cause::TaskDeclined(id));
            }
        }
    }

    /// A reason the government accepts for declining: the army is starving,
    /// outnumbered, or has just lost a battle.
    fn has_good_reason(&self, side: Side) -> bool {
        let (mut ours, mut hungry, mut theirs) = (0u64, 0u64, 0u64);
        for b in &self.bns {
            if b.alive == 0 {
                continue;
            }
            if b.side == side {
                ours += b.alive as u64;
                if b.hunger > rl_core::fx(1, 2) {
                    hungry += b.alive as u64;
                }
            } else {
                theirs += b.alive as u64;
            }
        }
        let beaten = self.will.history.last().is_some_and(|v| v.loser == Some(side) && self.tick < v.ended + DAY);
        hungry * 3 > ours || theirs * 2 > ours * 3 || beaten
    }

    /// Hourly: count garrison hours, settle met tasks; daily at dawn: will,
    /// war aims, deadlines, the director's letters, and peace.
    pub(crate) fn politics_hour(&mut self, hour: u64) {
        if self.politics().is_none_or(|p| p.peace.is_some()) {
            return;
        }
        self.politics_tasks_hour();
        if hour.is_multiple_of(24) {
            self.politics_day();
        }
    }

    fn politics_tasks_hour(&mut self) {
        let tick = self.tick;
        let n = self.politics().map_or(0, |p| p.tasks.len());
        for k in 0..n {
            let t = &self.politics().expect("politics").tasks[k];
            if t.state != TaskState::Open {
                continue;
            }
            let (side, interest, base) = (t.side, t.interest, t.base);
            let mut progress = t.progress;
            if let Interest::Garrison { town, .. } = interest {
                let at = self.campaign.as_ref().expect("campaign").towns[town as usize].pos;
                if self.formed_near(side, at) {
                    progress += 1;
                }
            }
            let met = self.interest_met(side, interest, base, progress);
            let papers_for = if met && self.politics().expect("politics").tasks[k].reward.papers { Some(side) } else { None };
            let c = self.campaign.as_mut().expect("campaign");
            let p = c.politics.as_mut().expect("politics");
            let t = &mut p.tasks[k];
            t.progress = progress;
            if met {
                t.state = TaskState::Met;
                let mut r = t.reward;
                if t.halved {
                    r = Stakes {
                        standing: r.standing / 2,
                        will: r.will / 2,
                        money: r.money / 2,
                        recruits: r.recruits / 2,
                        points: r.points / 2,
                        papers: r.papers,
                    };
                }
                let id = t.id;
                if t.patron.is_none() {
                    p.govs[side.idx()].demand_rest = tick;
                }
                apply(c, side, r, tick, Cause::TaskMet(id));
            }
            if let Some(s) = papers_for {
                self.captured_papers(s);
            }
        }
    }

    /// Captured papers: the enemy's units as they stand, in our belief.
    fn captured_papers(&mut self, side: Side) {
        let tick = self.tick;
        let seen: Vec<crate::Contact> = self
            .bns
            .iter()
            .filter(|b| b.side != side && b.alive > 0)
            .map(|b| crate::Contact {
                bn: b.id,
                kind: b.kind,
                pos: b.pos,
                strength: (b.alive + 25) / 50 * 50,
                seen: tick,
                routing: b.morale == Morale::Routing,
                formation: b.formation,
                shaken: false,
            })
            .collect();
        let belief = &mut self.belief[side.idx()];
        for s in seen {
            if let Some(c) = belief.iter_mut().find(|c| c.bn == s.bn) {
                *c = s;
            } else {
                belief.push(s);
            }
        }
    }

    fn politics_day(&mut self) {
        let tick = self.tick;
        let day = tick / DAY;
        // Men lost since yesterday, per side (the dead, the wounded, the stragglers).
        let mut lost = [0u32; 2];
        {
            let prev = &self.politics().expect("politics").alive;
            for (i, b) in self.bns.iter().enumerate() {
                let before = prev.get(i).copied().unwrap_or(b.alive);
                lost[b.side.idx()] += before.saturating_sub(b.alive);
            }
        }
        let alive: Vec<u32> = self.bns.iter().map(|b| b.alive).collect();
        let verdicts: Vec<crate::will::Verdict> = {
            let p = self.politics().expect("politics");
            self.will.history[p.verdicts_seen.min(self.will.history.len())..].to_vec()
        };
        let nverdicts = self.will.history.len();
        // War aims, as they stand.
        let mut aims_now = [Vec::new(), Vec::new()];
        for s in Side::BOTH {
            let aims = self.politics().expect("politics").govs[s.idx()].aims.clone();
            aims_now[s.idx()] = aims.iter().map(|a| self.interest_met(s, a.interest, 0, 0)).collect();
        }
        let good_reason = Side::BOTH.map(|s| self.has_good_reason(s));
        let c = self.campaign.as_mut().expect("campaign");
        let events: Vec<(u64, u32, Side)> = {
            let p = c.politics.as_ref().expect("politics");
            c.events[p.events_seen.min(c.events.len())..].to_vec()
        };
        let nevents = c.events.len();
        {
            let p = c.politics.as_mut().expect("politics");
            p.alive = alive;
            p.verdicts_seen = nverdicts;
            p.events_seen = nevents;
        }
        // Battles.
        for v in &verdicts {
            let Some(loser) = v.loser else { continue };
            let won = loser.foe();
            let gain = c.politics.as_ref().expect("politics").govs[won.idx()].kind.victory_gain();
            apply(c, won, Stakes { standing: 6, will: gain, ..Stakes::default() }, tick, Cause::BattleWon);
            apply(c, loser, Stakes { standing: -8, will: -60, ..Stakes::default() }, tick, Cause::BattleLost);
            let p = c.politics.as_mut().expect("politics");
            p.govs[won.idx()].losing_streak = 0;
            p.govs[loser.idx()].losing_streak += 1;
        }
        // Towns that changed hands.
        for &(_, town, taker) in &events {
            let claimed = |s: Side, p: &Politics| p.govs[s.idx()].aims.iter().any(|a| a.interest == Interest::Hold { town });
            let p = c.politics.as_ref().expect("politics");
            let loss = if claimed(taker.foe(), p) { -40 } else { -15 };
            apply(c, taker, Stakes { standing: 2, will: 10, ..Stakes::default() }, tick, Cause::TownTaken(town));
            apply(c, taker.foe(), Stakes { standing: -3, will: loss, ..Stakes::default() }, tick, Cause::TownLost(town));
        }
        for s in Side::BOTH {
            // The capital.
            let fell = c.homes[s.idx()].is_some_and(|h| c.towns[h as usize].owner == Some(s.foe()));
            let p = c.politics.as_ref().expect("politics");
            if fell && !p.govs[s.idx()].capital_lost {
                c.politics.as_mut().expect("politics").govs[s.idx()].capital_lost = true;
                apply(c, s, Stakes { standing: -15, will: -300, ..Stakes::default() }, tick, Cause::CapitalLost);
            }
            // The dead, counted by the kind of government.
            let p = c.politics.as_ref().expect("politics");
            if lost[s.idx()] > 0 {
                let cost = lost[s.idx()] as i32 * p.govs[s.idx()].kind.cost_per_thousand() / 1000;
                if cost > 0 {
                    apply(c, s, Stakes { will: -cost, ..Stakes::default() }, tick, Cause::Casualties(lost[s.idx()]));
                }
            }
            // A long war.
            let p = c.politics.as_ref().expect("politics");
            if day > 7 {
                let w = p.govs[s.idx()].kind.weariness();
                apply(c, s, Stakes { will: -w, ..Stakes::default() }, tick, Cause::Weariness);
            }
            // War aims met and lost.
            let aims = c.politics.as_ref().expect("politics").govs[s.idx()].aims.clone();
            for (k, a) in aims.iter().enumerate() {
                let now = aims_now[s.idx()][k];
                if now != a.met {
                    c.politics.as_mut().expect("politics").govs[s.idx()].aims[k].met = now;
                    let (sign, cause) = if now { (1, Cause::AimMet(k as u8)) } else { (-1, Cause::AimLost(k as u8)) };
                    apply(c, s, Stakes { standing: 4 * sign, will: a.weight * sign, ..Stakes::default() }, tick, cause);
                }
            }
        }
        // Deadlines passed.
        let n = c.politics.as_ref().expect("politics").tasks.len();
        for k in 0..n {
            let p = c.politics.as_mut().expect("politics");
            let t = &mut p.tasks[k];
            if t.state != TaskState::Open || tick < t.deadline {
                continue;
            }
            t.state = TaskState::Failed;
            let (side, id, gov) = (t.side, t.id, t.patron.is_none());
            // A general who accepted and failed pays in full; one who said
            // nothing pays in full; a good reason on the day halves it.
            let mut pen = t.penalty;
            if good_reason[side.idx()] && t.reply.is_none() {
                pen.standing /= 2;
            }
            if gov {
                p.govs[side.idx()].demand_rest = tick;
            }
            apply(c, side, pen, tick, Cause::TaskFailed(id));
        }
        // Recall: three battles lost running, or no standing left.
        for s in Side::BOTH {
            let p = c.politics.as_mut().expect("politics");
            let g = &mut p.govs[s.idx()];
            if p.writes_to[s.idx()] && !g.recalled && (g.losing_streak >= 3 || g.standing <= 5) {
                g.recalled = true;
                p.ledger.push(Entry { tick, side: s, standing: 0, will: 0, cause: Cause::Recalled });
            }
        }
        // Peace.
        let p = c.politics.as_mut().expect("politics");
        let will = [p.govs[0].will, p.govs[1].will];
        let spent = Side::BOTH.map(|s| will[s.idx()] <= WILL_SUES);
        if spent[0] || spent[1] {
            let sues = if will[0] <= will[1] { Side::BOTH[0] } else { Side::BOTH[1] };
            let gap = (will[0] - will[1]).abs();
            let terms = if p.govs[sues.idx()].capital_lost {
                Terms::Capitulation
            } else if spent[0] && spent[1] || gap < 150 {
                Terms::Compromise
            } else if gap >= 500 {
                Terms::Dictated
            } else {
                Terms::Favourable
            };
            p.peace = Some(Peace { tick, sues, terms, will });
            return;
        }
        if day >= FIRST_TASK_DAY {
            self.director(day);
        }
    }

    /// The director: at dawn, write at most one government demand and a
    /// few patrons' missions to each player side, from what is happening.
    fn director(&mut self, day: u64) {
        for s in Side::BOTH {
            if !self.politics().expect("politics").writes_to[s.idx()] {
                continue;
            }
            if self.politics().expect("politics").govs[s.idx()].recalled {
                continue;
            }
            let p = self.politics().expect("politics");
            let open_gov = p.open_tasks(s).any(|t| t.patron.is_none());
            let rested = self.tick >= p.govs[s.idx()].demand_rest + DEMAND_REST_DAYS * DAY || p.govs[s.idx()].demand_rest == 0;
            if !open_gov && rested {
                self.write_demand(s, day);
            }
            let open_pat = self.politics().expect("politics").open_tasks(s).filter(|t| t.patron.is_some()).count();
            if open_pat < MAX_PATRON_TASKS {
                self.write_mission(s);
            }
        }
    }

    fn next_id(&self) -> u32 {
        self.politics().map_or(0, |p| p.tasks.len() as u32)
    }

    /// The nearest town to our army that is not ours and passes `ok`.
    fn nearest_town(&self, side: Side, ok: impl Fn(usize) -> bool) -> Option<u32> {
        let c = self.campaign.as_ref()?;
        let from = self.army_centre(side).or(c.homes[side.idx()].map(|h| c.towns[h as usize].pos))?;
        (0..c.towns.len())
            .filter(|&k| c.towns[k].owner != Some(side) && Some(k as u32) != c.homes[side.foe().idx()] && ok(k))
            .min_by_key(|&k| (c.towns[k].pos.dist(from).to_num::<i64>(), k))
            .map(|k| k as u32)
    }

    fn write_demand(&mut self, s: Side, day: u64) {
        let tick = self.tick;
        let id = self.next_id();
        let c = self.campaign.as_ref().expect("campaign");
        let p = c.politics.as_ref().expect("politics");
        let g = &p.govs[s.idx()];
        let who = g.kind.name();
        let standing = g.standing;
        let name = |t: u32| c.towns[t as usize].name.clone();
        // A town of ours besieged comes first.
        let besieged = c.towns.iter().position(|t| t.owner == Some(s) && t.siege.is_some_and(|(w, _)| w == s.foe()));
        let reward = Stakes { standing: 8, recruits: 300, money: 200, ..Stakes::default() };
        let penalty = Stakes { standing: if standing < 25 { -10 } else { -6 }, will: -10, ..Stakes::default() };
        let (interest, suggestion, days, text) = if let Some(t) = besieged {
            let t = t as u32;
            (Interest::Relieve { town: t }, Some(t), 2, format!("{who} learns that {} is besieged. Relieve it.", name(t)))
        } else {
            // Serve an unmet war aim, worded by how far they trust you.
            let unmet: Vec<Aim> = g.aims.iter().filter(|a| !a.met).copied().collect();
            if unmet.is_empty() {
                return;
            }
            let a = unmet[(day as usize) % unmet.len()];
            match a.interest {
                Interest::Grain { min } => {
                    let farm = &p.farm;
                    let sug = self.nearest_town(s, |k| farm[k]);
                    match (standing, sug) {
                        (80.., _) | (_, None) => (Interest::Grain { min }, None, 8, format!("{who} relies on you to secure grain for the capital.")),
                        (50..=79, Some(t)) => (
                            Interest::Grain { min },
                            Some(t),
                            6,
                            format!("Bread is dear in the capital. {who} asks you to secure grain; {} would answer.", name(t)),
                        ),
                        (_, Some(t)) => {
                            (Interest::Hold { town: t }, Some(t), 4, format!("{who} orders you to take {} for its grain within four days.", name(t)))
                        }
                    }
                }
                Interest::Ports { min } => {
                    let port = &p.port;
                    let sug = self.nearest_town(s, |k| port[k]);
                    match (standing, sug) {
                        (80.., _) | (_, None) => (Interest::Ports { min }, None, 8, format!("{who} wants a port on this coast. The means are yours.")),
                        (50..=79, Some(t)) => {
                            (Interest::Ports { min }, Some(t), 6, format!("{who} wants a port on this coast; {} is suggested.", name(t)))
                        }
                        (_, Some(t)) => (Interest::Hold { town: t }, Some(t), 4, format!("{who} orders you to take the port of {}.", name(t))),
                    }
                }
                Interest::Hold { town } => {
                    (Interest::Hold { town }, Some(town), 6, format!("{who} reminds you that {} is ours by right. Take it.", name(town)))
                }
                Interest::BreakArmy => (
                    Interest::BreakArmy,
                    None,
                    if standing >= 80 { 10 } else { 6 },
                    format!("{who} expects a victory. Bring the enemy to battle and beat him."),
                ),
                Interest::TakeCapital => {
                    let cap = c.homes[s.foe().idx()].map(&name).unwrap_or_default();
                    (Interest::TakeCapital, None, 12, format!("{who} looks to you to end this war in {cap}."))
                }
                other => (other, None, 6, format!("{who} has written.")),
            }
        };
        let base = self.battles_lost(s.foe());
        let task = Task {
            id,
            side: s,
            patron: None,
            interest,
            suggestion,
            issued: tick,
            deadline: tick + days * DAY,
            reward,
            penalty,
            reply: None,
            state: TaskState::Open,
            base,
            progress: 0,
            halved: false,
            text: capitalise(&format!("{text} Within {days} days. Met: {}. Failed: {}.", reward.describe(), penalty.describe())),
        };
        self.campaign.as_mut().expect("campaign").politics.as_mut().expect("politics").tasks.push(task);
    }

    /// A patron's mission: someone in a town the side holds (or near the
    /// army) asks for something the army can do between battles.
    fn write_mission(&mut self, s: Side) {
        let tick = self.tick;
        let id = self.next_id();
        let c = self.campaign.as_ref().expect("campaign");
        let p = c.politics.as_ref().expect("politics");
        // Patrons who have nothing open already, in towns we hold or that
        // stand unclaimed.
        let busy: Vec<u32> = p.open_tasks(s).filter_map(|t| t.patron).collect();
        let cands: Vec<u32> = (0..p.patrons.len() as u32)
            .filter(|&k| !busy.contains(&k))
            .filter(|&k| {
                let pt = &p.patrons[k as usize];
                let owner = c.towns[pt.town as usize].owner;
                // Smugglers and deserters deal behind the enemy's lines too.
                pt.kind != PatronKind::Government
                    && (owner == Some(s)
                        || owner.is_none() && pt.kind == PatronKind::Mayor
                        || matches!(pt.kind, PatronKind::Smuggler | PatronKind::Deserter))
            })
            .collect();
        if cands.is_empty() {
            return;
        }
        // A mission about two days in three.
        let mut rng = p.rng.clone();
        let roll = rng.below(3);
        let k = cands[rng.below(cands.len() as u64) as usize];
        self.campaign.as_mut().expect("campaign").politics.as_mut().expect("politics").rng = rng;
        if roll == 0 {
            return;
        }
        let c = self.campaign.as_ref().expect("campaign");
        let p = c.politics.as_ref().expect("politics");
        let pt = p.patrons[k as usize].clone();
        let town = pt.town;
        let tn = c.towns[town as usize].name.clone();
        let who = if pt.kind.title().is_empty() { pt.name.clone() } else { format!("{} {}", pt.kind.title(), pt.name) };
        let none = Stakes::default();
        let (interest, days, reward, text) = match pt.kind {
            PatronKind::Quartermaster => (
                Interest::Convoy { town },
                3,
                Stakes { money: 250, standing: 2, ..none },
                format!("{who} at {tn}: the magazines are full but the wagons are far. Bring a baggage train to {tn} and it will be filled."),
            ),
            PatronKind::Engineer => {
                let b = Building::ALL.into_iter().find(|&b| !c.towns[town as usize].has(b)).unwrap_or(Building::Depot);
                (
                    Interest::Build { town, building: b },
                    6,
                    Stakes { points: 1, standing: 2, ..none },
                    format!("{who} at {tn} has drawn plans for a {} and asks leave to build it.", b.name()),
                )
            }
            PatronKind::Mayor => (
                Interest::Garrison { town, hours: 36 },
                4,
                Stakes { recruits: 200, money: 150, ..none },
                format!("{who} of {tn}: the harvest is coming in and there are raiders about. Keep a battalion here a day and a half."),
            ),
            PatronKind::Merchant => (
                Interest::Garrison { town, hours: 24 },
                3,
                Stakes { money: 450, ..none },
                format!("{who} of {tn} will pay the army well to guard the market for a day."),
            ),
            PatronKind::Priest => (
                Interest::Convoy { town },
                4,
                Stakes { recruits: 150, standing: 1, ..none },
                format!("{who} of {tn}: the people are hungry. Send wagons of bread and the young men will follow the colours."),
            ),
            PatronKind::Smuggler => (
                Interest::Reach { town },
                3,
                Stakes { papers: true, ..none },
                format!("{who}, a smuggler, will sell the enemy's dispositions to whoever meets them at {tn}."),
            ),
            PatronKind::Colonel => (
                Interest::Garrison { town, hours: 72 },
                6,
                Stakes { points: 1, standing: 2, ..none },
                format!("{who}, retired, offers to drill a regiment at {tn} for three days."),
            ),
            PatronKind::Deserter | PatronKind::Government => (
                Interest::Reach { town },
                3,
                Stakes { recruits: 120, ..none },
                format!("{who} says men of ours who strayed are hiding near {tn}. Send a column and they will come in."),
            ),
        };
        // Already done? Then nobody asks.
        if self.interest_met(s, interest, 0, 0) {
            return;
        }
        let task = Task {
            id,
            side: s,
            patron: Some(k),
            interest,
            suggestion: Some(town),
            issued: tick,
            deadline: tick + days * DAY,
            reward,
            penalty: none,
            reply: None,
            state: TaskState::Open,
            base: 0,
            progress: 0,
            halved: false,
            text: format!("{text} Within {days} days. Reward: {}.", reward.describe()),
        };
        self.campaign.as_mut().expect("campaign").politics.as_mut().expect("politics").tasks.push(task);
    }
}

/// "the Court looks to you..." begins a sentence: "The Court looks to you...".
fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Pay stakes to a side and write the ledger.
fn apply(c: &mut crate::campaign::Campaign, side: Side, st: Stakes, tick: u64, cause: Cause) {
    let purse = &mut c.purse[side.idx()];
    purse.money += st.money;
    purse.recruits += st.recruits;
    purse.points += st.points;
    let p = c.politics.as_mut().expect("politics");
    let g = &mut p.govs[side.idx()];
    let before = (g.standing, g.will);
    g.standing = (g.standing + st.standing).clamp(0, 100);
    g.will = (g.will + st.will).clamp(0, WILL_FULL + 500);
    let (ds, dw) = (g.standing - before.0, g.will - before.1);
    if ds != 0 || dw != 0 || st.money > 0 || st.recruits > 0 || st.points > 0 || st.papers {
        p.ledger.push(Entry { tick, side, standing: ds, will: dw, cause });
    }
}
