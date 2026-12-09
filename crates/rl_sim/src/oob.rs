//! M7: the order of battle, as a file you can write and edit.
//!
//! An order of battle names each side's nation and dress, its doctrines,
//! its officers (with traits) and the regiments under each, with their
//! names, sizes, quality and uniforms, and which flank companies are drawn
//! off into combined elite battalions. `rl_cli oob new` writes one for a
//! seed, `rl_cli oob check` validates and describes one, and `rl_cli oob
//! fight` and `rl_game --oob file` fight the battle it describes.
//!
//! The format is plain text, one line per entry; values with spaces go in
//! double quotes; `#` starts a comment:
//!
//! ```text
//! army french "Army of Bravia" doctrines=drill_musketry,wpn_cartridges budget=6
//! nation name=Bravia adjective=Bravian coat=dark-blue facings=red trousers=white headgear=shako leaning=fire
//! officer "Gen. Morand" traits=bold,steady intent=attack
//! battalion "1er Ligne" companies=6 men=100 quality=1.0 formation=column coat=#2a3f8f  # hex or a palette name
//! horse "3e Hussards" squadrons=2 men=100
//! battery "Batterie 1" guns=6 crew=8
//! elites "1er Ligne" "2e Ligne"
//! army allied "Allied Army"
//! ...
//! ```
//!
//! A save of an order-of-battle battle carries the whole file (hex-encoded
//! in the scenario arguments), so a replay needs nothing else.

use crate::custom::{Headgear, Nation, Rgb, Trait, Uniform, colour_name};
use crate::scenario::open_ground;
use crate::{Arm, Army, ClockParams, Formation, Intent, Side, Sim};
use rl_core::{Fx, ONE, V2, ZERO, fx, fxi};
use rl_rules::Loadout;
use rl_world::World;
use std::fmt::Write as _;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regiment {
    pub kind: Arm,
    pub name: String,
    /// Companies, squadrons or guns.
    pub companies: u32,
    /// Men per company, troopers per squadron, crew per gun.
    pub per: u32,
    /// Quality in hundredths (100 = drilled line).
    pub quality: Option<u32>,
    pub formation: Formation,
    pub coat: Option<Rgb>,
    pub facings: Option<Rgb>,
    pub headgear: Option<Headgear>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brigade {
    pub officer: String,
    pub traits: Option<Vec<Trait>>,
    pub attack: bool,
    pub regiments: Vec<Regiment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmyOob {
    pub name: String,
    pub doctrines: Vec<String>,
    pub budget: u32,
    pub nation: Option<Nation>,
    pub brigades: Vec<Brigade>,
    /// Combined elite battalions: the names of the parent battalions.
    pub elites: Vec<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Oob {
    pub armies: [ArmyOob; 2],
    /// Hour the battle starts (solar time); day of the year.
    pub start_hour: u32,
    pub day: u16,
}

#[derive(Debug, PartialEq, Eq)]
pub struct OobError {
    pub line: usize,
    pub msg: String,
}

impl std::fmt::Display for OobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}

/// Split a line into words, keeping "quoted strings" whole.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    for ch in line.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

fn quote(s: &str) -> String {
    format!("\"{s}\"")
}

fn empty_army(name: &str) -> ArmyOob {
    ArmyOob { name: name.into(), doctrines: vec![], budget: 6, nation: None, brigades: vec![], elites: vec![] }
}

impl Oob {
    pub fn parse(text: &str) -> Result<Oob, OobError> {
        let mut armies: [Option<ArmyOob>; 2] = [None, None];
        let mut cur: Option<usize> = None;
        let (mut start_hour, mut day) = (10u32, 169u16);
        for (ln, raw) in text.lines().enumerate() {
            let line = ln + 1;
            let err = |m: String| OobError { line, msg: m };
            // A comment starts at a '#' at the start of a line or after a
            // space; `coat=#2a3f8f` is a colour, not a comment.
            let cut = raw.char_indices().find(|&(i, c)| c == '#' && (i == 0 || raw[..i].ends_with(char::is_whitespace))).map_or(raw.len(), |(i, _)| i);
            let body = &raw[..cut];
            let w = words(body);
            let Some(head) = w.first() else { continue };
            let mut kv = std::collections::BTreeMap::new();
            let mut pos = Vec::new();
            for t in &w[1..] {
                match t.split_once('=') {
                    Some((k, v)) => {
                        kv.insert(k.to_string(), v.to_string());
                    }
                    None => pos.push(t.clone()),
                }
            }
            let num = |k: &str, d: u32| -> Result<u32, OobError> {
                kv.get(k).map_or(Ok(d), |v| v.parse().map_err(|_| err(format!("{k}: not a number: {v}"))))
            };
            let colour = |k: &str| -> Result<Option<Rgb>, OobError> {
                kv.get(k).map_or(Ok(None), |v| Rgb::parse(v).map(Some).ok_or_else(|| err(format!("{k}: unknown colour {v}"))))
            };
            let headgear = |k: &str| -> Result<Option<Headgear>, OobError> {
                kv.get(k).map_or(Ok(None), |v| Headgear::parse(v).map(Some).ok_or_else(|| err(format!("unknown headgear {v}"))))
            };
            let army = |cur: Option<usize>| cur.ok_or_else(|| err(format!("'{head}' before any 'army' line")));
            match head.as_str() {
                "battle" => {
                    start_hour = num("hour", 10)?.min(23);
                    day = num("day", 169)?.clamp(1, 365) as u16;
                }
                "army" => {
                    let side = match pos.first().map(String::as_str) {
                        Some("french") => 0,
                        Some("allied") => 1,
                        _ => return Err(err("army needs a side: french or allied".into())),
                    };
                    if armies[side].is_some() {
                        return Err(err("that side already has an army".into()));
                    }
                    let mut a = empty_army(pos.get(1).map_or(["French", "Allied"][side], |s| s.as_str()));
                    a.doctrines = kv.get("doctrines").map_or(vec![], |d| d.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect());
                    a.budget = num("budget", 6)?;
                    armies[side] = Some(a);
                    cur = Some(side);
                }
                "nation" => {
                    let side = army(cur)?;
                    let base = Nation::generate(0, side as u64);
                    let mut n = armies[side].as_ref().and_then(|a| a.nation.clone()).unwrap_or(base);
                    if let Some(v) = kv.get("name") {
                        n.name = v.clone();
                    }
                    n.adjective = kv.get("adjective").cloned().unwrap_or_else(|| format!("{}n", n.name));
                    if let Some(c) = colour("coat")? {
                        n.foot.coat = c;
                    }
                    if let Some(c) = colour("facings")? {
                        n.foot.facings = c;
                        n.horse.facings = c;
                    }
                    if let Some(c) = colour("trousers")? {
                        n.foot.trousers = c;
                    }
                    if let Some(h) = headgear("headgear")? {
                        n.foot.headgear = h;
                    }
                    if let Some(c) = colour("horse")? {
                        n.horse.coat = c;
                    }
                    if let Some(c) = colour("guns")? {
                        n.guns.coat = c;
                    }
                    if let Some(l) = kv.get("leaning") {
                        n.leaning = crate::campaign::Path::parse(l).ok_or_else(|| err(format!("unknown leaning {l}")))?;
                    }
                    armies[side].as_mut().expect("army").nation = Some(n);
                }
                "officer" => {
                    let side = army(cur)?;
                    let name = pos.first().cloned().ok_or_else(|| err("officer needs a name".into()))?;
                    let traits = match kv.get("traits") {
                        None => None,
                        Some(t) => Some(
                            t.split(',')
                                .filter(|s| !s.is_empty() && *s != "none")
                                .map(|s| Trait::parse(s).ok_or_else(|| err(format!("unknown trait {s}"))))
                                .collect::<Result<Vec<_>, _>>()?,
                        ),
                    };
                    let attack = match kv.get("intent").map(String::as_str) {
                        None | Some("hold") => false,
                        Some("attack") => true,
                        Some(x) => return Err(err(format!("intent is hold or attack, not {x}"))),
                    };
                    armies[side].as_mut().expect("army").brigades.push(Brigade { officer: name, traits, attack, regiments: vec![] });
                }
                "battalion" | "horse" | "battery" => {
                    let side = army(cur)?;
                    let name = pos.first().cloned().ok_or_else(|| err(format!("{head} needs a name")))?;
                    let (kind, companies, per) = match head.as_str() {
                        "battalion" => (Arm::Infantry, num("companies", 6)?, num("men", 100)?),
                        "horse" => (Arm::Cavalry, num("squadrons", 2)?, num("men", 100)?),
                        _ => (Arm::Artillery, num("guns", 6)?, num("crew", 8)?),
                    };
                    if !(1..=12).contains(&companies) || !(3..=200).contains(&per) {
                        return Err(err(format!("{name}: sizes out of range")));
                    }
                    let quality = match kv.get("quality") {
                        None => None,
                        Some(q) => {
                            let v: f64 = q.parse().map_err(|_| err(format!("quality: not a number: {q}")))?;
                            if !(0.5..=1.4).contains(&v) {
                                return Err(err("quality runs from 0.5 (raw) to 1.4 (guard)".into()));
                            }
                            Some((v * 100.0).round() as u32)
                        }
                    };
                    let formation = match kv.get("formation").map(String::as_str) {
                        None | Some("line") => Formation::Line,
                        Some("column") => Formation::Column,
                        Some("square") => Formation::Square,
                        Some(x) => return Err(err(format!("unknown formation {x}"))),
                    };
                    let r = Regiment { kind, name, companies, per, quality, formation, coat: colour("coat")?, facings: colour("facings")?, headgear: headgear("headgear")? };
                    let a = armies[side].as_mut().expect("army");
                    if a.brigades.is_empty() {
                        a.brigades.push(Brigade { officer: format!("Gen. {}", ["Morand", "Hale"][side]), traits: None, attack: false, regiments: vec![] });
                    }
                    if a.brigades.iter().flat_map(|b| &b.regiments).any(|x| x.name == r.name) {
                        return Err(err(format!("two regiments named {}", r.name)));
                    }
                    a.brigades.last_mut().expect("a brigade").regiments.push(r);
                }
                "elites" => {
                    let side = army(cur)?;
                    if pos.len() < 2 || pos.len() > 6 {
                        return Err(err("elites draws on two to six battalions".into()));
                    }
                    armies[side].as_mut().expect("army").elites.push(pos.clone());
                }
                x => return Err(err(format!("unknown entry '{x}'"))),
            }
        }
        let [f, a] = armies;
        let f = f.ok_or(OobError { line: 0, msg: "no french army".into() })?;
        let a = a.ok_or(OobError { line: 0, msg: "no allied army".into() })?;
        let oob = Oob { armies: [f, a], start_hour, day };
        oob.validate()?;
        Ok(oob)
    }

    /// Checks that need the whole file: doctrines within budget, elites
    /// that name real battalions, at least one regiment a side.
    pub fn validate(&self) -> Result<(), OobError> {
        let err = |m: String| Err(OobError { line: 0, msg: m });
        for (s, a) in self.armies.iter().enumerate() {
            let side = ["french", "allied"][s];
            let ids: Vec<&str> = a.doctrines.iter().map(String::as_str).collect();
            if let Err(e) = Loadout::new(&ids, a.budget) {
                return err(format!("{side} doctrines: {e:?}"));
            }
            let regs: Vec<&Regiment> = a.brigades.iter().flat_map(|b| &b.regiments).collect();
            if !regs.iter().any(|r| r.kind == Arm::Infantry) {
                return err(format!("{side}: an army needs at least one battalion of foot"));
            }
            let mut used = Vec::new();
            for e in &a.elites {
                for n in e {
                    match regs.iter().find(|r| &r.name == n) {
                        Some(r) if r.kind == Arm::Infantry && r.companies > 2 => {}
                        Some(_) => return err(format!("{side}: elites can only draw on foot of three companies or more ({n})")),
                        None => return err(format!("{side}: elites name no battalion called {n}")),
                    }
                    if used.contains(&n) {
                        return err(format!("{side}: {n} gives its flank company twice"));
                    }
                    used.push(n);
                }
            }
        }
        Ok(())
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from("# Ridgeline order of battle (M7). Edit freely; `ridgeline oob check FILE` validates.\n");
        let _ = writeln!(s, "battle hour={} day={}", self.start_hour, self.day);
        for (i, a) in self.armies.iter().enumerate() {
            let _ = writeln!(s, "\narmy {} {} doctrines={} budget={}", ["french", "allied"][i], quote(&a.name), a.doctrines.join(","), a.budget);
            if let Some(n) = &a.nation {
                let _ = writeln!(
                    s,
                    "nation name={} adjective={} coat={} facings={} trousers={} headgear={} horse={} guns={} leaning={}",
                    quote(&n.name),
                    quote(&n.adjective),
                    colour_name(n.foot.coat),
                    colour_name(n.foot.facings),
                    colour_name(n.foot.trousers),
                    n.foot.headgear.name(),
                    colour_name(n.horse.coat),
                    colour_name(n.guns.coat),
                    n.leaning.name()
                );
            }
            for b in &a.brigades {
                let traits = b.traits.as_ref().map_or(String::new(), |t| {
                    if t.is_empty() { " traits=none".to_string() } else { format!(" traits={}", t.iter().map(|t| t.name()).collect::<Vec<_>>().join(",")) }
                });
                let _ = writeln!(s, "officer {}{traits} intent={}", quote(&b.officer), if b.attack { "attack" } else { "hold" });
                for r in &b.regiments {
                    let (head, c, p) = match r.kind {
                        Arm::Infantry => ("battalion", "companies", "men"),
                        Arm::Cavalry => ("horse", "squadrons", "men"),
                        Arm::Artillery => ("battery", "guns", "crew"),
                    };
                    let _ = write!(s, "  {head} {} {c}={} {p}={}", quote(&r.name), r.companies, r.per);
                    if let Some(q) = r.quality {
                        let _ = write!(s, " quality={}.{:02}", q / 100, q % 100);
                    }
                    if r.formation != Formation::Line {
                        let _ = write!(s, " formation={}", ["line", "column", "square"][r.formation as usize]);
                    }
                    if let Some(c) = r.coat {
                        let _ = write!(s, " coat={}", colour_name(c));
                    }
                    if let Some(c) = r.facings {
                        let _ = write!(s, " facings={}", colour_name(c));
                    }
                    if let Some(h) = r.headgear {
                        let _ = write!(s, " headgear={}", h.name());
                    }
                    s.push('\n');
                }
            }
            for e in &a.elites {
                let _ = writeln!(s, "elites {}", e.iter().map(|n| quote(n)).collect::<Vec<_>>().join(" "));
            }
        }
        s
    }

    /// A starting order of battle for a world seed: each side a nation of
    /// that world, a brigade of four battalions, a regiment of horse and a
    /// battery, leaning to its nation's doctrine path.
    pub fn example(seed: u64) -> Oob {
        let mut armies = [empty_army(""), empty_army("")];
        for (s, a) in armies.iter_mut().enumerate() {
            let n = Nation::generate(seed, s as u64);
            a.name = format!("Army of {}", n.name);
            a.doctrines = crate::scenario::path_loadout(n.leaning, 6).picked.iter().map(|d| d.to_string()).collect();
            let adj = n.adjective.clone();
            let traits = Some(n.officer_traits(seed, s as u64));
            let mut regiments: Vec<Regiment> = (1..=4)
                .map(|k| Regiment {
                    kind: Arm::Infantry,
                    name: format!("{} {adj} Line", crate::ordinal(k)),
                    companies: 6,
                    per: 100,
                    quality: None,
                    formation: Formation::Line,
                    coat: None,
                    facings: None,
                    headgear: None,
                })
                .collect();
            regiments.push(Regiment { kind: Arm::Cavalry, name: format!("1st {adj} Hussars"), companies: 2, per: 100, quality: None, formation: Formation::Line, coat: None, facings: None, headgear: None });
            regiments.push(Regiment { kind: Arm::Artillery, name: format!("1st {adj} Foot Battery"), companies: 6, per: 8, quality: None, formation: Formation::Line, coat: None, facings: None, headgear: None });
            a.brigades.push(Brigade { officer: format!("Gen. {}", ["Morand", "Hale"][s]), traits, attack: s == 0, regiments });
            a.nation = Some(n);
        }
        Oob { armies, start_hour: 10, day: 169 }
    }

    /// The scenario arguments that carry this order of battle in a save.
    pub fn to_arg(&self) -> String {
        self.to_text().bytes().map(|b| format!("{b:02x}")).collect()
    }
    pub fn from_arg(arg: &str) -> Option<Oob> {
        let bytes: Option<Vec<u8>> = (0..arg.len() / 2).map(|i| u8::from_str_radix(arg.get(2 * i..2 * i + 2)?, 16).ok()).collect();
        Oob::parse(&String::from_utf8(bytes?).ok()?).ok()
    }
}

/// Build the battle an order of battle describes: the armies face each
/// other 1 km apart on the open ground of the world's battle site, foot in
/// the centre, guns on the wings, horse behind them. Each brigade's
/// officer holds or attacks as written.
pub fn battle(world: Arc<World>, oob: &Oob, seed: u64) -> Sim {
    let armies = [0, 1].map(|s| {
        let a = &oob.armies[s];
        let ids: Vec<&str> = a.doctrines.iter().map(String::as_str).collect();
        let l = Loadout::new(&ids, a.budget).expect("validated");
        Army { name: a.name.clone(), rules: l.rules(), loadout: l }
    });
    let mut sim = Sim::new(world.clone(), ClockParams { start_s: oob.start_hour as i64 * 3600, day_of_year: oob.day, latitude_e2: 5068 }, armies)
        .with_seed(seed);
    let nations = [0, 1].map(|s| oob.armies[s].nation.clone().unwrap_or_else(|| Nation::generate(world.params.seed, s as u64)));
    sim.dress(Some(nations));
    let (site, dir) = open_ground(&world, 1000);
    for side in Side::BOTH {
        let a = &oob.armies[side.idx()];
        let (centre, facing) = match side {
            Side::French => (site, dir),
            Side::Allied => (site + dir.scale(fxi(1000)), -dir),
        };
        let right = V2::local_to_world(facing, ONE, ZERO);
        let regs: Vec<&Regiment> = a.brigades.iter().flat_map(|b| &b.regiments).collect();
        let foot: Vec<&&Regiment> = regs.iter().filter(|r| r.kind == Arm::Infantry).collect();
        let frontage = crate::SlotParams::new(sim.rules(side), 6, 100).line_frontage() + fxi(30);
        let nf = foot.len() as i64;
        let wing = frontage * fxi(nf) / fxi(2) + fxi(60);
        let (mut kf, mut kg, mut kh) = (0i64, 0i64, 0i64);
        let mut ids: Vec<(String, u32)> = Vec::new();
        for b in &a.brigades {
            let mut units = Vec::new();
            for r in &b.regiments {
                let p = match r.kind {
                    Arm::Infantry => {
                        kf += 1;
                        centre + right.scale(frontage * (fxi(2 * (kf - 1) - (nf - 1)) / fxi(2)))
                    }
                    Arm::Artillery => {
                        kg += 1;
                        let s = if kg % 2 == 1 { ONE } else { -ONE };
                        centre + right.scale((wing + fxi(60 * ((kg - 1) / 2))) * s) + facing.scale(fxi(20))
                    }
                    Arm::Cavalry => {
                        kh += 1;
                        let s = if kh % 2 == 1 { -ONE } else { ONE };
                        centre + right.scale((wing + fxi(150) + fxi(120 * ((kh - 1) / 2))) * s) - facing.scale(fxi(200))
                    }
                };
                let id = sim.add_unit(side, r.kind, &r.name, p, facing, r.formation, r.companies, r.per);
                if let Some(q) = r.quality {
                    sim.bns[id as usize].quality = Fx::from_num(q as i64) / fxi(100);
                }
                sim.custom_sync_public();
                if let Some(u) = sim.custom.uniforms.get_mut(id as usize) {
                    let base: Uniform = *u;
                    *u = Uniform {
                        coat: r.coat.unwrap_or(base.coat),
                        facings: r.facings.unwrap_or(base.facings),
                        trousers: base.trousers,
                        headgear: r.headgear.unwrap_or(base.headgear),
                    };
                }
                if r.kind == Arm::Infantry {
                    units.push(id);
                }
                ids.push((r.name.clone(), id));
            }
            let (aggr, caution) = if b.attack { (fx(6, 10), fx(4, 10)) } else { (fx(3, 10), fx(5, 10)) };
            let o = sim.add_officer(side, &b.officer, centre - facing.scale(fxi(80)), units, aggr, caution, 20);
            sim.custom_sync_public();
            if let Some(t) = &b.traits {
                sim.give_traits(o, t.clone());
            }
        }
        for e in &a.elites {
            let parents: Vec<u32> = e.iter().filter_map(|n| ids.iter().find(|(m, _)| m == n).map(|(_, id)| *id)).collect();
            let n = sim.custom.elites.iter().filter(|(x, _)| sim.bns[*x as usize].side == side).count() + 1;
            let name = format!("{} Combined Grenadiers", crate::ordinal(n));
            if let Some(id) = sim.form_elites(side, &parents, &name) {
                // The elites go under the first parent's officer.
                if let Some(o) = sim.officers.iter_mut().find(|o| o.side == side && o.units.contains(&parents[0])) {
                    o.units.push(id);
                    o.sent.push(None);
                    o.works.push(Vec::new());
                }
            }
        }
    }
    // Intents: holders hold where they stand; attackers go for the enemy centre.
    for o in 0..sim.officers.len() {
        let side = sim.officers[o].side;
        let a = &oob.armies[side.idx()];
        let k = sim.officers.iter().take(o).filter(|x| x.side == side).count();
        let Some(b) = a.brigades.get(k) else { continue };
        let me = sim.army_centre(side).unwrap_or(site);
        let foe = sim.army_centre(side.foe()).unwrap_or(site);
        let intent = if b.attack { Intent::Attack { objective: foe } } else { Intent::Hold { at: me, facing: (foe - me).norm(), dig: false } };
        sim.set_intent(o as u32, intent);
    }
    sim
}

/// Fight an order-of-battle battle to its verdict (or `max_s`).
pub fn fight(sim: &mut Sim, max_s: i64) -> Option<crate::will::Verdict> {
    let seen = sim.will.history.len();
    for _ in 0..max_s * crate::TICKS_PER_SEC {
        sim.step();
        if sim.will.history.len() > seen {
            return sim.will.history.get(seen).copied();
        }
    }
    None
}

/// A plain-words description of an order of battle, for `rl_cli oob check`.
pub fn describe(oob: &Oob, seed: u64) -> String {
    let mut s = String::new();
    for (i, a) in oob.armies.iter().enumerate() {
        let n = a.nation.clone().unwrap_or_else(|| Nation::generate(seed, i as u64));
        let regs: Vec<&Regiment> = a.brigades.iter().flat_map(|b| &b.regiments).collect();
        let men: u32 = regs.iter().filter(|r| r.kind != Arm::Artillery).map(|r| r.companies * r.per).sum();
        let guns: u32 = regs.iter().filter(|r| r.kind == Arm::Artillery).map(|r| r.companies).sum();
        let _ = writeln!(
            s,
            "{} ({}): {} men and {} guns in {} brigade(s); {} coats with {} facings; leans to {}; doctrines: {}",
            a.name,
            n.adjective,
            men,
            guns,
            a.brigades.len(),
            colour_name(n.foot.coat),
            colour_name(n.foot.facings),
            n.leaning.name(),
            if a.doctrines.is_empty() { "none".into() } else { a.doctrines.join(", ") }
        );
        for (k, b) in a.brigades.iter().enumerate() {
            let t = b.traits.clone().unwrap_or_else(|| n.officer_traits(seed, k as u64));
            let _ = writeln!(
                s,
                "  {} ({}), {}: {}",
                b.officer,
                if t.is_empty() { "no marked traits".to_string() } else { t.iter().map(|t| t.name()).collect::<Vec<_>>().join(", ") },
                if b.attack { "attacks" } else { "holds" },
                b.regiments.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ")
            );
        }
        for e in &a.elites {
            let _ = writeln!(s, "  flank companies of {} form a combined elite battalion", e.join(", "));
        }
    }
    let [fc, ac] = [0, 1].map(|i| oob.armies[i].nation.clone().unwrap_or_else(|| Nation::generate(seed, i as u64)).foot.coat);
    if Rgb::dist(fc, ac) < crate::custom::MISTAKEN_DIST {
        let _ = writeln!(s, "Warning: the two armies' coats are alike: in thick smoke, men may fire on their own side.");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_round_trips_through_text_and_arg() {
        let o = Oob::example(1809);
        let t = o.to_text();
        let back = Oob::parse(&t).unwrap_or_else(|e| panic!("{e}\n{t}"));
        assert_eq!(back.to_text(), t);
        assert_eq!(Oob::from_arg(&o.to_arg()).map(|x| x.to_text()), Some(t));
    }

    #[test]
    fn errors_name_the_line() {
        let e = Oob::parse("army french\nbattalion \"A\" companies=40\n").unwrap_err();
        assert_eq!(e.line, 2);
        let e = Oob::parse("army french\nbattalion A\nbattalion B\narmy allied\nbattalion C\nelites C Z\n").unwrap_err();
        assert!(e.msg.contains("no battalion called Z"), "{}", e.msg);
        assert!(Oob::parse("army french doctrines=drill_two_rank,drill_musketry,drill_bayonet budget=3\nbattalion A\narmy allied\nbattalion B\n").is_err());
    }
}
