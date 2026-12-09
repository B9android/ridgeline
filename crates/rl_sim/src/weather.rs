//! Weather: the sky, the temperature, and what they do to the ground.
//!
//! A deterministic Markov chain over sky states, stepped every half hour of
//! sim time from its own RNG stream (`Stream::Weather`, id 1; id 0 is the
//! smoke field's wind). Every minute the ground answers: rain soaks the soil
//! into mud and, hours later, swells the rivers; sun and wind dry it; snow
//! lies when it is cold and melts when it is not.
//!
//! What it changes in the battle and the campaign:
//! - going: mud on dirt roads and ploughland, snow everywhere, fords closed
//!   by floods (through `rl_world::Conditions`);
//! - fire: wet priming misfires (rain, storm, snow);
//! - sight: rain, snow and fog shorten what a spotter can see and how far
//!   a battery can find a target;
//! - artillery: in deep mud a round shot buries itself at first graze;
//! - supply: snow buries the forage.
//!
//! Scenarios built for measurement (the M1 to M6 exit tests) use
//! `Weather::fixed`, a still summer day that never changes; the campaign and
//! the client's battles use `Weather::dynamic` or a named preset.

use rl_core::{Fx, ONE, Rng, StateHasher, Stream, ZERO, fx, fxi, stream_seed};
use rl_world::Conditions;

/// Ticks between ground updates (one minute).
pub const GROUND_TICKS: u64 = 240;
/// Ticks between sky changes (half an hour).
pub const SKY_TICKS: u64 = 7_200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Sky {
    Clear,
    Cloudy,
    Overcast,
    Rain,
    Storm,
    Snow,
    Fog,
}

impl Sky {
    pub const ALL: [Sky; 7] = [Sky::Clear, Sky::Cloudy, Sky::Overcast, Sky::Rain, Sky::Storm, Sky::Snow, Sky::Fog];
    pub fn name(self) -> &'static str {
        match self {
            Sky::Clear => "clear",
            Sky::Cloudy => "cloudy",
            Sky::Overcast => "overcast",
            Sky::Rain => "rain",
            Sky::Storm => "storm",
            Sky::Snow => "snow",
            Sky::Fog => "fog",
        }
    }
    pub fn parse(s: &str) -> Option<Sky> {
        Sky::ALL.into_iter().find(|k| k.name() == s)
    }
    /// Falling rain or snow.
    pub fn wet(self) -> bool {
        matches!(self, Sky::Rain | Sky::Storm | Sky::Snow)
    }
}

#[derive(Clone, Debug)]
pub struct Weather {
    pub sky: Sky,
    /// Air temperature at the battle, °C.
    pub temp_c: Fx,
    /// Soil saturation, 0..1.
    pub mud: Fx,
    /// Lying snow, centimetres.
    pub snow_cm: Fx,
    /// Rivers above their summer level, 0..1.
    pub flood: Fx,
    /// False: the sky never changes (the measured test scenarios).
    pub dynamic: bool,
    /// Seasonal mean temperature at the battle, °C (latitude, day, height).
    season_c: Fx,
    rng: Rng,
}

impl Weather {
    /// A still, dry summer day that never changes.
    pub fn fixed(seed: u64) -> Weather {
        Weather {
            sky: Sky::Clear,
            temp_c: fxi(18),
            mud: ZERO,
            snow_cm: ZERO,
            flood: ZERO,
            dynamic: false,
            season_c: fxi(18),
            rng: Rng::new(stream_seed(seed, Stream::Weather, 1)),
        }
    }

    /// Weather that changes with the hours, starting from what the season
    /// makes likely. `height_m` is the ground at the battle; `day_of_year`
    /// and `latitude_e2` come from the clock.
    pub fn dynamic(seed: u64, day_of_year: u16, latitude_e2: i32, height_m: i64, hour: i64) -> Weather {
        let mut rng = Rng::new(stream_seed(seed, Stream::Weather, 1));
        let season_c = season_mean(day_of_year, latitude_e2, height_m);
        let winter = season_c < fxi(4);
        // The opening sky: summer is mostly fair, winter mostly grey.
        let roll = rng.below(100) as i64;
        let table: [(Sky, i64); 6] = if winter {
            [(Sky::Clear, 15), (Sky::Cloudy, 20), (Sky::Overcast, 30), (Sky::Rain, 15), (Sky::Fog, 10), (Sky::Storm, 10)]
        } else {
            [(Sky::Clear, 40), (Sky::Cloudy, 28), (Sky::Overcast, 12), (Sky::Rain, 12), (Sky::Fog, 5), (Sky::Storm, 3)]
        };
        let mut acc = 0;
        let mut sky = Sky::Clear;
        for (k, p) in table {
            acc += p;
            if roll < acc {
                sky = k;
                break;
            }
        }
        let mut w = Weather { sky, temp_c: season_c, mud: ZERO, snow_cm: ZERO, flood: ZERO, dynamic: true, season_c, rng };
        w.temp_c = w.air_temp(hour);
        if w.temp_c < ONE && w.sky.wet() {
            w.sky = Sky::Snow;
        }
        // The days before: wet weather has already soaked the ground.
        let prior = w.rng.unit();
        w.mud = match w.sky {
            Sky::Rain | Sky::Storm => fx(35, 100) + prior * fx(4, 10),
            Sky::Overcast | Sky::Fog | Sky::Snow => prior * fx(35, 100),
            _ => prior * fx(15, 100),
        };
        w.flood = w.mud * fx(5, 10);
        if winter && w.temp_c < fxi(1) {
            w.snow_cm = fxi(3) + w.rng.unit() * fxi(25);
        }
        w
    }

    /// A named sky that holds (for the client's `--weather` and scenario args).
    pub fn preset(seed: u64, sky: Sky, day_of_year: u16, latitude_e2: i32, height_m: i64, hour: i64) -> Weather {
        let mut w = Weather::dynamic(seed, day_of_year, latitude_e2, height_m, hour);
        w.dynamic = false;
        w.sky = sky;
        match sky {
            Sky::Rain => {
                w.mud = fx(6, 10);
                w.flood = fx(35, 100);
            }
            Sky::Storm => {
                w.mud = fx(85, 100);
                w.flood = fx(6, 10);
            }
            Sky::Snow => {
                w.temp_c = w.temp_c.min(fxi(-3));
                w.season_c = w.season_c.min(fxi(-1));
                w.snow_cm = w.snow_cm.max(fxi(20));
                w.mud = fx(2, 10);
            }
            Sky::Fog => w.mud = fx(25, 100),
            _ => {
                w.mud = ZERO;
                w.flood = ZERO;
                w.snow_cm = ZERO;
            }
        }
        w
    }

    /// Air temperature at `hour` (0..24): the seasonal mean, coldest before
    /// dawn and warmest mid-afternoon; cloud keeps the swing small.
    fn air_temp(&self, hour: i64) -> Fx {
        // A triangle from 05:00 (−1) to 15:00 (+1).
        let h = hour.rem_euclid(24);
        let t = if (5..15).contains(&h) { fx(h - 5, 5) - ONE } else { ONE - fx((h + 24 - 15) % 24, 7) };
        let swing = match self.sky {
            Sky::Clear => fxi(6),
            Sky::Cloudy => fxi(4),
            _ => fxi(2),
        };
        let wet = if self.sky.wet() { fxi(-2) } else { ZERO };
        self.season_c + t.clamp(-ONE, ONE) * swing + wet
    }

    /// One tick. Does nothing between minute marks or when fixed.
    pub fn step(&mut self, tick: u64, hour: i64) {
        if !self.dynamic || !tick.is_multiple_of(GROUND_TICKS) {
            return;
        }
        if tick > 0 && tick.is_multiple_of(SKY_TICKS) {
            self.change_sky(hour);
        }
        self.temp_c = self.air_temp(hour);
        let per_min = |pct_per_hour: i64| fx(pct_per_hour, 6_000);
        let warm = self.temp_c > fxi(1);
        // Rain soaks the ground; sun and wind dry it.
        let wetting = match self.sky {
            Sky::Rain if warm => per_min(24),
            Sky::Storm if warm => per_min(55),
            Sky::Fog => per_min(1),
            _ => ZERO,
        };
        let drying = match self.sky {
            Sky::Clear => per_min(7),
            Sky::Cloudy => per_min(4),
            Sky::Overcast => per_min(1),
            _ => ZERO,
        } * if self.temp_c > fxi(15) { fxi(2) } else { ONE };
        // Falling snow lies when it is cold; it melts into the ground when not.
        let mut melt = ZERO;
        if self.sky == Sky::Snow && !warm {
            self.snow_cm += fx(5, 100);
        } else if self.sky.wet() && !warm {
            self.snow_cm += fx(2, 100);
        }
        if warm && self.snow_cm > ZERO {
            melt = (self.temp_c * fx(1, 100)).min(self.snow_cm);
            self.snow_cm -= melt;
        }
        self.mud = (self.mud + wetting + melt * fx(2, 100) - drying).clamp(ZERO, ONE);
        // Rivers follow the soaked ground, hours behind it.
        self.flood = (self.flood + (self.mud - self.flood) * fx(3, 1000)).clamp(ZERO, ONE);
    }

    fn change_sky(&mut self, hour: i64) {
        let roll = self.rng.below(1000) as i64;
        let morning = (4..9).contains(&hour.rem_euclid(24));
        // Per half hour, ‰: (next sky, chance).
        let moves: &[(Sky, i64)] = match self.sky {
            Sky::Clear => &[(Sky::Cloudy, 110), (Sky::Fog, if morning { 40 } else { 0 })],
            Sky::Cloudy => &[(Sky::Clear, 90), (Sky::Overcast, 110)],
            Sky::Overcast => &[(Sky::Cloudy, 90), (Sky::Rain, 120), (Sky::Fog, if morning { 60 } else { 15 })],
            Sky::Rain => &[(Sky::Overcast, 110), (Sky::Storm, 45)],
            Sky::Storm => &[(Sky::Rain, 260)],
            Sky::Snow => &[(Sky::Overcast, 110)],
            Sky::Fog => &[(Sky::Cloudy, if hour.rem_euclid(24) >= 9 { 400 } else { 120 })],
        };
        let mut acc = 0;
        for &(next, p) in moves {
            acc += p;
            if roll < acc {
                self.sky = next;
                break;
            }
        }
        if self.sky.wet() && self.temp_c < ONE {
            self.sky = Sky::Snow;
        } else if self.sky == Sky::Snow && self.temp_c > fxi(2) {
            self.sky = Sky::Rain;
        }
    }

    /// The ground as `rl_world` takes it.
    pub fn conditions(&self) -> Conditions {
        Conditions {
            mud_pct: (self.mud * fxi(100)).to_num(),
            snow_cm: self.snow_cm.to_num(),
            flood_pct: (self.flood * fxi(100)).to_num(),
        }
    }

    /// Extra chance that a musket's priming is too wet to fire.
    pub fn misfire_add(&self) -> Fx {
        match self.sky {
            Sky::Rain => fx(12, 100),
            Sky::Storm => fx(28, 100),
            Sky::Snow => fx(8, 100),
            Sky::Fog => fx(2, 100),
            _ => ZERO,
        }
    }

    /// How far a man sees, as a share of a clear day.
    pub fn visibility(&self) -> Fx {
        match self.sky {
            Sky::Clear | Sky::Cloudy => ONE,
            Sky::Overcast => fx(9, 10),
            Sky::Rain => fx(6, 10),
            Sky::Storm => fx(4, 10),
            Sky::Snow => fx(5, 10),
            Sky::Fog => fx(22, 100),
        }
    }

    /// The soil is so wet that round shot buries itself wherever it lands.
    pub fn deep_mud(&self) -> bool {
        self.mud > fx(45, 100) || self.snow_cm > fxi(15)
    }

    /// What foraging parties still find, as a share of a dry day.
    pub fn forage_share(&self) -> Fx {
        (ONE - self.snow_cm / fxi(40)).max(fx(2, 10))
    }

    pub fn hash_into(&self, h: &mut StateHasher) {
        h.u64(self.sky as u64 | (self.dynamic as u64) << 8);
        h.fx(self.temp_c);
        h.fx(self.mud);
        h.fx(self.snow_cm);
        h.fx(self.flood);
        h.fx(self.season_c);
    }
}

/// Seasonal mean temperature, °C: about 9 °C a year round at 50° N, ±10 °C
/// with the season (warmest late July), colder further north and 0.65 °C
/// colder for every hundred metres up.
pub fn season_mean(day_of_year: u16, latitude_e2: i32, height_m: i64) -> Fx {
    // A cosine of the day from 200 (late July), as a 4096-step circle.
    let phase = ((day_of_year as i64 - 200).rem_euclid(365)) * 4_096 / 365;
    let c = icos(phase);
    let lat = fx(latitude_e2 as i64 - 5_000, 100);
    fxi(9) + Fx::from_num(c) * fxi(10) / fxi(1_024) - lat * fx(6, 10) - fx(height_m * 65, 10_000)
}

/// Cosine on a 4096-step circle, ±1024 (parabola pieces).
fn icos(phase: i64) -> i64 {
    let s = |p: i64| {
        let p = p.rem_euclid(4_096);
        let (half, sign) = if p < 2_048 { (p, 1) } else { (p - 2_048, -1) };
        sign * 4 * half * (2_048 - half) / 2_048 / 2
    };
    s(phase + 1_024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seasons() {
        assert!(season_mean(200, 5_068, 0) > fxi(17));
        assert!(season_mean(15, 5_068, 0) < fxi(1));
        assert!(season_mean(200, 5_068, 800) < season_mean(200, 5_068, 0) - fxi(4));
    }

    #[test]
    fn rain_makes_mud_and_floods_then_the_sun_dries_it() {
        let mut w = Weather::preset(1, Sky::Rain, 169, 5_068, 50, 10);
        w.dynamic = true;
        w.mud = ZERO;
        w.flood = ZERO;
        let mut tick = 1;
        // Three hours of rain (hold the sky).
        for _ in 0..180 {
            w.sky = Sky::Rain;
            w.step(tick * GROUND_TICKS, 10);
            tick += 1;
        }
        assert!(w.mud > fx(6, 10), "mud {}", w.mud);
        assert!(w.flood > fx(1, 10), "flood {}", w.flood);
        let wet = w.mud;
        for _ in 0..240 {
            w.sky = Sky::Clear;
            w.step(tick * GROUND_TICKS, 13);
            tick += 1;
        }
        assert!(w.mud < wet / fxi(2), "four sunny hours dry the ground: {}", w.mud);
    }

    #[test]
    fn snow_lies_in_the_cold() {
        let mut w = Weather::preset(2, Sky::Snow, 15, 5_068, 100, 10);
        w.dynamic = true;
        let before = w.snow_cm;
        for t in 1..120u64 {
            w.sky = Sky::Snow;
            w.step(t * GROUND_TICKS, 10);
        }
        assert!(w.snow_cm > before + fxi(4));
        assert!(w.conditions().snow_cm > 20);
    }

    #[test]
    fn the_chain_is_deterministic() {
        let run = || {
            let mut w = Weather::dynamic(9, 300, 5_068, 40, 6);
            let mut skies = vec![];
            for t in 0..(48 * 3600 * 4) as u64 {
                if t.is_multiple_of(GROUND_TICKS) {
                    w.step(t, 6 + (t / (3600 * 4)) as i64);
                }
                if t.is_multiple_of(SKY_TICKS) {
                    skies.push(w.sky);
                }
            }
            (skies, w)
        };
        let (a, wa) = run();
        let (b, wb) = run();
        assert_eq!(a, b);
        let (mut ha, mut hb) = (StateHasher::default(), StateHasher::default());
        wa.hash_into(&mut ha);
        wb.hash_into(&mut hb);
        assert_eq!(ha.finish(), hb.finish());
        assert!(a.iter().any(|&s| s != a[0]), "two days of weather change the sky");
    }
}
