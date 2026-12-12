//! The island the player shapes before a game: Factorio-style sliders for the
//! land, its climate and its past, and a handful of presets.
//!
//! Every setting is a whole number, so the settings round-trip through a
//! short text (`land=120,rain=140,...`) that saves and the command line
//! carry. The default settings are the island as it always was: each
//! multiplier is 100 and each offset 0.

/// One slider: its key in the settings text, its label, and five stops.
pub struct Slider {
    pub key: &'static str,
    pub label: &'static str,
    /// What the slider changes, one line for the menu.
    pub hint: &'static str,
    pub stops: [(i32, &'static str); 5],
}

/// The sliders, in the order the menu shows them.
pub const SLIDERS: [Slider; 10] = [
    Slider {
        key: "land",
        label: "Land",
        hint: "How much of the map rises out of the sea.",
        stops: [(70, "A rock"), (85, "Small"), (100, "Normal"), (115, "Large"), (130, "Vast")],
    },
    Slider {
        key: "relief",
        label: "Mountains",
        hint: "Height of the massif and the ridges.",
        stops: [(25, "Downs"), (60, "Hills"), (100, "Normal"), (140, "High"), (185, "Alpine")],
    },
    Slider {
        key: "rain",
        label: "Rainfall",
        hint: "More rain: more rivers, lakes, bogs and woods.",
        stops: [(45, "Arid"), (70, "Dry"), (100, "Normal"), (140, "Wet"), (190, "Sodden")],
    },
    Slider {
        key: "temp",
        label: "Climate",
        hint: "Mean temperature: pine and moor, or olive and scrub.",
        stops: [(-60, "Frigid"), (-30, "Cool"), (0, "Temperate"), (35, "Warm"), (70, "Hot")],
    },
    Slider {
        key: "forest",
        label: "Woodland",
        hint: "How much of the wild land is wooded.",
        stops: [(35, "Bare"), (65, "Sparse"), (100, "Normal"), (140, "Wooded"), (190, "Wildwood")],
    },
    Slider {
        key: "towns",
        label: "Settlement",
        hint: "How many towns and villages the land supports.",
        stops: [(50, "Empty"), (75, "Sparse"), (100, "Normal"), (130, "Busy"), (165, "Crowded")],
    },
    Slider {
        key: "years",
        label: "History",
        hint: "Years of settlement before the campaign.",
        stops: [(150, "150 years"), (300, "300 years"), (600, "600 years"), (1000, "1,000 years"), (1500, "1,500 years")],
    },
    Slider {
        key: "peoples",
        label: "Peoples",
        hint: "Peoples who came to the island over its history.",
        stops: [(1, "One"), (2, "Two"), (3, "Three"), (4, "Four"), (6, "Six")],
    },
    Slider {
        key: "strife",
        label: "Strife",
        hint: "Wars, raids and sieges: ruins, castles and walls.",
        stops: [(20, "Peaceful"), (55, "Quiet"), (100, "Normal"), (160, "Troubled"), (250, "Bloody")],
    },
    Slider {
        key: "roads",
        label: "Roads",
        hint: "How far trade built the road network.",
        stops: [(45, "Tracks"), (70, "Poor"), (100, "Normal"), (135, "Good"), (175, "Turnpikes")],
    },
];

/// The settings for world generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GenSettings {
    /// Land mass, % (pushes the coast out or in).
    pub land: i32,
    /// Mountain height, %.
    pub relief: i32,
    /// Rainfall, %.
    pub rain: i32,
    /// Temperature offset, tenths of a degree C.
    pub temp: i32,
    /// Woodland, %.
    pub forest: i32,
    /// Settlement density, %.
    pub towns: i32,
    /// Years of history simulated before the game.
    pub years: i32,
    /// Peoples that settle the island over its history.
    pub peoples: i32,
    /// Wars and raids, %.
    pub strife: i32,
    /// Road building, %.
    pub roads: i32,
}

impl Default for GenSettings {
    fn default() -> Self {
        GenSettings { land: 100, relief: 100, rain: 100, temp: 0, forest: 100, towns: 100, years: 600, peoples: 3, strife: 100, roads: 100 }
    }
}

/// Presets: (name, one line, settings text applied over the defaults).
pub const PRESETS: [(&str, &str, &str); 8] = [
    ("Temperate", "The island as charted: farms, woods, a massif, three peoples.", ""),
    ("Highlands", "Granite mountains, cold glens and few roads.", "relief=185,temp=-30,rain=140,towns=75,roads=70"),
    ("Fenland", "Low, wet and flat: rivers, meres, bogs and causeways.", "relief=25,rain=190,forest=65,land=115"),
    ("Mediterranean", "Hot dry hills, scrub and olive terraces, an old sea trade.", "temp=70,rain=45,forest=65,years=1500,peoples=4"),
    ("Northern", "Pine, moor and fjord-cut coasts settled by sea raiders.", "temp=-60,rain=140,forest=140,strife=160,peoples=4"),
    ("Old Kingdom", "A thousand years of towns, turnpikes and cathedrals.", "years=1500,towns=165,roads=175,strife=55"),
    ("Frontier", "Newly settled wild country with few roads.", "years=150,towns=50,roads=45,forest=190,peoples=1"),
    ("War-torn", "Centuries of feuding peoples: castles and ruins everywhere.", "strife=250,peoples=6,years=1000"),
];

impl GenSettings {
    pub fn get(&self, key: &str) -> Option<i32> {
        Some(match key {
            "land" => self.land,
            "relief" => self.relief,
            "rain" => self.rain,
            "temp" => self.temp,
            "forest" => self.forest,
            "towns" => self.towns,
            "years" => self.years,
            "peoples" => self.peoples,
            "strife" => self.strife,
            "roads" => self.roads,
            _ => return None,
        })
    }

    pub fn set(&mut self, key: &str, v: i32) -> bool {
        let slot = match key {
            "land" => &mut self.land,
            "relief" => &mut self.relief,
            "rain" => &mut self.rain,
            "temp" => &mut self.temp,
            "forest" => &mut self.forest,
            "towns" => &mut self.towns,
            "years" => &mut self.years,
            "peoples" => &mut self.peoples,
            "strife" => &mut self.strife,
            "roads" => &mut self.roads,
            _ => return false,
        };
        *slot = v;
        self.clamp();
        true
    }

    /// Keep every setting in a range the generator handles.
    pub fn clamp(&mut self) {
        self.land = self.land.clamp(50, 150);
        self.relief = self.relief.clamp(0, 250);
        self.rain = self.rain.clamp(25, 250);
        self.temp = self.temp.clamp(-100, 100);
        self.forest = self.forest.clamp(0, 250);
        self.towns = self.towns.clamp(30, 200);
        self.years = self.years.clamp(50, 2_000);
        self.peoples = self.peoples.clamp(1, 6);
        self.strife = self.strife.clamp(0, 300);
        self.roads = self.roads.clamp(20, 220);
    }

    /// `key=value` pairs over the defaults, e.g. `rain=140,temp=-30`.
    pub fn parse(text: &str) -> Option<GenSettings> {
        let mut g = GenSettings::default();
        for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (k, v) = part.split_once('=')?;
            if !g.set(k.trim(), v.trim().parse().ok()?) {
                return None;
            }
        }
        Some(g)
    }

    /// A preset by name (case-insensitive), or settings text.
    pub fn preset_or_parse(text: &str) -> Option<GenSettings> {
        PRESETS.iter().find(|p| p.0.eq_ignore_ascii_case(text)).and_then(|p| GenSettings::parse(p.2)).or_else(|| GenSettings::parse(text))
    }

    /// Only the settings that differ from the defaults; empty for defaults.
    pub fn to_text(&self) -> String {
        let d = GenSettings::default();
        SLIDERS
            .iter()
            .filter_map(|s| {
                let v = self.get(s.key)?;
                (v != d.get(s.key)?).then(|| format!("{}={v}", s.key))
            })
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The settings a save or scenario carries as `world=<text>`, or defaults.
    pub fn from_args(args: &[String]) -> GenSettings {
        args.iter().find_map(|a| a.strip_prefix("world=")).and_then(GenSettings::parse).unwrap_or_default()
    }

    /// The stop a slider sits at (the nearest, for settings typed by hand).
    pub fn stop(&self, slider: usize) -> usize {
        let s = &SLIDERS[slider];
        let v = self.get(s.key).unwrap_or(0);
        (0..5).min_by_key(|&i| (s.stops[i].0 - v).abs()).unwrap_or(2)
    }

    /// The preset these settings match, if any.
    pub fn preset(&self) -> Option<usize> {
        PRESETS.iter().position(|p| GenSettings::parse(p.2).as_ref() == Some(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_through_text() {
        assert_eq!(GenSettings::default().to_text(), "");
        for p in PRESETS {
            let g = GenSettings::preset_or_parse(p.0).expect("preset");
            assert_eq!(GenSettings::parse(&g.to_text()), Some(g), "{}", p.0);
            assert_eq!(g.preset().map(|i| PRESETS[i].0), Some(p.0));
        }
        assert_eq!(GenSettings::parse("rain=140,bogus=1"), None);
        let args = vec!["shock".to_string(), "world=temp=-30,rain=140".to_string()];
        assert_eq!(GenSettings::from_args(&args).temp, -30);
    }
}
