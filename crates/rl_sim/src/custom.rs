//! M7: customisation. Procedural nations, uniforms that matter, officer
//! traits, and flank companies drawn off into elite battalions.
//!
//! Everything here changes a physical number the rest of the sim already
//! uses; nothing is a hidden multiplier on damage:
//!
//! - **Colour of the coat** (mechanic 10). A coat that stands out against
//!   the ground behind it is spotted further off: sight range against a
//!   battalion runs from 80% (rifle green in a wood) to 115% (white on
//!   green fields). Bright coats rally faster, because officers can find
//!   their men: resolve comes back up to 30% quicker.
//! - **Friendly fire in the smoke** (mechanic 9). A friendly battalion seen
//!   through thick smoke at range is known by its coat. If that coat looks
//!   like the enemy's, a battalion may take it for the enemy and fire on it
//!   until the smoke thins or it comes close enough to see the facings.
//! - **Officer traits.** Bold, cautious, quick, plodding, steady and
//!   inspiring officers turn into aggression, caution, staff time, stress
//!   and rally rate (see [`Trait`]).
//! - **Flank companies as elites** (mechanic 8). `Command::FormElites`
//!   takes the best company of up to six battalions into a combined
//!   battalion of picked men. It is superb, but every parent is shakier for
//!   the loss of its steadiest men.
//!
//! A sim that has not been dressed ([`Custom::dressed`] false, as in the
//! measurement scenarios of M1 to M6) runs exactly as before: every factor
//! is one and no random number is drawn.

use crate::campaign::Path;
use crate::{Arm, Morale, Side, Sim, SoldierState, TICKS_PER_SEC};
use rl_core::{Fx, ONE, Rng, StateHasher, Stream, V2, fx, fxi, mix64, stream_seed};
use rl_world::Ground;

/// A colour, 0..255 a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
    pub fn parse(s: &str) -> Option<Rgb> {
        let h = s.strip_prefix('#').unwrap_or(s);
        if h.len() != 6 {
            return named(s);
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        Some(Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
    /// City-block distance between two colours, 0..765.
    pub fn dist(self, o: Rgb) -> i64 {
        (self.0 as i64 - o.0 as i64).abs() + (self.1 as i64 - o.1 as i64).abs() + (self.2 as i64 - o.2 as i64).abs()
    }
    /// Perceived lightness, 0..255.
    pub fn luma(self) -> i64 {
        (299 * self.0 as i64 + 587 * self.1 as i64 + 114 * self.2 as i64) / 1000
    }
    /// Colourfulness, 0..255.
    pub fn chroma(self) -> i64 {
        let (a, b, c) = (self.0 as i64, self.1 as i64, self.2 as i64);
        a.max(b).max(c) - a.min(b).min(c)
    }
    /// How vivid it reads at a distance, 0..255: light or strongly coloured.
    pub fn vivid(self) -> i64 {
        (self.luma() + self.chroma()) / 2
    }
}

/// Coat colours of the period, by name.
pub const PALETTE: [(&str, Rgb); 12] = [
    ("white", Rgb(232, 230, 220)),
    ("dark-blue", Rgb(32, 42, 96)),
    ("red", Rgb(176, 32, 30)),
    ("dark-green", Rgb(38, 66, 42)),
    ("prussian-blue", Rgb(24, 30, 58)),
    ("grey", Rgb(128, 128, 122)),
    ("brown", Rgb(98, 68, 44)),
    ("light-blue", Rgb(108, 150, 200)),
    ("buff", Rgb(214, 190, 140)),
    ("black", Rgb(26, 26, 28)),
    ("yellow", Rgb(222, 184, 40)),
    ("crimson", Rgb(140, 20, 52)),
];

fn named(s: &str) -> Option<Rgb> {
    PALETTE.iter().find(|(n, _)| *n == s).map(|(_, c)| *c)
}

/// The name of a palette colour, or its hex code.
pub fn colour_name(c: Rgb) -> String {
    PALETTE.iter().find(|(_, p)| *p == c).map_or(c.hex(), |(n, _)| n.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Headgear {
    Shako,
    Bicorne,
    Helmet,
    Bearskin,
    Cap,
}

impl Headgear {
    pub const ALL: [Headgear; 5] = [Headgear::Shako, Headgear::Bicorne, Headgear::Helmet, Headgear::Bearskin, Headgear::Cap];
    pub fn name(self) -> &'static str {
        match self {
            Headgear::Shako => "shako",
            Headgear::Bicorne => "bicorne",
            Headgear::Helmet => "helmet",
            Headgear::Bearskin => "bearskin",
            Headgear::Cap => "cap",
        }
    }
    pub fn parse(s: &str) -> Option<Headgear> {
        Headgear::ALL.into_iter().find(|h| h.name() == s)
    }
}

/// How a battalion is dressed. The coat decides how it is seen; facings and
/// trousers are for the eye (and for telling friend from foe up close).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Uniform {
    pub coat: Rgb,
    pub facings: Rgb,
    pub trousers: Rgb,
    pub headgear: Headgear,
}

impl Uniform {
    pub fn plain(coat: Rgb) -> Uniform {
        Uniform { coat, facings: coat, trousers: Rgb(220, 216, 200), headgear: Headgear::Shako }
    }
}

/// An officer's character. Each changes a stated physical number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Trait {
    /// Aggression +0.25: he goes in with the bayonet sooner.
    Bold,
    /// Caution +0.25, aggression -0.15: he forms square earlier and deploys.
    Cautious,
    /// Staff time x0.6: orders flow sooner after a new intent.
    Quick,
    /// Staff time x1.5.
    Plodding,
    /// His battalions take 15% less stress from fire and threat.
    Steady,
    /// Battalions within 300 m of him rally 50% faster.
    Inspiring,
}

impl Trait {
    pub const ALL: [Trait; 6] = [Trait::Bold, Trait::Cautious, Trait::Quick, Trait::Plodding, Trait::Steady, Trait::Inspiring];
    pub fn name(self) -> &'static str {
        match self {
            Trait::Bold => "bold",
            Trait::Cautious => "cautious",
            Trait::Quick => "quick",
            Trait::Plodding => "plodding",
            Trait::Steady => "steady",
            Trait::Inspiring => "inspiring",
        }
    }
    pub fn parse(s: &str) -> Option<Trait> {
        Trait::ALL.into_iter().find(|t| t.name() == s)
    }
    /// Traits that cannot go together.
    fn clashes(self, o: Trait) -> bool {
        matches!((self, o), (Trait::Bold, Trait::Cautious) | (Trait::Cautious, Trait::Bold) | (Trait::Quick, Trait::Plodding) | (Trait::Plodding, Trait::Quick))
    }
    /// (aggression, caution, staff seconds) after this trait.
    pub fn apply(self, aggression: Fx, caution: Fx, staff_s: i64) -> (Fx, Fx, i64) {
        match self {
            Trait::Bold => ((aggression + fx(25, 100)).min(ONE), caution, staff_s),
            Trait::Cautious => ((aggression - fx(15, 100)).max(Fx::ZERO), (caution + fx(25, 100)).min(ONE), staff_s),
            Trait::Quick => (aggression, caution, staff_s * 6 / 10),
            Trait::Plodding => (aggression, caution, staff_s * 3 / 2),
            _ => (aggression, caution, staff_s),
        }
    }
}

/// A procedural nation: its name, how its army dresses, the doctrine path
/// it leans to, and what kind of officers it breeds (weights per trait).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nation {
    pub name: String,
    pub adjective: String,
    pub foot: Uniform,
    pub horse: Uniform,
    pub guns: Uniform,
    pub leaning: Path,
    /// Chance per mille that an officer has each trait (`Trait as usize`).
    pub culture: [u16; 6],
}

const ONSETS: [&str; 16] = ["Bra", "Ost", "Val", "Kor", "Lis", "Tre", "Mar", "Sal", "Hel", "Dor", "Gal", "Vin", "Ard", "Pol", "Ser", "Wen"];
const MIDDLES: [&str; 8] = ["an", "er", "ov", "il", "ar", "en", "us", "or"];
const ENDS: [&str; 8] = ["ia", "ark", "and", "ena", "ovia", "esse", "heim", "ary"];

fn pick<T: Copy>(r: &mut Rng, xs: &[T]) -> T {
    xs[r.below(xs.len() as u64) as usize]
}

impl Nation {
    /// Nation `k` of the world `seed`. The two sides of a campaign are
    /// nations 0 and 1, and their coats always differ.
    pub fn generate(seed: u64, k: u64) -> Nation {
        let mut r = Rng::new(stream_seed(seed, Stream::Scenario, 0x4E47 + k));
        let stem = format!("{}{}", pick(&mut r, &ONSETS), pick(&mut r, &MIDDLES));
        let end = pick(&mut r, &ENDS);
        let name = format!("{stem}{end}");
        let adjective = match end {
            "ia" | "ovia" | "ena" => format!("{stem}ian"),
            "esse" => format!("{stem}ois"),
            _ => format!("{stem}ish"),
        };
        // Nations of one world take coats that cannot be mistaken for each
        // other's: nation k picks among the coats far enough from every
        // earlier nation's.
        let earlier: Vec<Rgb> = (0..k).map(|j| Nation::generate(seed, j).foot.coat).collect();
        let open: Vec<usize> = (0..8).filter(|&i| earlier.iter().all(|c| c.dist(PALETTE[i].1) >= MISTAKEN_DIST)).collect();
        let base = (mix64(seed ^ 0xC0A7) % 8) as usize;
        let coat_ix = if open.is_empty() { (base + k as usize) % 8 } else { open[(base + r.below(open.len() as u64) as usize) % open.len()] };
        let coat = PALETTE[coat_ix].1;
        let facings = loop {
            let c = PALETTE[r.below(PALETTE.len() as u64) as usize].1;
            if c.dist(coat) > 150 {
                break c;
            }
        };
        let trousers = pick(&mut r, &[Rgb(220, 216, 200), Rgb(128, 128, 122), coat, Rgb(214, 190, 140)]);
        let headgear = pick(&mut r, &[Headgear::Shako, Headgear::Shako, Headgear::Bicorne, Headgear::Helmet]);
        let foot = Uniform { coat, facings, trousers, headgear };
        let horse_coat = PALETTE[(coat_ix + 1 + r.below(3) as usize) % PALETTE.len()].1;
        let horse = Uniform { coat: horse_coat, facings, trousers, headgear: pick(&mut r, &[Headgear::Helmet, Headgear::Shako, Headgear::Bearskin]) };
        let guns = Uniform { coat: pick(&mut r, &[coat, PALETTE[1].1, PALETTE[6].1]), facings: Rgb(176, 32, 30), trousers, headgear: Headgear::Shako };
        let leaning = Path::CLASSIC[r.below(3) as usize];
        let mut culture = [0u16; 6];
        for c in culture.iter_mut() {
            *c = 80 + r.below(220) as u16;
        }
        // The leaning shapes the officers: shock breeds the bold, guns the careful.
        match leaning {
            Path::Shock => culture[Trait::Bold as usize] += 200,
            Path::Guns => culture[Trait::Cautious as usize] += 200,
            Path::Fire | Path::Light => culture[Trait::Steady as usize] += 200,
            Path::Horse => culture[Trait::Bold as usize] += 200,
        }
        Nation { name, adjective, foot, horse, guns, leaning, culture }
    }

    /// The uniform this nation gives an arm.
    pub fn dress(&self, kind: Arm) -> Uniform {
        match kind {
            Arm::Infantry => self.foot,
            Arm::Cavalry => self.horse,
            Arm::Artillery => self.guns,
        }
    }

    /// Traits for officer `id`, drawn from the culture (at most two, none clashing).
    pub fn officer_traits(&self, seed: u64, id: u64) -> Vec<Trait> {
        let mut r = Rng::new(stream_seed(seed, Stream::Command, 0x7A17 + id));
        let mut out: Vec<Trait> = Vec::new();
        for t in Trait::ALL {
            if out.len() < 2 && r.below(1000) < self.culture[t as usize] as u64 && !out.iter().any(|o| o.clashes(t)) {
                out.push(t);
            }
        }
        out
    }
}

/// The ground colour behind a unit, as seen from a distance.
fn ground_colour(g: Ground, snow: bool) -> Rgb {
    if snow && !matches!(g, Ground::Town | Ground::Forest | Ground::Sea | Ground::Lake | Ground::River) {
        return Rgb(232, 234, 240);
    }
    match g {
        Ground::Forest | Ground::Swamp => Rgb(44, 68, 40),
        Ground::Town | Ground::Fort | Ground::Road | Ground::Bridge => Rgb(128, 118, 104),
        Ground::Rock | Ground::Alpine => Rgb(124, 120, 114),
        Ground::Heath | Ground::Marsh => Rgb(108, 96, 70),
        _ => Rgb(96, 120, 62),
    }
}

/// Sight range factor against a coat on this ground, per mille: 800 (lost
/// against it) to 1150 (stands out).
pub fn conspicuity_pm(coat: Rgb, behind: Rgb) -> i64 {
    800 + (coat.dist(behind) * 350 / 450).min(350)
}

/// Rally rate factor for a coat, per mille: up to 1300 for the most vivid.
pub fn rally_pm(coat: Rgb) -> i64 {
    1000 + coat.vivid() * 300 / 255
}

/// Coats this alike (city-block distance) can be mistaken for each other in smoke.
pub const MISTAKEN_DIST: i64 = 120;
/// Friendly fire only happens beyond this range: closer, the facings show.
pub const MISTAKEN_MIN_M: i64 = 120;

/// The customisation state of a sim: who is dressed how, the officers'
/// traits, the nations, and the per-battalion factors they produce.
#[derive(Clone, Debug, Default)]
pub struct Custom {
    /// When false (measurement scenarios), nothing here has any effect.
    pub dressed: bool,
    pub nations: Vec<Nation>,
    /// Uniform per battalion id (filled as units are added).
    pub uniforms: Vec<Uniform>,
    /// Traits per officer id.
    pub traits: Vec<Vec<Trait>>,
    /// Per battalion, re-measured every second: sight factor against it,
    /// stress factor and rally factor.
    pub seen_k: Vec<Fx>,
    pub stress_k: Vec<Fx>,
    pub rally_k: Vec<Fx>,
    /// A battalion firing on a friend it took for the enemy: (friend, until tick).
    pub mistaken: Vec<Option<(u32, u64)>>,
    /// Men of each side struck by their own side's fire.
    pub friendly_hits: [u32; 2],
    /// Elite battalions formed, and the parents each drew on.
    pub elites: Vec<(u32, Vec<u32>)>,
    rng: Option<Rng>,
}

impl Custom {
    pub fn hash_into(&self, h: &mut StateHasher) {
        if !self.dressed {
            return;
        }
        for u in &self.uniforms {
            h.u64((u.coat.0 as u64) | (u.coat.1 as u64) << 8 | (u.coat.2 as u64) << 16 | (u.headgear as u64) << 24);
        }
        for t in &self.traits {
            h.u64(t.iter().fold(0u64, |a, &t| a << 4 | (t as u64 + 1)));
        }
        for m in &self.mistaken {
            h.u64(m.map_or(u64::MAX, |(f, t)| (f as u64) << 40 ^ t));
        }
        h.u64(self.friendly_hits[0] as u64 | (self.friendly_hits[1] as u64) << 32);
        h.u64(self.elites.len() as u64);
    }

    /// Sight factor against battalion `bn`.
    pub fn conspicuity(&self, bn: u32) -> Fx {
        if self.dressed { self.seen_k.get(bn as usize).copied().unwrap_or(ONE) } else { ONE }
    }
    pub fn stress(&self, bn: usize) -> Fx {
        if self.dressed { self.stress_k.get(bn).copied().unwrap_or(ONE) } else { ONE }
    }
    pub fn rally(&self, bn: usize) -> Fx {
        if self.dressed { self.rally_k.get(bn).copied().unwrap_or(ONE) } else { ONE }
    }
    pub fn uniform(&self, bn: u32) -> Option<Uniform> {
        self.uniforms.get(bn as usize).copied()
    }
    pub fn officer_traits(&self, officer: u32) -> &[Trait] {
        self.traits.get(officer as usize).map_or(&[], |t| t.as_slice())
    }
}

impl Sim {
    /// Dress this sim: nations from the world seed (or the ones given), a
    /// uniform for every battalion from its side's nation, and traits for
    /// every officer from its nation's culture (applied to his temper).
    /// Units and officers added later are dressed as they come.
    pub fn dress(&mut self, nations: Option<[Nation; 2]>) {
        let nations = nations.unwrap_or_else(|| [Nation::generate(self.world.params.seed, 0), Nation::generate(self.world.params.seed, 1)]);
        self.custom.nations = nations.to_vec();
        self.custom.dressed = true;
        self.custom.rng = Some(Rng::new(stream_seed(self.seed, Stream::Fire, 0x55_0C)));
        self.custom.uniforms.clear();
        self.custom.traits.clear();
        self.sync_custom();
        // Traits of officers already present.
        for o in 0..self.officers.len() {
            let t = self.custom.nations[self.officers[o].side.idx()].officer_traits(self.seed, o as u64);
            self.give_traits(o as u32, t);
        }
    }

    /// Give officer `o` these traits, replacing any he had, and set his
    /// aggression, caution and staff time from them.
    pub fn give_traits(&mut self, o: u32, traits: Vec<Trait>) {
        let c = &mut self.custom;
        if c.traits.len() <= o as usize {
            c.traits.resize(o as usize + 1, Vec::new());
        }
        // Undo old traits by re-deriving from the officer's base temper.
        let off = &mut self.officers[o as usize];
        let (mut a, mut k, mut s) = (off.aggression, off.caution, off.staff_s);
        for t in &c.traits[o as usize] {
            (a, k, s) = undo(*t, a, k, s);
        }
        for t in &traits {
            (a, k, s) = t.apply(a, k, s);
        }
        (off.aggression, off.caution, off.staff_s) = (a, k, s);
        c.traits[o as usize] = traits;
    }

    /// Bring the customisation tables up to date with units and officers
    /// just added (scenario builders call this).
    pub fn custom_sync_public(&mut self) {
        self.sync_custom();
    }

    /// Keep per-battalion tables as long as the battalion list (regiments
    /// raised on campaign, elites formed) and dress new units.
    fn sync_custom(&mut self) {
        if !self.custom.dressed {
            return;
        }
        let n = self.bns.len();
        while self.custom.uniforms.len() < n {
            let b = &self.bns[self.custom.uniforms.len()];
            let u = self.custom.nations[b.side.idx()].dress(b.kind);
            self.custom.uniforms.push(u);
        }
        while self.custom.traits.len() < self.officers.len() {
            let o = self.custom.traits.len();
            self.custom.traits.push(Vec::new());
            let t = self.custom.nations[self.officers[o].side.idx()].officer_traits(self.seed, o as u64);
            self.give_traits(o as u32, t);
        }
        let c = &mut self.custom;
        c.seen_k.resize(n, ONE);
        c.stress_k.resize(n, ONE);
        c.rally_k.resize(n, ONE);
        c.mistaken.resize(n, None);
    }

    /// Once a second: re-measure each battalion's sight, stress and rally factors.
    pub(crate) fn custom_step(&mut self) {
        if !self.custom.dressed || !self.tick.is_multiple_of(TICKS_PER_SEC as u64) {
            return;
        }
        self.sync_custom();
        let snow = self.weather.conditions().snow_cm > 0;
        // Steady and inspiring officers: who they cover.
        let mut steady = vec![false; self.bns.len()];
        let mut inspired = vec![false; self.bns.len()];
        for o in &self.officers {
            let traits = self.custom.officer_traits(o.id);
            if traits.contains(&Trait::Steady) {
                for &u in &o.units {
                    steady[u as usize] = true;
                }
            }
            if traits.contains(&Trait::Inspiring) {
                for b in self.bns.iter().filter(|b| b.side == o.side && b.pos.dist(o.pos) < fxi(300)) {
                    inspired[b.id as usize] = true;
                }
            }
        }
        for i in 0..self.bns.len() {
            let b = &self.bns[i];
            if b.alive == 0 || b.aggregated {
                continue;
            }
            let coat = self.custom.uniforms[i].coat;
            let behind = ground_colour(self.world.ground_at(b.pos), snow);
            self.custom.seen_k[i] = fx(conspicuity_pm(coat, behind), 1000);
            self.custom.stress_k[i] = if steady[i] { fx(85, 100) } else { ONE };
            let rally = fx(rally_pm(coat), 1000);
            self.custom.rally_k[i] = if inspired[i] { rally * fx(15, 10) } else { rally };
        }
        // Mistakes end when the smoke clears or the friend comes close.
        for i in 0..self.bns.len() {
            if let Some((f, until)) = self.custom.mistaken[i]
                && (self.tick >= until || self.bns[i].pos.dist(self.bns[f as usize].pos) < fxi(MISTAKEN_MIN_M) || self.bns[f as usize].alive == 0)
            {
                self.custom.mistaken[i] = None;
            }
        }
    }

    /// Friendly fire: after targets are chosen, a battalion with a friend in
    /// its arc of fire, seen through smoke at range in a coat like the
    /// enemy's, may take the friend for the enemy. Rolled every ten seconds
    /// per battalion; a mistake lasts until the smoke thins (at most a
    /// minute) or the friend comes within 120 m.
    pub(crate) fn mistake_targets(&mut self) {
        if !self.custom.dressed {
            return;
        }
        self.sync_custom();
        let roll = self.tick.is_multiple_of(10 * TICKS_PER_SEC as u64);
        for i in 0..self.bns.len() {
            if let Some((f, _)) = self.custom.mistaken[i] {
                if self.bns[i].target.is_some() {
                    self.bns[i].target = Some(f);
                }
                continue;
            }
            let b = &self.bns[i];
            if !roll || b.target.is_none() || b.kind == Arm::Cavalry || b.morale == Morale::Routing {
                continue;
            }
            let enemy = b.target.expect("checked") as usize;
            let enemy_coat = self.custom.uniforms[enemy].coat;
            let range = b.pos.dist(self.bns[enemy].pos);
            let candidate = self
                .bns
                .iter()
                .filter(|o| o.side == b.side && o.id != b.id && o.alive > 0 && !o.aggregated)
                .filter(|o| {
                    let to = o.pos - b.pos;
                    let d = to.len();
                    d > fxi(MISTAKEN_MIN_M) && d <= range + fxi(100) && to.norm().dot(b.facing) > fx(8, 10)
                })
                .filter(|o| self.custom.uniforms[o.id as usize].coat.dist(enemy_coat) < MISTAKEN_DIST)
                .map(|o| (o.id, o.pos))
                .min_by_key(|&(_, p)| p.dist(b.pos));
            let Some((f, fpos)) = candidate else { continue };
            let smoke = self.smoke.obscuration(b.pos, fpos);
            if smoke < fx(3, 10) {
                continue;
            }
            let alike = fxi(MISTAKEN_DIST - self.custom.uniforms[f as usize].coat.dist(enemy_coat)) / fxi(MISTAKEN_DIST);
            let p = smoke * alike / fxi(2);
            let rng = self.custom.rng.as_mut().expect("dressed sims have the rng");
            if rng.chance(p) {
                self.custom.mistaken[i] = Some((f, self.tick + 60 * TICKS_PER_SEC as u64));
                self.bns[i].target = Some(f);
            }
        }
    }

    /// M7, mechanic 8: take the best company (by the battalion's quality,
    /// its first company) of each parent battalion into one combined
    /// battalion of picked men. The elite's quality is the best parent's plus
    /// 0.2 (at most 1.4); each parent loses 0.1 quality and a company.
    pub(crate) fn form_elites(&mut self, side: Side, parents: &[u32], name: &str) -> Option<u32> {
        let parents: Vec<u32> = parents
            .iter()
            .copied()
            .filter(|&p| {
                let b = &self.bns[p as usize];
                b.side == side && b.kind == Arm::Infantry && b.alive > 0 && b.slots.companies > 2 && !b.aggregated && b.road.is_none()
            })
            .collect();
        if parents.len() < 2 {
            return None;
        }
        let per = self.bns[parents[0] as usize].slots.per_company;
        let mut centre = V2::ZERO;
        let mut best_q = Fx::ZERO;
        let mut picked: Vec<(u32, usize)> = Vec::new();
        for &p in &parents {
            let b = &self.bns[p as usize];
            centre = centre + b.pos.scale(ONE / fxi(parents.len() as i64));
            best_q = best_q.max(b.quality);
            // The flank company: the last company's slots of a battalion
            // (grenadiers stood on the right of the line).
            let (first, men, per_b) = (b.first as usize, b.men as usize, b.slots.per_company as usize);
            let co = b.slots.companies as usize - 1;
            for k in first..first + men {
                if (self.soldiers.slot[k] as usize) / per_b == co && self.soldiers.state[k] == SoldierState::Ok {
                    picked.push((p, k));
                }
            }
        }
        let facing = self.bns[parents[0] as usize].facing;
        let companies = parents.len() as u32;
        let id = self.add_unit(side, Arm::Infantry, name, centre - facing.scale(fxi(120)), facing, crate::Formation::Column, companies, per);
        // The new battalion's men stand where the picked men stood; the
        // picked men leave their parents (counted as gone, not as losses).
        let e_first = self.bns[id as usize].first as usize;
        let e_men = self.bns[id as usize].men as usize;
        let mut taken = 0usize;
        for (slot_ix, &(p, k)) in picked.iter().enumerate().take(e_men) {
            self.soldiers.pos[e_first + slot_ix] = self.soldiers.pos[k];
            self.soldiers.state[k] = SoldierState::Gone;
            self.bns[p as usize].alive -= 1;
            taken += 1;
        }
        // Empty slots if the parents' flank companies were short.
        for k in e_first + taken..e_first + e_men {
            self.soldiers.state[k] = SoldierState::Gone;
        }
        self.bns[id as usize].alive = taken as u32;
        self.bns[id as usize].quality = (best_q + fx(2, 10)).min(fx(14, 10));
        for &p in &parents {
            let b = &mut self.bns[p as usize];
            b.quality = (b.quality - fx(1, 10)).max(fx(5, 10));
            // Close up on the companies that are left.
            b.slots.companies -= 1;
        }
        for &p in &parents {
            self.reslot(p);
        }
        self.sync_custom();
        if self.custom.dressed {
            // Picked men wear their own nation's coat, with bearskins.
            let mut u = self.custom.nations[side.idx()].foot;
            u.headgear = Headgear::Bearskin;
            self.custom.uniforms[id as usize] = u;
        }
        self.custom.elites.push((id, parents));
        Some(id)
    }

    /// Give a battalion's men who are still in the ranks the first slots of
    /// its formation, in order, so the ranks close up.
    fn reslot(&mut self, bn: u32) {
        let b = &self.bns[bn as usize];
        let (first, men) = (b.first as usize, b.men as usize);
        let mut next = 0u32;
        for k in first..first + men {
            if self.soldiers.state[k] == SoldierState::Ok {
                self.soldiers.slot[k] = next;
                next += 1;
            }
        }
        for k in first..first + men {
            if self.soldiers.state[k] != SoldierState::Ok {
                self.soldiers.slot[k] = next;
                next += 1;
            }
        }
    }
}

/// The inverse of [`Trait::apply`] (for replacing traits).
fn undo(t: Trait, aggression: Fx, caution: Fx, staff_s: i64) -> (Fx, Fx, i64) {
    match t {
        Trait::Bold => ((aggression - fx(25, 100)).max(Fx::ZERO), caution, staff_s),
        Trait::Cautious => ((aggression + fx(15, 100)).min(ONE), (caution - fx(25, 100)).max(Fx::ZERO), staff_s),
        Trait::Quick => (aggression, caution, staff_s * 10 / 6),
        Trait::Plodding => (aggression, caution, staff_s * 2 / 3),
        _ => (aggression, caution, staff_s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nations_are_deterministic_and_dress_differently() {
        for seed in [1u64, 7, 1809, 99_999] {
            let a = Nation::generate(seed, 0);
            let b = Nation::generate(seed, 1);
            assert_eq!(a, Nation::generate(seed, 0));
            assert_ne!(a.foot.coat, b.foot.coat, "seed {seed}");
            assert!(a.foot.coat.dist(b.foot.coat) >= MISTAKEN_DIST || seed == 0, "seed {seed}: two sides must not share a coat");
            assert!(!a.name.is_empty() && a.name != b.name || seed == 0);
        }
    }

    #[test]
    fn green_hides_in_woods_and_white_shows_on_fields() {
        let green = named("dark-green").unwrap();
        let white = named("white").unwrap();
        let wood = ground_colour(Ground::Forest, false);
        let field = ground_colour(Ground::Field, false);
        assert!(conspicuity_pm(green, wood) <= 820);
        assert!(conspicuity_pm(white, field) >= 1100);
        assert!(rally_pm(named("red").unwrap()) > rally_pm(green));
    }

    #[test]
    fn traits_change_temper_and_undo() {
        let (a, c, s) = Trait::Bold.apply(fx(3, 10), fx(5, 10), 20);
        assert_eq!((a, c, s), (fx(55, 100), fx(5, 10), 20));
        assert_eq!(Trait::Quick.apply(a, c, s).2, 12);
        assert_eq!(undo(Trait::Bold, a, c, s), (fx(3, 10), fx(5, 10), 20));
    }
}
