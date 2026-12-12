//! Names: each of the island's peoples speaks its own tongue, so a valley
//! settled by one people and conquered by another reads like it on the map.
//! All the syllables here are invented for the island.

use rl_core::Rng;

pub(crate) struct Tongue {
    /// What the language family sounds like (for the chronicle, never shown as a real language).
    pub(crate) heads: &'static [&'static str],
    pub(crate) tails: &'static [&'static str],
    pub(crate) given: &'static [&'static str],
    /// Demonym ending: root + this.
    pub(crate) folk: &'static str,
    /// Words for "saint" and for an abbey, castle and the hills.
    pub(crate) holy: &'static str,
    pub(crate) faith: &'static [&'static str],
}

pub(crate) const TONGUES: [Tongue; 6] = [
    Tongue {
        heads: &["Pen", "Tre", "Lan", "Bod", "Car", "Ros", "Kil", "Dun", "Aber", "Glyn", "Mor", "Bryn", "Tal", "Cwm", "Llys", "Gwen"],
        tails: &["wyn", "dra", "ock", "an", "ell", "ith", "or", "avon", "garth", "mawr", "dun", "rig", "nant", "fach", "ys", "en"],
        given: &["Bran", "Eluned", "Cadoc", "Morwen", "Tegid", "Rhian", "Idris", "Gwenllian", "Owain", "Nest", "Cynan", "Elen"],
        folk: "ians",
        holy: "Saint",
        faith: &["the Old Wells", "the Sky-Mother", "the Nine Saints"],
    },
    Tongue {
        heads: &["Vell", "Mor", "Grau", "Lind", "Ober", "Kalt", "Brann", "Hoch", "Wald", "Eich", "Roth", "Fels", "Sonn", "Tann", "Weiß", "Hirsch"],
        tails: &["dorf", "heim", "bach", "au", "stein", "feld", "burg", "ingen", "haus", "brück", "hofen", "berg", "furt", "wald", "rode", "tal"],
        given: &["Adalbert", "Gisela", "Konrad", "Hedwig", "Ulrich", "Mechtild", "Bertold", "Irmgard", "Ludolf", "Adelheid", "Gerold", "Kunigunde"],
        folk: "er",
        holy: "Sankt",
        faith: &["the Hammer-God", "the Twelve Elders", "the Holy Oak"],
    },
    Tongue {
        heads: &["Val", "Mont", "Belle", "Roque", "Font", "Clair", "Mar", "Castel", "Pont", "Bois", "Beau", "Champ", "Lor", "Ver", "Sauv", "Aure"],
        tails: &["ière", "ac", "eau", "mont", "ville", "ine", "orte", "elle", "ais", "on", "ade", "ignac", "oux", "ard", "ency", "aine"],
        given: &["Aymeric", "Béatrice", "Guilhem", "Ermengarde", "Raimon", "Clémence", "Amaury", "Sibylle", "Bertrand", "Aliénor", "Gaucelm", "Ysabeau"],
        folk: "ois",
        holy: "Saint-",
        faith: &["the Lamp", "the Merciful Lady", "the Three Fires"],
    },
    Tongue {
        heads: &["Hav", "Ster", "Ulf", "Grim", "Sol", "Bjar", "Tor", "Vik", "Skal", "Hrafn", "Ey", "Lang", "Sand", "Kvarn", "Fjall", "Has"],
        tails: &["by", "vik", "ness", "holm", "stad", "fjord", "dal", "thorp", "ey", "garth", "rud", "skar", "vag", "nes", "ö", "sund"],
        given: &["Ulf", "Ragnhild", "Torvald", "Sigrid", "Hakon", "Asta", "Eyvind", "Gudrun", "Ketil", "Thora", "Bjorn", "Halla"],
        folk: "ings",
        holy: "Sankta",
        faith: &["the Sea-Father", "the High Ash", "the One-Eyed"],
    },
    Tongue {
        heads: &["Ky", "Ther", "Ast", "Pel", "Mel", "Kal", "Lyk", "Nax", "Phil", "Ark", "Xen", "Dor", "Ere", "Myr", "Thal", "Ion"],
        tails: &["ia", "os", "ene", "opolis", "ara", "ion", "issa", "ada", "ymna", "eon", "aia", "oe", "akos", "ida", "enta", "ousa"],
        given: &["Kallias", "Thaleia", "Demaratos", "Ismene", "Lykon", "Phaidra", "Nikandros", "Eudokia", "Arkesilas", "Myrto", "Theron", "Kleio"],
        folk: "ites",
        holy: "Hagia",
        faith: &["the Twin Lights", "the Bright One", "the Sun-King"],
    },
    Tongue {
        heads: &["Vel", "Bor", "Grad", "Mir", "Zlat", "Dob", "Kras", "Star", "Bel", "Vys", "Lub", "Dra", "Rus", "Gor", "Ozer", "Brez"],
        tails: &["ovo", "ice", "ograd", "ava", "in", "ec", "sko", "any", "ov", "ina", "ets", "ica", "nik", "ska", "ow", "ary"],
        given: &["Bogdan", "Milena", "Radomir", "Vesna", "Dobroslav", "Zora", "Mstislav", "Ljuba", "Borivoj", "Dragana", "Vlastimir", "Jarka"],
        folk: "ans",
        holy: "Sveti",
        faith: &["the Thunderer", "the Grey Mother", "the Hearth"],
    },
];

const EPITHETS: [&str; 28] = [
    "the Bold", "the Pious", "Ironhand", "the Builder", "the Cruel", "the Wise", "the Lame", "the Fair", "Oathbreaker", "the Young", "the Old",
    "the Shipwright", "the Black", "the Red", "the Peaceful", "the Unready", "Hammer of Rebels", "the Lawgiver", "the Fat", "Longshanks",
    "the Mild", "the Proud", "the Scholar", "the Hunter", "Silvertongue", "the Just", "the Grim", "Twice-Crowned",
];

/// A place name in tongue `lang`.
pub(crate) fn place(rng: &mut Rng, lang: usize) -> String {
    let t = &TONGUES[lang % TONGUES.len()];
    let h = t.heads[rng.below(t.heads.len() as u64) as usize];
    let tail = t.tails[rng.below(t.tails.len() as u64) as usize];
    // "Saint-" style heads join without the tail's capital.
    format!("{h}{tail}")
}

/// A people's own name and its adjective, e.g. ("Hrafnvik", "Hrafnvikings").
pub(crate) fn people(rng: &mut Rng, lang: usize) -> (String, String) {
    let t = &TONGUES[lang % TONGUES.len()];
    let h = t.heads[rng.below(t.heads.len() as u64) as usize].trim_end_matches('-');
    let short = ["a", "e", "o", "an", "ar", "en", "or", "ul"];
    let root = format!("{h}{}", short[rng.below(short.len() as u64) as usize]);
    let folk = format!("{root}{}", t.folk);
    (root, folk)
}

/// A person's name in tongue `lang`.
pub(crate) fn person(rng: &mut Rng, lang: usize) -> String {
    let t = &TONGUES[lang % TONGUES.len()];
    t.given[rng.below(t.given.len() as u64) as usize].to_string()
}

pub(crate) fn epithet(rng: &mut Rng) -> String {
    EPITHETS[rng.below(EPITHETS.len() as u64) as usize].to_string()
}

pub(crate) fn faith(rng: &mut Rng, lang: usize) -> String {
    let t = &TONGUES[lang % TONGUES.len()];
    t.faith[rng.below(t.faith.len() as u64) as usize].to_string()
}

/// An abbey's name, e.g. "Saint-Clémence's Abbey".
pub(crate) fn abbey(rng: &mut Rng, lang: usize) -> String {
    let t = &TONGUES[lang % TONGUES.len()];
    let saint = person(rng, lang);
    let kind = ["Abbey", "Priory", "Hermitage", "Minster"][rng.below(4) as usize];
    let joint = if t.holy.ends_with('-') { "" } else { " " };
    format!("{}{joint}{saint}'s {kind}", t.holy)
}
