//! The island's past, simulated in five-year steps from the first landing to
//! 1805: peoples arrive by sea, found settlements where the soil, water and
//! ore are good, grow, trade, lay roads where the traffic runs, quarrel,
//! raid, besiege and conquer, raise castles and abbeys, open mines that
//! later fail, and suffer plague, famine, flood and fire. What survives is
//! the island the campaign is fought on: its towns and their ranks, the
//! roads between them, the ruins, castles and abbeys left in the country,
//! and a chronicle of who did what, where and when.
//!
//! Everything is integer maths on the world's seed, so the same settings
//! always give the same past. The record stays on `World::history` for the
//! game to read (place notes, objectives, a chronicle screen).

use crate::geology::dist_m;
use crate::names;
use crate::noise::value_noise;
use crate::{Ground, Settlement, World};
use rl_core::{Rng, Stream, V2, lattice, stream_seed};
use std::cmp::Reverse;

/// The year the chronicle ends: the eve of the campaign.
pub const PRESENT_YEAR: i32 = 1805;
const STEP_YEARS: i32 = 5;

#[derive(Clone, Debug)]
pub struct People {
    /// Their own name for themselves (also the realm's name).
    pub name: String,
    /// "the Hrafnings".
    pub folk: String,
    /// Index of the tongue their place names are in.
    pub lang: u8,
    pub faith: String,
    pub arrived: i32,
    /// Where they first came ashore (or, for the first, settled).
    pub landing: (i32, i32),
    /// Map colour, sRGB.
    pub colour: [u8; 3],
    /// Still a people with towns of their own at the present.
    pub endures: bool,
    /// Index of the people who absorbed them, if they fell.
    pub absorbed_by: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Founder,
    Ruler,
    Warlord,
    Saint,
    Builder,
    Merchant,
}

#[derive(Clone, Debug)]
pub struct Figure {
    pub name: String,
    pub epithet: String,
    pub people: u8,
    pub born: i32,
    pub died: i32,
    pub role: Role,
}

impl Figure {
    pub fn full_name(&self) -> String {
        if self.epithet.is_empty() { self.name.clone() } else { format!("{} {}", self.name, self.epithet) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteKind {
    Settlement,
    Castle,
    Abbey,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteState {
    /// Lived in at the present.
    Living,
    /// Abandoned or destroyed: ruins on the ground.
    Ruined,
}

#[derive(Clone, Debug)]
pub struct Site {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub kind: SiteKind,
    pub founded: i32,
    /// The people who founded it and the people who hold it now (or last did).
    pub founders: u8,
    pub holder: u8,
    pub pop: u32,
    pub peak_pop: u32,
    pub state: SiteState,
    /// The year it was abandoned or destroyed.
    pub ended: Option<i32>,
    pub walled: bool,
    pub port: bool,
    pub river: bool,
    /// The deposit it was founded to work (index into `World::deposits`).
    pub mine: Option<u16>,
    /// The mine was worked out.
    pub mine_failed: bool,
    /// Times it was taken, sacked or besieged.
    pub sieges: u16,
    /// Granted the rights of a town at some time.
    pub chartered: bool,
    /// Its settlement in `World::settlements`, if it lives as one.
    pub settlement: Option<u16>,
    /// Capacity from the land around it (people).
    base_cap: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Arrival,
    Founding,
    Charter,
    Walls,
    CastleRaised,
    AbbeyFounded,
    AbbeyDissolved,
    MineOpened,
    MineWorkedOut,
    RoadBuilt,
    Bridge,
    Accession,
    WarDeclared,
    Peace,
    Raid,
    Siege,
    Conquest,
    Sacked,
    Abandoned,
    PeopleFell,
    Union,
    Plague,
    Famine,
    Flood,
    Fire,
    Storm,
    Golden,
    Capital,
    Revolt,
    /// The present: the war on the continent reaches the island.
    Eve,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub year: i32,
    pub kind: EventKind,
    pub site: Option<u32>,
    pub people: Option<u8>,
    pub other: Option<u8>,
    pub figure: Option<u32>,
    pub text: String,
}

/// A road laid in the past between two sites.
#[derive(Clone, Copy, Debug)]
pub struct Route {
    pub a: u32,
    pub b: u32,
    pub built: i32,
    /// Trade carried over the centuries (arbitrary units).
    pub traffic: i64,
}

#[derive(Clone, Debug, Default)]
pub struct History {
    /// The island's name.
    pub island: String,
    pub start: i32,
    pub end: i32,
    pub peoples: Vec<People>,
    pub figures: Vec<Figure>,
    pub sites: Vec<Site>,
    pub events: Vec<Event>,
    pub routes: Vec<Route>,
    /// The site that is the capital at the present.
    pub capital: Option<u32>,
    /// The people who rule the island at the present.
    pub rulers: Option<u8>,
}

impl History {
    /// Events at a site, oldest first.
    pub fn of_site(&self, site: u32) -> impl Iterator<Item = &Event> {
        self.events.iter().filter(move |e| e.site == Some(site))
    }
    /// The chronicle: "1214  text" lines, oldest first, at most `max` of the
    /// weightiest (arrivals, wars, conquests, unions, plagues, charters).
    pub fn chronicle(&self, max: usize) -> Vec<String> {
        let weight = |k: EventKind| match k {
            EventKind::Arrival | EventKind::Union | EventKind::PeopleFell | EventKind::Capital | EventKind::Eve => 0,
            EventKind::Conquest | EventKind::Sacked | EventKind::WarDeclared | EventKind::Plague => 1,
            EventKind::Charter | EventKind::CastleRaised | EventKind::AbbeyFounded | EventKind::Famine | EventKind::Golden => 2,
            EventKind::Walls | EventKind::MineOpened | EventKind::Fire | EventKind::Flood | EventKind::Revolt | EventKind::Abandoned => 3,
            _ => 4,
        };
        // The weightiest events of each century in turn, so every age of
        // the island gets its lines.
        let mut by_century: Vec<Vec<usize>> = Vec::new();
        for (i, e) in self.events.iter().enumerate() {
            let c = ((e.year - self.start).max(0) / 100) as usize;
            if by_century.len() <= c {
                by_century.resize(c + 1, Vec::new());
            }
            by_century[c].push(i);
        }
        for b in &mut by_century {
            b.sort_by_key(|&i| (Reverse(weight(self.events[i].kind) == 0), weight(self.events[i].kind), i));
            b.reverse(); // pop from the end
        }
        let mut idx = Vec::new();
        while idx.len() < max && by_century.iter().any(|b| !b.is_empty()) {
            for b in &mut by_century {
                if idx.len() < max
                    && let Some(i) = b.pop()
                {
                    idx.push(i);
                }
            }
        }
        idx.sort_by_key(|&i| (self.events[i].year, i));
        idx.iter().map(|&i| format!("{}  {}", self.events[i].year, self.events[i].text)).collect()
    }
    /// One paragraph about the island, for menus and the campaign screen.
    pub fn summary(&self) -> String {
        let living = self.sites.iter().filter(|s| s.kind == SiteKind::Settlement && s.state == SiteState::Living).count();
        let ruins = self.sites.iter().filter(|s| s.state == SiteState::Ruined).count();
        let castles = self.sites.iter().filter(|s| s.kind == SiteKind::Castle).count();
        let rulers = self.rulers.and_then(|p| self.peoples.get(p as usize)).map(|p| p.folk.clone()).unwrap_or_default();
        let cap = self.capital.and_then(|c| self.sites.get(c as usize)).map(|s| s.name.clone()).unwrap_or_default();
        let peoples: Vec<String> = self.peoples.iter().map(|p| p.folk.clone()).collect();
        format!(
            "{}: {} years settled by the {}. Ruled now by the {} from {}. {living} towns and villages, {castles} castles, {ruins} ruins.",
            self.island,
            self.end - self.start,
            join_and(&peoples),
            rulers,
            cap,
        )
    }
    /// A short note on a site: founded, by whom, what befell it.
    pub fn site_note(&self, site: u32) -> String {
        let Some(s) = self.sites.get(site as usize) else { return String::new() };
        let f = &self.peoples[s.founders as usize];
        let mut note = format!("Founded {} by the {}", s.founded, f.folk);
        if s.holder != s.founders {
            note += &format!(", held now by the {}", self.peoples[s.holder as usize].folk);
        }
        if s.sieges > 0 {
            note += &format!("; besieged or sacked {} times", s.sieges);
        }
        if let Some(y) = s.ended {
            note += &format!("; in ruins since {y}");
        }
        note + "."
    }
}

fn join_and(v: &[String]) -> String {
    match v.len() {
        0 => String::new(),
        1 => v[0].clone(),
        _ => format!("{} and {}", v[..v.len() - 1].join(", "), v[v.len() - 1]),
    }
}

/// A place a settlement could stand.
#[derive(Clone, Copy)]
struct Cand {
    x: i64,
    y: i64,
    score: i64,
    cap: i64,
    river: bool,
    coast: bool,
    /// Rise over the ground around, cm: castles want it.
    prominence: i64,
    /// Remote, high, wooded or by a lake: abbeys want it.
    seclusion: i64,
    /// Nearest deposit within reach.
    deposit: Option<u16>,
    used: bool,
}

const COLOURS: [[u8; 3]; 6] = [[168, 46, 40], [44, 84, 150], [196, 150, 40], [60, 120, 70], [120, 60, 130], [40, 130, 140]];

struct War {
    a: u8,
    b: u8,
    until: i32,
    warlord: u32,
}

struct Sim<'w> {
    w: &'w World,
    rng: Rng,
    year: i32,
    h: History,
    cands: Vec<Cand>,
    cap_live: usize,
    wars: Vec<War>,
    rulers: Vec<Option<(u32, i32)>>,
    strife: i64,
    roads: i64,
    /// Trade between sites (a < b) not yet a road: (a, b, traffic).
    trade: Vec<(u32, u32, i64)>,
    lang: Vec<usize>,
    names_used: Vec<String>,
    /// Recent trade through each site (decays), for market towns.
    hub: Vec<i64>,
    landed: Vec<bool>,
}

impl World {
    /// Run the island's history and set its settlements from what survives.
    pub(crate) fn simulate_history(&mut self) {
        let g = self.settings;
        let seed = stream_seed(self.params.seed, Stream::Settlements, 10);
        let mut rng = Rng::new(seed);
        let cands = self.history_candidates();
        let land = self.land_km2().max(1);
        let cap_live = ((land * 10 / 32).clamp(4, 80) * g.towns as i64 / 100).clamp(4, 120) as usize;
        let start = PRESENT_YEAR - g.years;
        // Tongues: shuffle which languages this island's peoples speak.
        let mut langs: Vec<usize> = (0..names::TONGUES.len()).collect();
        for i in (1..langs.len()).rev() {
            let j = rng.below(i as u64 + 1) as usize;
            langs.swap(i, j);
        }
        let mut sim = Sim {
            w: self,
            rng,
            year: start,
            h: History { start, end: PRESENT_YEAR, ..Default::default() },
            cands,
            cap_live,
            wars: Vec::new(),
            rulers: Vec::new(),
            strife: g.strife as i64,
            roads: g.roads as i64,
            trade: Vec::new(),
            lang: Vec::new(),
            names_used: Vec::new(),
            hub: Vec::new(),
            landed: Vec::new(),
        };
        // Arrival years: the first at the start, the rest spread over the
        // first two thirds of the history.
        let peoples = g.peoples.max(1) as usize;
        let mut arrivals: Vec<i32> = (0..peoples)
            .map(|p| if p == 0 { start } else { start + (g.years * 2 / 3 * p as i32 / peoples as i32) / STEP_YEARS * STEP_YEARS + sim.rng.below(4) as i32 * STEP_YEARS })
            .collect();
        arrivals.sort();
        for (p, &a) in arrivals.iter().enumerate() {
            let lang = langs[p % langs.len()];
            let (name, folk) = names::people(&mut sim.rng, lang);
            let faith = names::faith(&mut sim.rng, lang);
            sim.lang.push(lang);
            sim.landed.push(false);
            sim.rulers.push(None);
            sim.h.peoples.push(People { name, folk, lang: lang as u8, faith, arrived: a, landing: (0, 0), colour: COLOURS[p % 6], endures: true, absorbed_by: None });
        }
        while sim.year < PRESENT_YEAR {
            for p in 0..peoples {
                if !sim.landed[p] && sim.h.peoples[p].arrived <= sim.year {
                    sim.landed[p] = true;
                    sim.arrive(p as u8);
                }
            }
            sim.step();
            sim.year += STEP_YEARS;
        }
        sim.present();
        let Sim { h, .. } = sim;
        self.history = h;
        self.settlements_from_history();
    }

    /// Candidate sites on a 256 m lattice, with what each offers.
    fn history_candidates(&self) -> Vec<Cand> {
        let sp = self.params.spacing_m;
        let step = (256 / sp) as usize;
        let mut out = Vec::new();
        for j in (step..self.n - step).step_by(step) {
            for i in (step..self.n - step).step_by(step) {
                let k = self.idx(i, j);
                let h = self.height_cm[k] as i64;
                if !matches!(self.ground[k], Ground::Grass | Ground::Forest | Ground::Heath) && !(self.ground[k] == Ground::Alpine && h < 15_000) {
                    continue;
                }
                if h > 34_000 {
                    continue;
                }
                let slope = self.slope_permille(i, j);
                let (x, y) = self.sample_m(i, j);
                let (mut river, mut coast, mut lake, mut wet, mut forest) = (false, false, false, 0i64, 0i64);
                let r = 200 / sp;
                let (mut hs, mut hc) = (0i64, 0i64);
                for dj in -r..=r {
                    for di in -r..=r {
                        let a = (i as i64 + di).clamp(0, self.n as i64 - 1) as usize;
                        let b = (j as i64 + dj).clamp(0, self.n as i64 - 1) as usize;
                        let kk = self.idx(a, b);
                        match self.ground[kk] {
                            Ground::River => river = true,
                            Ground::Sea => coast = true,
                            Ground::Lake => lake = true,
                            Ground::Marsh | Ground::Swamp => wet += 1,
                            Ground::Forest => forest += 1,
                            _ => {}
                        }
                    }
                }
                // Prominence over a ring 500 m out.
                for a in 0..12i64 {
                    let (dx, dy) = crate::forts::DIRS24[(a * 2) as usize];
                    let hh = self.height_cm[self.cell_of(x + dx * 500 / 1024, y + dy * 500 / 1024)] as i64;
                    hs += hh;
                    hc += 1;
                }
                let prominence = h - hs / hc.max(1);
                let fert = self.fertility_around(x, y, 600);
                let deposit = self
                    .deposits
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| dist_m((d.x as i64, d.y as i64), (x, y)) < 900)
                    .min_by_key(|(_, d)| dist_m((d.x as i64, d.y as i64), (x, y)))
                    .map(|(i, _)| i as u16);
                let score = 2_000 - slope * 8 + river as i64 * 1_500 + coast as i64 * 800 + lake as i64 * 500 - wet * 30 - (h - 3_000).abs() / 4
                    + fert * 14
                    + deposit.map_or(0, |d| self.deposits[d as usize].kind.value() * 4)
                    + lattice(self.params.seed ^ 77, i as i64, j as i64) / 64;
                let cap = 30 + fert * 2 + river as i64 * 120 + coast as i64 * 150 + lake as i64 * 50 - slope.min(200) / 2
                    + deposit.map_or(0, |d| self.deposits[d as usize].kind.value());
                let seclusion = h / 60 + forest * 6 + lake as i64 * 400 + prominence.max(0) / 30;
                out.push(Cand { x, y, score, cap: cap.max(60), river, coast, prominence, seclusion, deposit, used: false });
            }
        }
        out.sort_by_key(|c| (Reverse(c.score), c.y, c.x));
        out
    }

    /// The living settlements become `World::settlements`, ranked by people;
    /// the capital first.
    fn settlements_from_history(&mut self) {
        let h = &mut self.history;
        let mut live: Vec<u32> = (0..h.sites.len() as u32)
            .filter(|&i| {
                let s = &h.sites[i as usize];
                s.kind == SiteKind::Settlement && s.state == SiteState::Living
            })
            .collect();
        live.sort_by_key(|&i| (Reverse(h.sites[i as usize].pop), i));
        if let Some(c) = h.capital
            && let Some(p) = live.iter().position(|&i| i == c)
        {
            let c = live.remove(p);
            live.insert(0, c);
        }
        let towns = (live.len() / 6).clamp(2, 8);
        let villages = live.len() * 4 / 10;
        self.settlements.clear();
        for (n, &si) in live.iter().enumerate() {
            let s = &mut h.sites[si as usize];
            let rank = if n < towns { 0 } else if n < towns + villages { 1 } else { 2 };
            let city = n == 0;
            let core_m = if city { 290 } else { [175i64, 100, 55][rank as usize] };
            s.settlement = Some(self.settlements.len() as u16);
            self.settlements.push(Settlement {
                name: s.name.clone(),
                pos: V2::from_int(s.x as i64, s.y as i64),
                rank,
                city,
                port: s.port,
                river: s.river,
                fortified: false,
                core_m,
                site: si,
                founded: s.founded,
                people: s.holder,
                pop: s.pop,
                walled: s.walled,
                mine: s.mine.filter(|_| !s.mine_failed),
            });
        }
    }
}

impl<'w> Sim<'w> {
    fn live(&self, i: usize) -> bool {
        let s = &self.h.sites[i];
        s.state == SiteState::Living
    }
    fn live_towns(&self) -> usize {
        self.h.sites.iter().filter(|s| s.kind == SiteKind::Settlement && s.state == SiteState::Living).count()
    }
    fn event(&mut self, kind: EventKind, site: Option<u32>, people: Option<u8>, other: Option<u8>, figure: Option<u32>, text: String) {
        self.h.events.push(Event { year: self.year, kind, site, people, other, figure, text });
    }
    fn folk(&self, p: u8) -> String {
        self.h.peoples[p as usize].folk.clone()
    }
    fn figure(&mut self, people: u8, role: Role, life: i32) -> u32 {
        let lang = self.lang[people as usize];
        let name = names::person(&mut self.rng, lang);
        let epithet = if role == Role::Saint {
            String::new()
        } else if self.rng.below(3) > 0 {
            names::epithet(&mut self.rng)
        } else {
            String::new()
        };
        let age = 20 + self.rng.below(25) as i32;
        self.h.figures.push(Figure { name, epithet, people, born: self.year - age, died: self.year + life, role });
        (self.h.figures.len() - 1) as u32
    }
    fn fname(&self, f: u32) -> String {
        self.h.figures[f as usize].full_name()
    }
    fn place_name(&mut self, lang: usize) -> String {
        for _ in 0..40 {
            let n = names::place(&mut self.rng, lang);
            if !self.names_used.contains(&n) {
                self.names_used.push(n.clone());
                return n;
            }
        }
        let n = format!("{} {}", names::place(&mut self.rng, lang), self.names_used.len());
        self.names_used.push(n.clone());
        n
    }

    /// Too close to a living site (or a ruin, unless refounding it)?
    fn crowded(&self, x: i64, y: i64, sep: i64) -> bool {
        self.h.sites.iter().any(|s| {
            let d = dist_m((s.x as i64, s.y as i64), (x, y));
            match (s.kind, s.state) {
                (SiteKind::Settlement, SiteState::Living) => d < sep,
                _ => d < 400,
            }
        })
    }

    fn found(&mut self, c: usize, people: u8, pop: u32, kind: SiteKind, founder: Option<u32>) -> u32 {
        let cand = self.cands[c];
        self.cands[c].used = true;
        let lang = self.lang[people as usize];
        let name = if kind == SiteKind::Abbey { names::abbey(&mut self.rng, lang) } else { self.place_name(lang) };
        self.h.sites.push(Site {
            name,
            x: cand.x as i32,
            y: cand.y as i32,
            kind,
            founded: self.year,
            founders: people,
            holder: people,
            pop,
            peak_pop: pop,
            state: SiteState::Living,
            ended: None,
            walled: false,
            port: cand.coast,
            river: cand.river,
            mine: if kind == SiteKind::Settlement { cand.deposit } else { None },
            mine_failed: false,
            sieges: 0,
            chartered: false,
            settlement: None,
            base_cap: cand.cap,
        });
        let id = (self.h.sites.len() - 1) as u32;
        let _ = founder;
        id
    }

    /// A people comes ashore (or, the first, is found already settled).
    fn arrive(&mut self, p: u8) {
        let first = p == 0;
        let others: Vec<(i64, i64)> = self.h.sites.iter().filter(|s| s.state == SiteState::Living).map(|s| (s.x as i64, s.y as i64)).collect();
        // The landing: a good coastal site far from everyone else.
        let mut best: Option<(i64, usize)> = None;
        for (i, c) in self.cands.iter().enumerate() {
            if c.used || (!c.coast && !first) || self.crowded(c.x, c.y, 1_150) {
                continue;
            }
            let far = others.iter().map(|&o| dist_m(o, (c.x, c.y))).min().unwrap_or(20_000).min(8_000);
            let s = c.score + far / 2 + if first && c.river { 800 } else { 0 };
            if best.is_none_or(|b| s > b.0) {
                best = Some((s, i));
            }
        }
        let leader = { let life = 25 + self.rng.below(20) as i32; self.figure(p, Role::Founder, life) };
        self.rulers[p as usize] = Some((leader, self.year + 20 + self.rng.below(15) as i32));
        let folk = self.folk(p);
        match best {
            Some((_, c)) => {
                let site = self.found(c, p, if first { 200 } else { 450 }, SiteKind::Settlement, Some(leader));
                let (x, y) = (self.h.sites[site as usize].x, self.h.sites[site as usize].y);
                self.h.peoples[p as usize].landing = (x, y);
                let name = self.h.sites[site as usize].name.clone();
                let who = self.fname(leader);
                let text = if first {
                    format!("The {folk} under {who} settled at {name}, the first of the island's peoples to till its soil.")
                } else {
                    format!("The {folk}, worshippers of {}, came ashore under {who} and founded {name}.", self.h.peoples[p as usize].faith)
                };
                self.event(EventKind::Arrival, Some(site), Some(p), None, Some(leader), text);
            }
            None => {
                // No room: they come as conquerors of the weakest coastal town.
                let target = (0..self.h.sites.len())
                    .filter(|&i| self.live(i) && self.h.sites[i].port && self.h.sites[i].kind == SiteKind::Settlement)
                    .min_by_key(|&i| (self.h.sites[i].pop, i));
                if let Some(t) = target {
                    let old = self.h.sites[t].holder;
                    self.h.sites[t].holder = p;
                    self.h.sites[t].sieges += 1;
                    let (x, y) = (self.h.sites[t].x, self.h.sites[t].y);
                    self.h.peoples[p as usize].landing = (x, y);
                    let name = self.h.sites[t].name.clone();
                    let who = self.fname(leader);
                    let text = format!("The {folk} under {who} fell on {name} from the sea and took it from the {}.", self.folk(old));
                    self.event(EventKind::Arrival, Some(t as u32), Some(p), Some(old), Some(leader), text);
                    self.declare_war(p, old);
                }
            }
        }
    }

    fn declare_war(&mut self, a: u8, b: u8) {
        if self.wars.iter().any(|w| (w.a == a && w.b == b) || (w.a == b && w.b == a)) {
            return;
        }
        let warlord = { let life = 10 + self.rng.below(20) as i32; self.figure(a, Role::Warlord, life) };
        let until = self.year + STEP_YEARS * (1 + self.rng.below(4) as i32);
        let text = format!("War between the {} and the {}; {} led the {} host.", self.folk(a), self.folk(b), self.fname(warlord), self.folk(a));
        self.event(EventKind::WarDeclared, None, Some(a), Some(b), Some(warlord), text);
        self.wars.push(War { a, b, until, warlord });
    }

    fn step(&mut self) {
        self.rule();
        self.grow();
        self.expand();
        self.mines();
        self.abbeys();
        self.trade();
        self.strife();
        self.revolts();
        self.disasters();
    }

    /// Rulers die and are succeeded.
    fn rule(&mut self) {
        // Lords raise castles in peace too, against raiders and rivals.
        if (self.rng.below(10_000) as i64) < self.strife * 25 {
            let p = self.rng.below(self.h.peoples.len() as u64) as u8;
            if self.landed[p as usize]
                && self.h.peoples[p as usize].endures
                && let Some(seat) = self.seat(p)
            {
                let (x, y) = (self.h.sites[seat].x as i64, self.h.sites[seat].y as i64);
                let (dx, dy) = crate::forts::DIRS24[self.rng.below(24) as usize];
                self.raise_castle(p, x + dx * 2_000 / 1024, y + dy * 2_000 / 1024);
            }
        }
        for p in 0..self.h.peoples.len() {
            if !self.h.peoples[p].endures || !self.landed[p] {
                continue;
            }
            if let Some((_, until)) = self.rulers[p]
                && until <= self.year
            {
                let r = { let life = 10 + self.rng.below(30) as i32; self.figure(p as u8, Role::Ruler, life) };
                self.rulers[p] = Some((r, self.year + 10 + self.rng.below(30) as i32));
                let text = format!("{} became lord of the {}.", self.fname(r), self.folk(p as u8));
                self.event(EventKind::Accession, None, Some(p as u8), None, Some(r), text);
            }
        }
    }

    fn cap(&self, i: usize) -> i64 {
        let s = &self.h.sites[i];
        let mut cap = s.base_cap;
        if let Some(d) = s.mine
            && s.mine_failed
        {
            cap -= self.w.deposits[d as usize].kind.value();
        }
        // Market towns: trade through the place, and the lord's seat.
        let hub = (crate::isqrt(self.hub.get(i).copied().unwrap_or(0)) / 3).min(500);
        let seat = self.seat(s.holder) == Some(i);
        cap = cap * (100 + hub) / 100 * if seat { 150 } else { 100 } / 100;
        if s.walled {
            cap = cap * 115 / 100;
        }
        // Later centuries feed more people per acre.
        let age = (self.year - self.h.start) as i64 * 100 / ((PRESENT_YEAR - self.h.start) as i64).max(1);
        (cap * (100 + age * 6 / 10) / 100).max(30)
    }

    /// The biggest place a people holds: their lord's seat.
    fn seat(&self, p: u8) -> Option<usize> {
        (0..self.h.sites.len())
            .filter(|&i| self.live(i) && self.h.sites[i].holder == p && self.h.sites[i].kind == SiteKind::Settlement)
            .max_by_key(|&i| (self.h.sites[i].pop, Reverse(i)))
    }

    fn grow(&mut self) {
        for i in 0..self.h.sites.len() {
            if !self.live(i) {
                continue;
            }
            let s = &self.h.sites[i];
            let pop = s.pop as i64;
            let cap = match s.kind {
                SiteKind::Settlement => self.cap(i),
                SiteKind::Castle => 120,
                SiteKind::Abbey => 60,
            };
            let r = 12 + self.rng.below(10) as i64; // % per step
            let next = pop + pop * r / 100 * (cap - pop) / cap.max(1);
            let next = next.max(10);
            let s = &mut self.h.sites[i];
            s.pop = next as u32;
            s.peak_pop = s.peak_pop.max(s.pop);
        }
        // Charters: a place that rises among the island's few largest for the
        // first time is granted a market and the rights of a town.
        let mut live: Vec<usize> = (0..self.h.sites.len()).filter(|&i| self.live(i) && self.h.sites[i].kind == SiteKind::Settlement).collect();
        live.sort_by_key(|&i| (Reverse(self.h.sites[i].pop), i));
        let k = (live.len() / 6).clamp(1, 8);
        for &i in live.iter().take(k) {
            if self.h.sites[i].chartered || self.h.sites[i].pop < 600 {
                continue;
            }
            self.h.sites[i].chartered = true;
            let name = self.h.sites[i].name.clone();
            let holder = self.h.sites[i].holder;
            let ruler = self.rulers[holder as usize].map(|r| r.0);
            let text = match ruler {
                Some(r) => format!("{} granted {name} a market and the rights of a town.", self.fname(r)),
                None => format!("{name} was granted a market and the rights of a town."),
            };
            self.event(EventKind::Charter, Some(i as u32), Some(holder), None, ruler, text);
        }
    }

    /// Daughter villages: grown places send families to found new ones.
    fn expand(&mut self) {
        // Each people, about one new place a decade, from one of its own.
        for p in 0..self.h.peoples.len() as u8 {
            if self.live_towns() >= self.cap_live {
                break;
            }
            // A short history settles faster.
            let odds = (45 * 600 / (PRESENT_YEAR - self.h.start).max(50)).clamp(30, 100) as u64;
            if !self.landed[p as usize] || !self.h.peoples[p as usize].endures || self.rng.below(100) >= odds {
                continue;
            }
            let mine: Vec<usize> = (0..self.h.sites.len())
                .filter(|&i| self.live(i) && self.h.sites[i].holder == p && self.h.sites[i].kind == SiteKind::Settlement && self.h.sites[i].pop >= 150)
                .collect();
            if mine.is_empty() {
                continue;
            }
            let i = mine[self.rng.below(mine.len() as u64) as usize];
            let s = &self.h.sites[i];
            let (sx, sy) = (s.x as i64, s.y as i64);
            let reach = 5_500;
            let mut best: Option<(i64, usize)> = None;
            for (ci, c) in self.cands.iter().enumerate() {
                if c.used {
                    continue;
                }
                let d = dist_m((c.x, c.y), (sx, sy));
                if d > reach || d < 1_150 || self.crowded(c.x, c.y, 1_150) {
                    continue;
                }
                let v = c.score - d / 3;
                if best.is_none_or(|b| v > b.0) {
                    best = Some((v, ci));
                }
            }
            if let Some((_, c)) = best {
                let moved = (self.h.sites[i].pop / 6).clamp(40, 400);
                self.h.sites[i].pop -= moved;
                let parent = self.h.sites[i].name.clone();
                let site = self.found(c, p, moved, SiteKind::Settlement, None);
                let name = self.h.sites[site as usize].name.clone();
                let text = if self.h.sites[site as usize].mine.is_some() {
                    let d = self.h.sites[site as usize].mine.unwrap();
                    let kind = self.w.deposits[d as usize].kind;
                    format!("Settlers from {parent} founded {name} by the {} {}.", kind.name(), kind.works())
                } else {
                    format!("Families from {parent} cleared the land and founded {name}.")
                };
                self.event(EventKind::Founding, Some(site), Some(p), None, None, text);
                if let Some(d) = self.h.sites[site as usize].mine {
                    let kind = self.w.deposits[d as usize].kind;
                    let text = format!("{} was found at {name}; a {} was opened.", capital(kind.name()), kind.works());
                    self.event(EventKind::MineOpened, Some(site), Some(p), None, None, text);
                }
            }
        }
    }

    /// Mines fail in time; their villages shrink and may be left.
    fn mines(&mut self) {
        for i in 0..self.h.sites.len() {
            let s = &self.h.sites[i];
            if !self.live(i) || s.mine_failed {
                continue;
            }
            let Some(d) = s.mine else { continue };
            let rich = self.w.deposits[d as usize].richness as u64;
            // A lode lasts about 100-300 years.
            if self.rng.below(20 * rich + 10) == 0 {
                let kind = self.w.deposits[d as usize].kind;
                self.h.sites[i].mine_failed = true;
                self.h.sites[i].pop = self.h.sites[i].pop * 6 / 10;
                let name = self.h.sites[i].name.clone();
                let holder = self.h.sites[i].holder;
                let text = format!("The {} at {name} was worked out and the miners left.", kind.works());
                self.event(EventKind::MineWorkedOut, Some(i as u32), Some(holder), None, None, text);
                if self.h.sites[i].pop < 180 && self.rng.below(2) == 0 {
                    self.abandon(i, "was left empty when the {} failed", Some(kind.works()));
                }
            }
        }
    }

    fn abandon(&mut self, i: usize, why: &str, arg: Option<&str>) {
        let s = &mut self.h.sites[i];
        s.state = SiteState::Ruined;
        s.ended = Some(self.year);
        s.pop = 0;
        let name = s.name.clone();
        let holder = s.holder;
        let why = match arg {
            Some(a) => why.replace("{}", a),
            None => why.to_string(),
        };
        let text = format!("{name} {why}.");
        self.event(EventKind::Abandoned, Some(i as u32), Some(holder), None, None, text);
    }

    /// Abbeys in quiet high places; some are later dissolved.
    fn abbeys(&mut self) {
        let abbeys = self.h.sites.iter().filter(|s| s.kind == SiteKind::Abbey).count();
        let want = (self.w.params.size_m / 4_000).clamp(1, 8) as usize;
        if abbeys < want && self.year > self.h.start + 60 && self.rng.below(12) == 0 {
            let p = self.rng.below(self.h.peoples.len() as u64) as u8;
            if !self.h.peoples[p as usize].endures || !self.landed[p as usize] || self.strength(p) == 0 {
                return;
            }
            let mut best: Option<(i64, usize)> = None;
            for (ci, c) in self.cands.iter().enumerate() {
                if c.used || self.crowded(c.x, c.y, 1_400) {
                    continue;
                }
                let v = c.seclusion + (c.score / 10);
                if best.is_none_or(|b| v > b.0) {
                    best = Some((v, ci));
                }
            }
            if let Some((_, c)) = best {
                let saint = self.figure(p, Role::Saint, 30);
                let site = self.found(c, p, 30, SiteKind::Abbey, Some(saint));
                let name = self.h.sites[site as usize].name.clone();
                let text = format!("{} founded {name} in the wilds, for the faith of {}.", self.fname(saint), self.h.peoples[p as usize].faith);
                self.event(EventKind::AbbeyFounded, Some(site), Some(p), None, Some(saint), text);
            }
        }
        // Dissolution: a later ruler takes the abbey's lands.
        for i in 0..self.h.sites.len() {
            if self.h.sites[i].kind == SiteKind::Abbey && self.live(i) && self.year - self.h.sites[i].founded > 200 && self.rng.below(90) == 0 {
                let holder = self.h.sites[i].holder;
                let s = &mut self.h.sites[i];
                s.state = SiteState::Ruined;
                s.ended = Some(self.year);
                let name = s.name.clone();
                let text = format!("{name} was dissolved and its lands sold; its roofs came down.");
                self.event(EventKind::AbbeyDissolved, Some(i as u32), Some(holder), None, None, text);
            }
        }
    }

    /// Trade flows between neighbouring places; heavy trade lays a road.
    fn trade(&mut self) {
        let reach = 4_800 * self.roads / 100;
        for h in self.hub.iter_mut() {
            *h = *h * 9 / 10;
        }
        let live: Vec<usize> = (0..self.h.sites.len()).filter(|&i| self.live(i) && self.h.sites[i].kind == SiteKind::Settlement).collect();
        for (ai, &a) in live.iter().enumerate() {
            for &b in &live[ai + 1..] {
                let (sa, sb) = (&self.h.sites[a], &self.h.sites[b]);
                let d = dist_m((sa.x as i64, sa.y as i64), (sb.x as i64, sb.y as i64));
                if d > reach.max(1_500) {
                    continue;
                }
                let flow = (sa.pop as i64 * sb.pop as i64 / 1_000) * 1_000 / (d / 100 + 10).pow(2) + 1;
                let key = (a as u32, b as u32);
                if self.hub.len() < self.h.sites.len() {
                    self.hub.resize(self.h.sites.len(), 0);
                }
                // Roads carry far more than paths.
                let built = self.h.routes.iter().any(|r| (r.a, r.b) == key);
                let carried = flow * if built { 3 } else { 1 };
                self.hub[a] += carried;
                self.hub[b] += carried;
                if self.h.routes.iter().any(|r| (r.a, r.b) == key) {
                    if let Some(r) = self.h.routes.iter_mut().find(|r| (r.a, r.b) == key) {
                        r.traffic += flow;
                    }
                    continue;
                }
                let t = match self.trade.iter_mut().find(|t| (t.0, t.1) == key) {
                    Some(t) => {
                        t.2 += flow;
                        t.2
                    }
                    None => {
                        self.trade.push((key.0, key.1, flow));
                        flow
                    }
                };
                let need = 3_000 * 100 / self.roads.max(1);
                // Roads run town to town: no new road where one through a
                // third place would serve, nor more than a few into a place.
                let max_deg = (2 + self.roads / 40) as usize;
                let deg = |x: usize| self.h.routes.iter().filter(|r| r.a as usize == x || r.b as usize == x).count();
                let via = live.iter().any(|&c| {
                    if c == a || c == b {
                        return false;
                    }
                    let sc = &self.h.sites[c];
                    let (pa, pb, pc) = ((sa.x as i64, sa.y as i64), (sb.x as i64, sb.y as i64), (sc.x as i64, sc.y as i64));
                    dist_m(pa, pc) + dist_m(pc, pb) < d * 112 / 100
                });
                if t > need && !via && deg(a) < max_deg && deg(b) < max_deg {
                    self.trade.retain(|x| (x.0, x.1) != key);
                    self.h.routes.push(Route { a: key.0, b: key.1, built: self.year, traffic: t });
                    // Only the notable roads make the chronicle.
                    let big = self.h.sites[a].pop + self.h.sites[b].pop > 2_400;
                    if big || self.rng.below(4) == 0 {
                        let (na, nb) = (self.h.sites[a].name.clone(), self.h.sites[b].name.clone());
                        let holder = self.h.sites[a].holder;
                        let builder = if big { Some(self.figure(holder, Role::Builder, 20)) } else { None };
                        let text = match builder {
                            Some(f) => format!("{} laid a paved road from {na} to {nb}.", self.fname(f)),
                            None => format!("A cart road was beaten between {na} and {nb}."),
                        };
                        self.event(EventKind::RoadBuilt, Some(a as u32), Some(holder), None, builder, text);
                    }
                }
            }
        }
        // Prosperity: a long peace and busy roads.
        if self.wars.is_empty() && self.rng.below(40) == 0 {
            let p = self.strongest();
            if let Some(p) = p {
                for s in self.h.sites.iter_mut().filter(|s| s.holder == p && s.state == SiteState::Living) {
                    s.pop = s.pop * 112 / 100;
                }
                let ruler = self.rulers[p as usize].map(|r| r.0);
                let who = ruler.map(|r| self.fname(r)).unwrap_or_default();
                let text = format!("A golden age of the {} under {who}: harvests were rich and the towns grew.", self.folk(p));
                self.event(EventKind::Golden, None, Some(p), None, ruler, text);
            }
        }
    }

    fn strength(&self, p: u8) -> i64 {
        self.h.sites.iter().filter(|s| s.holder == p && s.state == SiteState::Living).map(|s| s.pop as i64).sum()
    }
    fn strongest(&self) -> Option<u8> {
        (0..self.h.peoples.len() as u8).filter(|&p| self.h.peoples[p as usize].endures && self.strength(p) > 0).max_by_key(|&p| (self.strength(p), Reverse(p)))
    }

    /// Wars, raids, sieges, conquests; castles and walls in answer.
    fn strife(&mut self) {
        let alive: Vec<u8> = (0..self.h.peoples.len() as u8).filter(|&p| self.h.peoples[p as usize].endures && self.strength(p) > 0).collect();
        // New wars between neighbours.
        let late = (self.year - self.h.start) * 100 / (PRESENT_YEAR - self.h.start).max(1) > 80;
        for (i, &a) in alive.iter().enumerate() {
            for &b in &alive[i + 1..] {
                if self.wars.iter().any(|w| (w.a == a && w.b == b) || (w.a == b && w.b == a)) {
                    continue;
                }
                let near = self.frontier(a, b).is_some();
                // Newcomers are left alone, or pay tribute, for a generation.
                let settled = self.year - self.h.peoples[a as usize].arrived.max(self.h.peoples[b as usize].arrived) >= 30;
                if !near || !settled {
                    continue;
                }
                // Odds per step, in 1/10000: strife % × a base; late in the
                // history the strongest seeks to unite the island.
                let odds = self.strife * 160 + if late { 1_500 } else { 0 };
                if (self.rng.below(10_000) as i64) < odds {
                    let (sa, sb) = (self.strength(a), self.strength(b));
                    let (att, def) = if sa >= sb || self.rng.below(3) == 0 { (a, b) } else { (b, a) };
                    // Late on, a weaker neighbour may bend the knee instead.
                    if late && self.strength(att) > self.strength(def) * 2 && self.rng.below(3) == 0 {
                        self.union(att, def, true);
                        continue;
                    }
                    self.declare_war(att, def);
                }
            }
        }
        // Battles of the wars in progress.
        let wars = std::mem::take(&mut self.wars);
        let mut keep = Vec::new();
        for w in wars {
            if !self.h.peoples[w.a as usize].endures || !self.h.peoples[w.b as usize].endures {
                continue;
            }
            if let Some(t) = self.frontier(w.b, w.a) {
                self.battle(&w, t);
            }
            if self.strength(w.b) == 0 {
                self.union(w.a, w.b, false);
                continue;
            }
            if self.year >= w.until {
                let text = format!("Peace was made between the {} and the {}.", self.folk(w.a), self.folk(w.b));
                self.event(EventKind::Peace, None, Some(w.a), Some(w.b), None, text);
                continue;
            }
            keep.push(w);
        }
        self.wars = keep;
        // Walls for big towns in a dangerous age.
        for i in 0..self.h.sites.len() {
            let s = &self.h.sites[i];
            if self.live(i) && s.kind == SiteKind::Settlement && !s.walled && s.chartered && s.pop > 900 && (s.sieges > 0 || self.rng.below(30) == 0) && self.rng.below(4) == 0
            {
                self.h.sites[i].walled = true;
                let name = self.h.sites[i].name.clone();
                let holder = self.h.sites[i].holder;
                let text = format!("{name} raised walls and gates of stone.");
                self.event(EventKind::Walls, Some(i as u32), Some(holder), None, None, text);
            }
        }
    }

    /// In a realm of many towns, a town may rise against its lord.
    fn revolts(&mut self) {
        if (self.rng.below(10_000) as i64) >= self.strife * 18 {
            return;
        }
        let Some(p) = self.strongest() else { return };
        let seat = self.seat(p);
        let towns: Vec<usize> = (0..self.h.sites.len()).filter(|&i| self.live(i) && self.h.sites[i].holder == p && self.h.sites[i].chartered && Some(i) != seat).collect();
        if towns.is_empty() {
            return;
        }
        let i = towns[self.rng.below(towns.len() as u64) as usize];
        let name = self.h.sites[i].name.clone();
        let rebel = self.figure(p, Role::Warlord, 5);
        let ruler = self.rulers[p as usize].map(|r| r.0);
        let lord = ruler.map(|r| self.fname(r)).unwrap_or_else(|| "its lord".into());
        let text = if self.rng.below(3) == 0 {
            self.h.sites[i].walled = true;
            format!("{name} rose under {} against {lord} and won a charter of liberties.", self.fname(rebel))
        } else {
            self.h.sites[i].pop = self.h.sites[i].pop * 85 / 100;
            self.h.sites[i].sieges += 1;
            format!("{name} rose under {} against {lord}; the revolt was put down and its leaders hanged.", self.fname(rebel))
        };
        self.event(EventKind::Revolt, Some(i as u32), Some(p), None, Some(rebel), text);
    }

    /// The defender's site nearest the attacker's (within 7 km), if any.
    fn frontier(&self, def: u8, att: u8) -> Option<usize> {
        let theirs: Vec<(i64, i64)> = self.h.sites.iter().filter(|s| s.holder == att && s.state == SiteState::Living).map(|s| (s.x as i64, s.y as i64)).collect();
        (0..self.h.sites.len())
            .filter(|&i| self.live(i) && self.h.sites[i].holder == def)
            .map(|i| (theirs.iter().map(|&o| dist_m(o, (self.h.sites[i].x as i64, self.h.sites[i].y as i64))).min().unwrap_or(i64::MAX), i))
            .filter(|&(d, _)| d < 7_000)
            .min()
            .map(|(_, i)| i)
    }

    fn battle(&mut self, w: &War, t: usize) {
        let site = self.h.sites[t].clone();
        let (tx, ty) = (site.x as i64, site.y as i64);
        let force: i64 = self
            .h
            .sites
            .iter()
            .filter(|s| s.holder == w.a && s.state == SiteState::Living && dist_m((s.x as i64, s.y as i64), (tx, ty)) < 9_000)
            .map(|s| s.pop as i64)
            .sum::<i64>()
            / 3
            // Sea-raiding newcomers fight above their numbers for a century.
            * if self.year - self.h.peoples[w.a as usize].arrived < 100 { 2 } else { 1 };
        let castle = self.h.sites.iter().any(|s| {
            s.kind == SiteKind::Castle && s.holder == w.b && s.state == SiteState::Living && dist_m((s.x as i64, s.y as i64), (tx, ty)) < 3_000
        });
        let mut defence = site.pop as i64 * if site.walled { 3 } else { 1 } + if castle { 900 } else { 0 };
        if site.kind == SiteKind::Castle {
            defence += 1_200;
        }
        let roll = self.rng.below(100) as i64 + 50;
        let att = force * roll / 100;
        let warlord = self.fname(w.warlord);
        let (fa, fb) = (self.folk(w.a), self.folk(w.b));
        self.h.sites[t].sieges += 1;
        if att > defence * 2 {
            // Taken; small or unwalled places may be burnt.
            if (site.pop < 260 && !site.walled && self.rng.below(2) == 0) || (self.rng.below(100) as i64) < self.strife / 12 {
                self.h.sites[t].state = SiteState::Ruined;
                self.h.sites[t].ended = Some(self.year);
                self.h.sites[t].pop = 0;
                let text = format!("{warlord} and the {fa} sacked {} and burnt it; it was never rebuilt.", site.name);
                self.event(EventKind::Sacked, Some(t as u32), Some(w.a), Some(w.b), Some(w.warlord), text);
            } else {
                self.h.sites[t].holder = w.a;
                self.h.sites[t].pop = site.pop * 7 / 10;
                let text = format!("{warlord} took {} from the {fb}.", site.name);
                self.event(EventKind::Conquest, Some(t as u32), Some(w.a), Some(w.b), Some(w.warlord), text);
                // Hold it with a castle on the nearest height.
                if self.rng.below(3) == 0 {
                    self.raise_castle(w.a, tx, ty);
                }
            }
        } else if att > defence {
            self.h.sites[t].pop = site.pop * 8 / 10;
            let text = if site.walled {
                format!("The {fa} besieged {} through a hard winter but the walls held.", site.name)
            } else {
                format!("The {fa} raided {}, burning barns and driving off the herds.", site.name)
            };
            let kind = if site.walled { EventKind::Siege } else { EventKind::Raid };
            self.event(kind, Some(t as u32), Some(w.a), Some(w.b), Some(w.warlord), text);
        } else if self.rng.below(3) == 0 {
            // The defenders fortify the frontier.
            self.raise_castle(w.b, tx, ty);
        }
    }

    fn raise_castle(&mut self, p: u8, x: i64, y: i64) {
        let castles = self.h.sites.iter().filter(|s| s.kind == SiteKind::Castle).count() as i64;
        if castles >= (self.w.params.size_m * self.strife / 150_000).clamp(1, 30) {
            return;
        }
        let mut best: Option<(i64, usize)> = None;
        for (ci, c) in self.cands.iter().enumerate() {
            let d = dist_m((c.x, c.y), (x, y));
            if c.used || d > 3_000 || c.prominence < 600 || self.crowded(c.x, c.y, 700) {
                continue;
            }
            let v = c.prominence - d / 4;
            if best.is_none_or(|b| v > b.0) {
                best = Some((v, ci));
            }
        }
        if let Some((_, c)) = best {
            let lord = self.figure(p, Role::Warlord, 20);
            let site = self.found(c, p, 80, SiteKind::Castle, Some(lord));
            // Castles take the name of the hill.
            let name = format!("{} Castle", self.h.sites[site as usize].name);
            self.h.sites[site as usize].name = name.clone();
            let text = format!("{} raised {name} on its hill to hold the country for the {}.", self.fname(lord), self.folk(p));
            self.event(EventKind::CastleRaised, Some(site), Some(p), None, Some(lord), text);
        }
    }

    /// One people takes in another: by conquest or by treaty.
    fn union(&mut self, a: u8, b: u8, treaty: bool) {
        for s in self.h.sites.iter_mut().filter(|s| s.holder == b) {
            s.holder = a;
        }
        self.h.peoples[b as usize].endures = false;
        self.h.peoples[b as usize].absorbed_by = Some(a);
        self.wars.retain(|w| w.a != b && w.b != b);
        let (fa, fb) = (self.folk(a), self.folk(b));
        let ruler = self.rulers[a as usize].map(|r| r.0);
        let who = ruler.map(|r| self.fname(r)).unwrap_or_else(|| format!("the lord of the {fa}"));
        if treaty {
            let text = format!("By treaty and marriage the {fb} bent the knee to {who}; the two peoples became one realm.");
            self.event(EventKind::Union, None, Some(a), Some(b), ruler, text);
        } else {
            let text = format!("The last stronghold of the {fb} fell; their lands passed to {who} and the {fa}.");
            self.event(EventKind::PeopleFell, None, Some(a), Some(b), ruler, text);
        }
    }

    fn disasters(&mut self) {
        let y = self.year;
        // Plague: about once a century and a half, worst in ports and big towns.
        if self.rng.below(30) == 0 && y > self.h.start + 40 {
            let names = ["the Grey Death", "the sweating sickness", "the spotted fever", "the coughing plague", "the Great Mortality"];
            let n = names[self.rng.below(5) as usize];
            for i in 0..self.h.sites.len() {
                if !self.live(i) {
                    continue;
                }
                let s = &self.h.sites[i];
                let hit = 15 + self.rng.below(20) as u32 + if s.port { 10 } else { 0 } + if s.pop > 2_000 { 10 } else { 0 };
                let s = &mut self.h.sites[i];
                s.pop = s.pop * (100 - hit) / 100;
                if s.pop < 40 && s.kind == SiteKind::Settlement {
                    self.abandon(i, "was emptied by the plague", None);
                }
            }
            let text = format!("{} came over the sea; in some villages none were left to bury the dead.", capital(n));
            self.event(EventKind::Plague, None, None, None, None, text);
            // The smallest places, emptied, were given up and put to sheep.
            let mut small: Vec<usize> = (0..self.h.sites.len()).filter(|&i| self.live(i) && self.h.sites[i].kind == SiteKind::Settlement).collect();
            small.sort_by_key(|&i| (self.h.sites[i].pop, i));
            let third = small.len() / 3;
            for &i in small.iter().take(third) {
                if self.rng.below(100) < 18 && self.h.capital != Some(i as u32) {
                    self.abandon(i, "was deserted after the plague and its fields put to sheep", None);
                }
            }
        }
        // Famine: likelier where the island is cold or dry.
        let clim = self.w.climate;
        let harsh = (clim.mean_rain_mm < 600) as u64 + (clim.mean_temp_c10 < 70) as u64;
        if self.rng.below(45 - 12 * harsh) == 0 && y > self.h.start + 20 {
            let mut worst = None;
            for i in 0..self.h.sites.len() {
                if !self.live(i) || self.h.sites[i].kind != SiteKind::Settlement {
                    continue;
                }
                let s = &mut self.h.sites[i];
                if s.base_cap < 1_600 {
                    s.pop = s.pop * 8 / 10;
                    worst = Some(i);
                }
            }
            let why = if clim.mean_rain_mm < 600 { "the rains failed" } else if clim.mean_temp_c10 < 70 { "a long winter killed the seed corn" } else { "blight took the harvest" };
            let text = format!("Famine: {why}, and the hill farms went hungry.");
            self.event(EventKind::Famine, worst.map(|w| w as u32), None, None, None, text);
        }
        // Raiders from over the sea fall on a coastal village.
        if (self.rng.below(10_000) as i64) < self.strife * 30 && y > self.h.start + 30 {
            let coast: Vec<usize> = (0..self.h.sites.len()).filter(|&i| self.live(i) && self.h.sites[i].port && !self.h.sites[i].walled).collect();
            if !coast.is_empty() {
                let i = coast[self.rng.below(coast.len() as u64) as usize];
                let name = self.h.sites[i].name.clone();
                let holder = self.h.sites[i].holder;
                self.h.sites[i].sieges += 1;
                if self.h.sites[i].pop < 250 && self.rng.below(3) == 0 {
                    self.h.sites[i].state = SiteState::Ruined;
                    self.h.sites[i].ended = Some(self.year);
                    self.h.sites[i].pop = 0;
                    let text = format!("Raiders from over the sea burnt {name}; the few who lived fled inland.");
                    self.event(EventKind::Sacked, Some(i as u32), Some(holder), None, None, text);
                } else {
                    self.h.sites[i].pop = self.h.sites[i].pop * 85 / 100;
                    let text = format!("Raiders from over the sea plundered {name} and carried off its people.");
                    self.event(EventKind::Raid, Some(i as u32), Some(holder), None, None, text);
                }
                // The lord answers with a castle on the coast.
                if self.rng.below(3) == 0 {
                    let (x, y) = (self.h.sites[i].x as i64, self.h.sites[i].y as i64);
                    self.raise_castle(holder, x, y);
                }
            }
        }
        // A flood on a river town, a fire in a big one, a storm on a port.
        if self.rng.below(16) == 0 {
            let pick = |s: &Site| s.kind == SiteKind::Settlement && s.state == SiteState::Living;
            let kind = self.rng.below(3);
            let pool: Vec<usize> = (0..self.h.sites.len())
                .filter(|&i| {
                    let s = &self.h.sites[i];
                    pick(s) && match kind {
                        0 => s.river,
                        1 => s.pop > 1_200,
                        _ => s.port,
                    }
                })
                .collect();
            if !pool.is_empty() {
                let i = pool[self.rng.below(pool.len() as u64) as usize];
                let name = self.h.sites[i].name.clone();
                let holder = self.h.sites[i].holder;
                self.h.sites[i].pop = self.h.sites[i].pop * 88 / 100;
                let (k, text) = match kind {
                    0 => (EventKind::Flood, format!("The river rose over {name}; the flood mark is still cut in the church wall.")),
                    1 => (EventKind::Fire, format!("A great fire burnt half of {name}; it was rebuilt in stone.")),
                    _ => (EventKind::Storm, format!("A storm drove ships onto the rocks off {name}.")),
                };
                self.event(k, Some(i as u32), Some(holder), None, None, text);
            }
        }
    }

    /// The end of the chronicle: name the capital and the island; let old
    /// castles fall to ruin.
    fn present(&mut self) {
        // Castles left unmanned for centuries are ruins; the youngest stand.
        for i in 0..self.h.sites.len() {
            let s = &self.h.sites[i];
            if s.kind == SiteKind::Castle && s.state == SiteState::Living && PRESENT_YEAR - s.founded > 250 && (lattice(s.x as u64, s.y as i64, 3) & 3) != 0 {
                let s = &mut self.h.sites[i];
                s.state = SiteState::Ruined;
                s.ended = Some(PRESENT_YEAR - 100 - (s.x % 150));
            }
        }
        // The capital: the biggest living town, a port on a river if one is
        // nearly as big.
        let live: Vec<usize> = (0..self.h.sites.len()).filter(|&i| self.live(i) && self.h.sites[i].kind == SiteKind::Settlement).collect();
        let best = live.iter().copied().max_by_key(|&i| {
            let s = &self.h.sites[i];
            (s.pop as i64 * if s.port { 13 } else { 10 } * if s.river { 11 } else { 10 }, Reverse(i))
        });
        self.h.capital = best.map(|i| i as u32);
        // Head-counts: keep the order history made, with a rank-size spread
        // (the capital ~1 inhabitant per 6,000 m² of land, the rest falling away).
        let mut order = live.clone();
        order.sort_by_key(|&i| (Some(i as u32) != self.h.capital, Reverse(self.h.sites[i].pop), i));
        let top = (self.w.land_km2().max(4) * 170 * self.w.settings.towns as i64 / 100).clamp(1_500, 60_000);
        for (r, &i) in order.iter().enumerate() {
            let r = r as i64 + 1;
            let noise = 90 + self.rng.below(21) as i64;
            let pop = (top * 100 / (r * 100 + r * r * 6)).max(35) * noise / 100;
            self.h.sites[i].pop = pop as u32;
            self.h.sites[i].peak_pop = self.h.sites[i].peak_pop.max(pop as u32);
        }
        if let Some(c) = best {
            let holder = self.h.sites[c].holder;
            self.h.rulers = Some(holder);
            self.h.sites[c].walled = true;
            let name = self.h.sites[c].name.clone();
            let lang = self.lang[holder as usize];
            let island = format!("{}", names::place(&mut self.rng, lang));
            self.h.island = format!("The Isle of {island}");
            let text = format!("{name}, the greatest town of the {}, was made the island's capital.", self.folk(holder));
            self.year = PRESENT_YEAR - 100 - (self.rng.below(8) as i32) * 10;
            self.event(EventKind::Capital, Some(c as u32), Some(holder), None, None, text);
            let engineer = self.figure(holder, Role::Builder, 30);
            self.year += 20;
            let text = format!("{} girdled {name} with bastions after the new fashion and raised its citadel.", self.fname(engineer));
            self.event(EventKind::Walls, Some(c as u32), Some(holder), None, Some(engineer), text);
            self.year = PRESENT_YEAR;
            let text = format!("News came of the great war on the continent; the {} called out the island's garrison and manned the bastions of {name}.", self.folk(holder));
            self.event(EventKind::Eve, Some(c as u32), Some(holder), None, None, text);
        }
        self.h.events.sort_by_key(|e| e.year);
        // Map seed: none of the chronicle's noise reaches the sim's streams.
        let _ = value_noise;
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}
