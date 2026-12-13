//! Saves: a game is its scenario, its seeds and the commands the player gave.
//! Loading rebuilds the scenario and replays the log to the saved tick; the
//! sim is deterministic, so the result is the same state, bit for bit (the
//! state hash is stored to prove it).
//!
//! The format is plain text, one command per line, with fixed-point values as
//! their raw bits so nothing is lost to decimal rounding.

use crate::campaign::Building;
use crate::politics::Reply;
use crate::{Arm, Command, Directive, Formation, Intent, Side};
use rl_core::{Fx, V2};
use rl_rules::WorkKind;
use std::fmt::Write as _;

pub const MAGIC: &str = "ridgeline-save 1";

/// Which sim a save was played on. A save is its command log, replayed
/// through the sim, so a save from another sim would play out differently:
/// it is refused with a message rather than loaded into a different battle.
/// Bump this whenever the golden hashes are re-blessed (the golden check
/// refuses to re-bless until it is bumped). Saves written before this line
/// existed read as sim 1.
pub const SIM_VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Save {
    /// Scenario name and arguments, as `scenario::by_name` takes them.
    pub scenario: String,
    pub args: Vec<String>,
    pub world_seed: u64,
    pub world_size_m: i64,
    /// The [`SIM_VERSION`] it was played on (1: written before saves said).
    pub sim: u32,
    pub tick: u64,
    /// State hash at `tick`, to check a load.
    pub hash: u64,
    pub log: Vec<(u64, Command)>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

impl Save {
    /// Whether this build can resume it: played on this build's sim.
    pub fn playable(&self) -> bool {
        self.sim == SIM_VERSION
    }

    /// Why it can't be resumed, in words for the player, if it can't.
    pub fn refusal(&self) -> Option<String> {
        (!self.playable()).then(|| {
            format!(
                "This save was played on an {} version of Ridgeline (battle rules {}, this one has {}). \
                 Its orders would play out differently now, so it can't be resumed.",
                if self.sim < SIM_VERSION { "older" } else { "newer" },
                self.sim,
                SIM_VERSION
            )
        })
    }

    /// The island this save was played on: its seed and size, shaped by the
    /// `world=<settings>` argument when the player shaped it.
    pub fn world(&self) -> rl_world::World {
        // The training ground is laid by hand, not generated from a seed.
        if self.scenario == "training" {
            return rl_world::World::training_ground();
        }
        let params = rl_world::WorldParams { seed: self.world_seed, size_m: self.world_size_m, spacing_m: 16 };
        rl_world::World::generate_with(params, rl_world::GenSettings::from_args(&self.args))
    }

    pub fn to_text(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "{MAGIC}");
        let _ = writeln!(s, "sim {}", self.sim);
        let _ = writeln!(s, "scenario {} {}", self.scenario, self.args.join(" "));
        let _ = writeln!(s, "world {} {}", self.world_seed, self.world_size_m);
        let _ = writeln!(s, "tick {} {:016x}", self.tick, self.hash);
        for (t, c) in &self.log {
            let _ = writeln!(s, "cmd {t} {}", encode(c));
        }
        s
    }

    pub fn from_text(text: &str) -> Result<Save, ParseError> {
        let err = |m: &str| ParseError(m.to_string());
        let mut lines = text.lines();
        if lines.next() != Some(MAGIC) {
            return Err(err("not a ridgeline save"));
        }
        let mut save = Save { scenario: String::new(), args: vec![], world_seed: 0, world_size_m: 0, sim: 1, tick: 0, hash: 0, log: vec![] };
        for line in lines {
            let mut w = line.split_whitespace();
            match w.next() {
                Some("scenario") => {
                    save.scenario = w.next().ok_or(err("scenario name"))?.to_string();
                    save.args = w.map(str::to_string).collect();
                }
                Some("sim") => save.sim = num(w.next())?,
                Some("world") => {
                    save.world_seed = num(w.next())?;
                    save.world_size_m = num(w.next())?;
                }
                Some("tick") => {
                    save.tick = num(w.next())?;
                    save.hash = u64::from_str_radix(w.next().ok_or(err("hash"))?, 16).map_err(|_| err("hash"))?;
                }
                Some("cmd") => {
                    let t = num(w.next())?;
                    let rest: Vec<&str> = w.collect();
                    save.log.push((t, decode(&rest)?));
                }
                None => {}
                Some(x) => return Err(ParseError(format!("unknown line '{x}'"))),
            }
        }
        Ok(save)
    }
}

fn num<T: std::str::FromStr>(s: Option<&str>) -> Result<T, ParseError> {
    s.and_then(|s| s.parse().ok()).ok_or(ParseError("bad number".into()))
}

fn v(p: V2) -> String {
    format!("{} {}", p.x.to_bits(), p.y.to_bits())
}

fn side(s: Side) -> u8 {
    s as u8
}

fn formation(f: Formation) -> u8 {
    f as u8
}

/// One command as tokens: a name, then its fields.
pub fn encode(c: &Command) -> String {
    match *c {
        Command::MoveTo { bn, to } => format!("move {bn} {}", v(to)),
        Command::Halt { bn } => format!("halt {bn}"),
        Command::SetFormation { bn, formation: f } => format!("form {bn} {}", formation(f)),
        Command::PlaceWork { side: s, kind, pos, facing } => format!("work {} {} {} {}", side(s), kind as u8, v(pos), v(facing)),
        Command::Dig { bn, work } => format!("dig {bn} {work}"),
        Command::Charge { bn, target } => format!("charge {bn} {target}"),
        Command::Send { side: s, bn, directive } => {
            let d = match directive {
                Directive::Move(p) => format!("move {}", v(p)),
                Directive::Halt => "halt".into(),
                Directive::Form(f) => format!("form {}", formation(f)),
                Directive::Charge(t) => format!("charge {t}"),
                Directive::Dig(w) => format!("dig {w}"),
            };
            format!("send {} {bn} {d}", side(s))
        }
        Command::Ride { officer, to: Some(p) } => format!("ride {officer} {}", v(p)),
        Command::Ride { officer, to: None } => format!("ride {officer} back"),
        Command::SetIntent { officer, intent } => match intent {
            Intent::Hold { at, facing, dig } => format!("intent {officer} hold {} {} {}", v(at), v(facing), dig as u8),
            Intent::Attack { objective } => format!("intent {officer} attack {}", v(objective)),
        },
        Command::RoadMarch { bn, to, spot, facing } => format!("road {bn} {} {} {}", v(to), v(spot), v(facing)),
        Command::Build { side: s, town, building } => format!("build {} {town} {}", side(s), building as u8),
        Command::Raise { side: s, town, kind } => format!("raise {} {town} {}", side(s), kind as u8),
        Command::Adopt { side: s, doctrine } => format!("adopt {} {doctrine}", side(s)),
        Command::FormElites { side: s, from } => {
            format!("elites {} {}", side(s), from.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(" "))
        }
        Command::Dress { bn, coat, facings, headgear } => format!("dress {bn} {} {} {}", coat.hex(), facings.hex(), headgear.name()),
        Command::ForcedMarch { bn, on } => format!("forced {bn} {}", on as u8),
        Command::IssueBread { bn } => format!("bread {bn}"),
        Command::CutFollowers { side: s, train } => format!("cutfollowers {} {train}", side(s)),
        Command::SetFire { bn, mode } => format!("fire {bn} {}", mode as u8),
        Command::Practice(p) => format!("practice {}", p.encode()),
        Command::Answer { side: s, task, reply } => match reply {
            Reply::Accept => format!("answer {} {task} accept", side(s)),
            Reply::Decline => format!("answer {} {task} decline", side(s)),
            Reply::Instead { town } => format!("answer {} {task} instead {town}", side(s)),
        },
    }
}

struct Toks<'a> {
    t: &'a [&'a str],
    i: usize,
}

impl<'a> Toks<'a> {
    fn word(&mut self) -> Result<&'a str, ParseError> {
        let w = self.t.get(self.i).copied().ok_or(ParseError("command too short".into()))?;
        self.i += 1;
        Ok(w)
    }
    fn peek_word(&self) -> Option<&'a str> {
        self.t.get(self.i).copied()
    }
    fn n<T: std::str::FromStr>(&mut self) -> Result<T, ParseError> {
        let w = self.word()?;
        w.parse().map_err(|_| ParseError(format!("bad number '{w}'")))
    }
    fn v2(&mut self) -> Result<V2, ParseError> {
        let x: i64 = self.n()?;
        let y: i64 = self.n()?;
        Ok(V2::new(Fx::from_bits(x), Fx::from_bits(y)))
    }
    fn side(&mut self) -> Result<Side, ParseError> {
        match self.n::<u8>()? {
            0 => Ok(Side::French),
            1 => Ok(Side::Allied),
            _ => Err(ParseError("bad side".into())),
        }
    }
    fn formation(&mut self) -> Result<Formation, ParseError> {
        match self.n::<u8>()? {
            0 => Ok(Formation::Line),
            1 => Ok(Formation::Column),
            2 => Ok(Formation::Square),
            _ => Err(ParseError("bad formation".into())),
        }
    }
}

pub fn decode(t: &[&str]) -> Result<Command, ParseError> {
    let mut k = Toks { t, i: 0 };
    let name = k.word()?;
    Ok(match name {
        "move" => Command::MoveTo { bn: k.n()?, to: k.v2()? },
        "halt" => Command::Halt { bn: k.n()? },
        "form" => Command::SetFormation { bn: k.n()?, formation: k.formation()? },
        "work" => {
            let side = k.side()?;
            let kind = *WorkKind::ALL.get(k.n::<usize>()?).ok_or(ParseError("bad work".into()))?;
            Command::PlaceWork { side, kind, pos: k.v2()?, facing: k.v2()? }
        }
        "dig" => Command::Dig { bn: k.n()?, work: k.n()? },
        "charge" => Command::Charge { bn: k.n()?, target: k.n()? },
        "send" => {
            let side = k.side()?;
            let bn = k.n()?;
            let directive = match k.word()? {
                "move" => Directive::Move(k.v2()?),
                "halt" => Directive::Halt,
                "form" => Directive::Form(k.formation()?),
                "charge" => Directive::Charge(k.n()?),
                "dig" => Directive::Dig(k.n()?),
                d => return Err(ParseError(format!("bad directive '{d}'"))),
            };
            Command::Send { side, bn, directive }
        }
        "intent" => {
            let officer = k.n()?;
            let intent = match k.word()? {
                "hold" => Intent::Hold { at: k.v2()?, facing: k.v2()?, dig: k.n::<u8>()? != 0 },
                "attack" => Intent::Attack { objective: k.v2()? },
                i => return Err(ParseError(format!("bad intent '{i}'"))),
            };
            Command::SetIntent { officer, intent }
        }
        "ride" => {
            let officer = k.n()?;
            let to = if k.peek_word() == Some("back") {
                k.word()?;
                None
            } else {
                Some(k.v2()?)
            };
            Command::Ride { officer, to }
        }
        "road" => Command::RoadMarch { bn: k.n()?, to: k.v2()?, spot: k.v2()?, facing: k.v2()? },
        "build" => {
            let side = k.side()?;
            let town = k.n()?;
            let building = *Building::ALL.get(k.n::<usize>()?).ok_or(ParseError("bad building".into()))?;
            Command::Build { side, town, building }
        }
        "raise" => {
            let side = k.side()?;
            let town = k.n()?;
            let kind = match k.n::<u8>()? {
                0 => Arm::Infantry,
                1 => Arm::Cavalry,
                2 => Arm::Artillery,
                _ => return Err(ParseError("bad arm".into())),
            };
            Command::Raise { side, town, kind }
        }
        "adopt" => Command::Adopt { side: k.side()?, doctrine: k.n()? },
        "elites" => {
            let side = k.side()?;
            let mut from = [u32::MAX; 6];
            for f in &mut from {
                *f = k.n()?;
            }
            Command::FormElites { side, from }
        }
        "dress" => {
            let bn = k.n()?;
            let colour = |w: &str| crate::custom::Rgb::parse(w).ok_or(ParseError(format!("bad colour '{w}'")));
            let coat = colour(k.word()?)?;
            let facings = colour(k.word()?)?;
            let w = k.word()?;
            let headgear = crate::custom::Headgear::parse(w).ok_or(ParseError(format!("bad headgear '{w}'")))?;
            Command::Dress { bn, coat, facings, headgear }
        }
        "forced" => Command::ForcedMarch { bn: k.n()?, on: k.n::<u8>()? != 0 },
        "fire" => {
            let bn = k.n()?;
            let mode = crate::FireMode::from_u8(k.n()?).ok_or(ParseError("bad fire mode".into()))?;
            Command::SetFire { bn, mode }
        }
        "bread" => Command::IssueBread { bn: k.n()? },
        "practice" => {
            let rest: Vec<&str> = std::iter::from_fn(|| k.word().ok()).collect();
            Command::Practice(crate::training::Practice::decode(&rest).ok_or(ParseError("bad practice tool".into()))?)
        }
        "cutfollowers" => Command::CutFollowers { side: k.side()?, train: k.n()? },
        "answer" => {
            let side = k.side()?;
            let task = k.n()?;
            let reply = match k.word()? {
                "accept" => Reply::Accept,
                "decline" => Reply::Decline,
                "instead" => Reply::Instead { town: k.n()? },
                w => return Err(ParseError(format!("bad reply '{w}'"))),
            };
            Command::Answer { side, task, reply }
        }
        c => return Err(ParseError(format!("unknown command '{c}'"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rl_core::{fx, fxi};

    #[test]
    fn a_save_from_another_sim_is_refused_with_a_reason() {
        let now = Save { scenario: "battle".into(), args: vec![], world_seed: 1, world_size_m: 6144, sim: SIM_VERSION, tick: 0, hash: 0, log: vec![] };
        assert!(now.playable() && now.refusal().is_none());
        let text = now.to_text();
        assert!(text.lines().nth(1) == Some(&*format!("sim {SIM_VERSION}")));
        assert_eq!(Save::from_text(&text).unwrap().sim, SIM_VERSION);
        // A save from before saves said which sim they were played on.
        let old = text.lines().filter(|l| !l.starts_with("sim ")).collect::<Vec<_>>().join("\n");
        let old = Save::from_text(&old).unwrap();
        assert_eq!(old.sim, 1);
        assert!(old.refusal().unwrap().contains("older version"));
    }

    #[test]
    fn every_command_round_trips() {
        let p = V2::new(fx(12345, 7), -fxi(3));
        let cmds = [
            Command::MoveTo { bn: 3, to: p },
            Command::Halt { bn: 1 },
            Command::SetFormation { bn: 2, formation: Formation::Square },
            Command::PlaceWork { side: Side::Allied, kind: WorkKind::Redoubt, pos: p, facing: V2::from_int(0, 1) },
            Command::Dig { bn: 4, work: 9 },
            Command::Charge { bn: 5, target: 6 },
            Command::Send { side: Side::French, bn: 7, directive: Directive::Move(p) },
            Command::Send { side: Side::French, bn: 7, directive: Directive::Form(Formation::Column) },
            Command::SetIntent { officer: 0, intent: Intent::Hold { at: p, facing: p, dig: true } },
            Command::SetIntent { officer: 1, intent: Intent::Attack { objective: p } },
            Command::Ride { officer: 0, to: Some(p) },
            Command::Ride { officer: 1, to: None },
            Command::RoadMarch { bn: 8, to: p, spot: p, facing: p },
            Command::Build { side: Side::Allied, town: 2, building: Building::Academy },
            Command::Raise { side: Side::French, town: 0, kind: Arm::Artillery },
            Command::Adopt { side: Side::Allied, doctrine: 17 },
            Command::FormElites { side: Side::French, from: [1, 2, 3, u32::MAX, u32::MAX, u32::MAX] },
            Command::Dress {
                bn: 4,
                coat: crate::custom::Rgb(38, 66, 42),
                facings: crate::custom::Rgb(1, 2, 3),
                headgear: crate::custom::Headgear::Bearskin,
            },
            Command::ForcedMarch { bn: 3, on: true },
            Command::SetFire { bn: 4, mode: crate::FireMode::ByRank },
            Command::IssueBread { bn: 5 },
            Command::CutFollowers { side: Side::Allied, train: 1 },
            Command::Answer { side: Side::French, task: 3, reply: Reply::Accept },
            Command::Answer { side: Side::French, task: 4, reply: Reply::Decline },
            Command::Answer { side: Side::Allied, task: 5, reply: Reply::Instead { town: 7 } },
        ];
        let save = Save {
            sim: SIM_VERSION,
            scenario: "campaign".into(),
            args: vec!["fire".into(), "guns".into()],
            world_seed: 1809,
            world_size_m: 12288,
            tick: 1000,
            hash: 0xdead_beef,
            log: cmds.iter().enumerate().map(|(i, c)| (i as u64 * 10, *c)).collect(),
        };
        assert_eq!(Save::from_text(&save.to_text()), Ok(save));
    }
}
