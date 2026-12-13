//! Where saved games live, what each one is, and starting the game afresh
//! (to load a save or go back to the main menu from a battle, the game
//! starts itself again with the right arguments: the scene is rebuilt from
//! nothing, exactly as a cold start would).
//!
//! A save is `rl_sim`'s plain-text command log. Regiment names the player
//! gave sit beside it in `<save>.names`, one `id<TAB>name` per line, since
//! names are the player's own and never reach the sim.

use rl_sim::save::Save;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The saves folder: `RIDGELINE_SAVES` if set, else the platform's data
/// folder (`%APPDATA%\Ridgeline\saves`, `~/Library/Application
/// Support/Ridgeline/saves`, `$XDG_DATA_HOME/ridgeline/saves` or
/// `~/.local/share/ridgeline/saves`).
pub fn dir() -> PathBuf {
    if let Ok(d) = std::env::var("RIDGELINE_SAVES") {
        return PathBuf::from(d);
    }
    let home = || {
        std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
    };
    if cfg!(windows) {
        std::env::var("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| home())
            .join("Ridgeline")
            .join("saves")
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support/Ridgeline/saves")
    } else {
        std::env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| home().join(".local/share"))
            .join("ridgeline")
            .join("saves")
    }
}

/// One save on disk, described for a list.
#[derive(Clone, Debug)]
pub struct SaveInfo {
    pub path: PathBuf,
    /// "Campaign, day 3" or "Battle, 1 h 20 min in".
    pub title: String,
    /// The island, the doctrines and the orders given.
    pub detail: String,
    pub modified: SystemTime,
    /// A campaign (the camera starts higher over one).
    pub campaign: bool,
    /// Why this build can't resume it (played on another sim), if so.
    pub refusal: Option<String>,
}

/// What a save is, in words.
pub fn describe(save: &Save) -> (String, String) {
    let secs = save.tick / rl_sim::TICKS_PER_SEC as u64;
    let title = match save.scenario.as_str() {
        "campaign" => format!("Campaign, day {}", secs / 86_400 + 1),
        name => {
            let what = match name {
                "battle" => "Battle on the ridge",
                "meeting" => "Meeting on the road",
                other => other,
            };
            format!("{what}, {} h {:02} min in", secs / 3600, secs / 60 % 60)
        }
    };
    let mut detail = format!(
        "island {} · {} km",
        save.world_seed,
        save.world_size_m / 1000
    );
    if save.scenario == "campaign"
        && let (Some(a), Some(b)) = (save.args.first(), save.args.get(1))
    {
        detail += &format!(" · {a} against {b}");
    }
    if let Some(w) = save.args.iter().find_map(|a| a.strip_prefix("weather=")) {
        detail += &format!(" · {w}");
    }
    detail += &format!(" · {} orders", save.log.len());
    (title, detail)
}

fn read(path: &Path) -> Option<SaveInfo> {
    let text = std::fs::read_to_string(path).ok()?;
    let save = Save::from_text(&text).ok()?;
    // Only what the game can rebuild.
    if !matches!(save.scenario.as_str(), "campaign" | "battle" | "meeting") {
        return None;
    }
    let (title, detail) = describe(&save);
    let modified = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    Some(SaveInfo {
        path: path.to_path_buf(),
        title,
        detail,
        modified,
        campaign: save.scenario == "campaign",
        refusal: save.refusal(),
    })
}

/// Every readable save in the folder, and the F5 quick save in the working
/// folder, newest first.
pub fn list() -> Vec<SaveInfo> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "save")
                && let Some(i) = read(&p)
            {
                out.push(i);
            }
        }
    }
    if let Some(i) = read(Path::new("ridgeline.save")) {
        out.push(SaveInfo {
            title: format!("{} (quick save, F5)", i.title),
            ..i
        });
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.modified));
    out
}

/// A fresh file name in the saves folder: `campaign-day-3-0812.save`.
pub fn new_path(save: &Save) -> PathBuf {
    let secs = save.tick / rl_sim::TICKS_PER_SEC as u64;
    let stem = match save.scenario.as_str() {
        "campaign" => format!("campaign-day-{}", secs / 86_400 + 1),
        s => s.to_string(),
    };
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let d = dir();
    let mut path = d.join(format!("{stem}-{}.save", stamp(now)));
    let mut k = 2;
    while path.exists() {
        path = d.join(format!("{stem}-{}-{k}.save", stamp(now)));
        k += 1;
    }
    path
}

/// "20261209-0812" (UTC) from Unix seconds.
pub fn stamp(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let (y, m, d) = civil(days);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}",
        unix / 3600 % 24,
        unix / 60 % 60
    )
}

/// "9 Dec, 08:12" for a list.
pub fn when(t: SystemTime) -> String {
    let unix = t
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (_, m, d) = civil((unix / 86_400) as i64);
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ][(m - 1) as usize];
    format!("{d} {month}, {:02}:{:02}", unix / 3600 % 24, unix / 60 % 60)
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// The regiment-names file beside a save.
pub fn names_path(save: &Path) -> PathBuf {
    let mut s = save.as_os_str().to_owned();
    s.push(".names");
    PathBuf::from(s)
}

pub fn write_names(save: &Path, names: &[(u32, String)]) -> std::io::Result<()> {
    let p = names_path(save);
    if names.is_empty() {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    let mut text = String::new();
    for (id, n) in names {
        text += &format!("{id}\t{}\n", n.replace(['\t', '\n'], " "));
    }
    std::fs::write(p, text)
}

pub fn read_names(save: &Path) -> Vec<(u32, String)> {
    let Ok(text) = std::fs::read_to_string(names_path(save)) else {
        return vec![];
    };
    text.lines()
        .filter_map(|l| {
            let (id, n) = l.split_once('\t')?;
            Some((id.parse().ok()?, n.to_string()))
        })
        .collect()
}

/// Start the game again with these arguments and leave this process: the
/// way back to the menu, or into a saved game, from a battle.
pub fn relaunch(args: &[String]) -> ! {
    let args: Vec<String> = args.to_vec();
    // The running file, or failing that (it was replaced while running),
    // the path the game was started by.
    let mut tried = vec![];
    if let Ok(exe) = std::env::current_exe() {
        tried.push(exe);
    }
    if let Some(a0) = std::env::args().next() {
        tried.push(PathBuf::from(a0));
    }
    let started = tried
        .iter()
        .any(|exe| std::process::Command::new(exe).args(&args).spawn().is_ok());
    if !started {
        eprintln!("could not restart the game from {tried:?}");
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_names() {
        assert_eq!(stamp(0), "19700101-0000");
        assert_eq!(stamp(1_796_812_320), "20261209-1032");
        let dir = std::env::temp_dir().join(format!("rl-saves-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let save = dir.join("a.save");
        write_names(
            &save,
            &[(3, "The Old Guard".into()), (7, "Tab\there".into())],
        )
        .unwrap();
        assert_eq!(
            read_names(&save),
            vec![
                (3, "The Old Guard".to_string()),
                (7, "Tab here".to_string())
            ]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_save_reads_as_words() {
        let save = Save {
            sim: rl_sim::save::SIM_VERSION,
            scenario: "campaign".into(),
            args: vec![
                "fire".into(),
                "guns".into(),
                "2".into(),
                "play".into(),
                "weather=rain".into(),
            ],
            world_seed: 42,
            world_size_m: 12_288,
            tick: 2 * 86_400 * rl_sim::TICKS_PER_SEC as u64 + 5,
            hash: 0,
            log: vec![],
        };
        let (title, detail) = describe(&save);
        assert_eq!(title, "Campaign, day 3");
        assert_eq!(
            detail,
            "island 42 · 12 km · fire against guns · rain · 0 orders"
        );
    }
}

/// The arguments that open a save: the camera starts high over a campaign.
pub fn load_args(save: &SaveInfo) -> Vec<String> {
    let mut a = vec![
        "--load".to_string(),
        save.path.to_string_lossy().into_owned(),
    ];
    if save.campaign {
        a.extend(["--cam-dist".to_string(), "1800".to_string()]);
    }
    a
}
