//! Lore: every explanation in the game, written once.
//!
//! Tooltips, the overlay legends and the handbook all read these entries,
//! so a mechanic is described in one place. Each entry has a short key
//! (`"square"`, `"supply"`, ...), a title, a one-line tip, how it works in
//! the game, and a short note on the period for players new to it. Where
//! the rules give a number (musket range, supply range, sight), [`live`]
//! adds it from the sim, so the text never drifts from what happens.

use rl_sim::{Side, Sim, campaign, command, dispatch, logistics};

/// One entry. `game` and `period` are paragraphs; `tip` is one line.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub key: &'static str,
    pub chapter: Chapter,
    pub title: &'static str,
    pub tip: &'static str,
    pub game: &'static str,
    pub period: &'static str,
}

/// The handbook's chapters, in the order they are bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chapter {
    Arms,
    Formations,
    Orders,
    Command,
    Fire,
    Campaign,
    Country,
    Overlays,
}

impl Chapter {
    pub const ALL: [Chapter; 8] =
        [Chapter::Arms, Chapter::Formations, Chapter::Orders, Chapter::Command, Chapter::Fire, Chapter::Campaign, Chapter::Country, Chapter::Overlays];

    pub fn title(self) -> &'static str {
        match self {
            Chapter::Arms => "Of the Three Arms",
            Chapter::Formations => "Of Formations",
            Chapter::Orders => "Of Orders",
            Chapter::Command => "Of Command and Couriers",
            Chapter::Fire => "Of Fire and Spirit",
            Chapter::Campaign => "Of the Campaign",
            Chapter::Country => "Of the Country and the Weather",
            Chapter::Overlays => "Of the Staff's Maps",
        }
    }
}

/// The entry for `key`, if there is one.
/// The article for a unit as it stands: a rout, else the foot by its
/// formation, the horse and the guns by their arm.
pub fn unit_key(b: &rl_sim::Battalion) -> &'static str {
    match (b.morale, b.kind) {
        (rl_sim::Morale::Routing, _) => "rout",
        (_, rl_sim::Arm::Infantry) => b.formation.name(),
        (_, rl_sim::Arm::Cavalry) => "horse",
        (_, rl_sim::Arm::Artillery) => "guns",
    }
}

pub fn entry(key: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.key == key)
}

/// The entries of a chapter, in order.
pub fn chapter(c: Chapter) -> impl Iterator<Item = &'static Entry> {
    ENTRIES.iter().filter(move |e| e.chapter == c)
}

/// Numbers for an entry, read from the rules and state of this game (the
/// player's side). None when the entry has no number to give.
pub fn live(key: &str, sim: &Sim, side: Side) -> Option<String> {
    let r = sim.rules(side);
    let vis = sim.weather.visibility().to_num::<f32>();
    let f = |x: rl_core::Fx| x.to_num::<f32>();
    Some(match key {
        "musket" => format!(
            "Our muskets reach {:.0} m. A man reloads in about {:.0} s; {}% of shots misfire, more in the wet.",
            f(r.musket_range),
            f(r.reload_s),
            r.misfire_pct
        ),
        "roundshot" => format!("Round shot reaches {} m.", rl_sim::artillery::ROUND_SHOT_RANGE),
        "canister" => format!("Canister reaches {} m.", rl_sim::artillery::CANISTER_RANGE),
        "line" => format!("Marches at {:.2} m/s. Line to column takes {} s.", f(r.pace_line), r.change_line_column_s),
        "column" => format!("Marches at {:.2} m/s. Column to line takes {} s.", f(r.pace_column), r.change_line_column_s),
        "square" => format!(
            "Moves at {:.2} m/s. Forming square takes {} s; breaking it, {} s.",
            f(r.pace_square),
            r.change_to_square_s,
            r.change_from_square_s
        ),
        "courier" | "command" => format!(
            "Our couriers ride at {:.1} m/s: about {:.0} s for every kilometre from headquarters. Units within {} m of the general hear him at once.",
            f(r.courier_speed),
            1000.0 / f(r.courier_speed).max(0.1),
            command::EARSHOT_M
        ),
        "sight" => format!(
            "Today a watcher sees formed bodies about {:.0} m off by day ({:.0}% of a clear day's {} m), {:.0} m at night.",
            command::SIGHT_M as f32 * vis,
            vis * 100.0,
            command::SIGHT_M,
            250.0 * vis
        ),
        "supply" => format!(
            "Our depots feed men within {:.1} km, any town we hold within {:.1} km, and a baggage train within {:.1} km.",
            r.supply_range_m as f32 / 1000.0,
            campaign::TOWN_FEED_M as f32 / 1000.0,
            logistics::TRAIN_FEED_M as f32 / 1000.0
        ),
        "depot" => format!("A depot feeds every unit of ours within {:.1} km.", r.supply_range_m as f32 / 1000.0),
        "train" => format!("A train feeds units within {:.1} km of it.", logistics::TRAIN_FEED_M as f32 / 1000.0),
        "hold" | "town" => format!("A town changes hands when a side's formed troops stand within {} m of it and the other's do not.", campaign::HOLD_M),
        "works" => format!("Works can be laid out within {:.1} km of our troops.", rl_sim::WORK_REACH_M as f32 / 1000.0),
        "dispatch" => format!("Within {} m of headquarters an aide carries an order over in person.", dispatch::IN_PERSON_M),
        _ => return None,
    })
}

macro_rules! e {
    ($key:literal, $ch:ident, $title:literal, $tip:literal, $game:literal, $period:literal) => {
        Entry { key: $key, chapter: Chapter::$ch, title: $title, tip: $tip, game: $game, period: $period }
    };
}

pub static ENTRIES: &[Entry] = &[
    // Of the Three Arms
    e!(
        "foot",
        Arms,
        "The Foot",
        "Infantry: the bulk of the army. It holds ground and takes it.",
        "Battalions of several hundred men, each man a musket. Foot can form line, column or square, dig works, and hold a town. It is slow, but nothing else can stand all day under fire.",
        "In 1805 three men in four on a battlefield were foot soldiers. A battalion was the unit a colonel could command with his voice and his drums."
    ),
    e!(
        "horse",
        Arms,
        "The Horse",
        "Cavalry: fast, frightening, and spent quickly.",
        "Horse moves far faster than foot and can charge. A charge into the flank or rear of foot, or into foot caught in line, can break it; a charge into a square almost never does. Horses tire and a broken charge takes time to re-form.",
        "Cavalry scouted, screened the army's march, and waited for the moment a shaken enemy could be ridden down. Squadrons were expensive and slow to replace."
    ),
    e!(
        "guns",
        Arms,
        "The Guns",
        "Artillery: kills at a range nothing else can answer.",
        "A battery fires round shot at long range and canister close in. Guns are slow to move and helpless if horse reaches them, so they need foot or horse beside them. Each gun carries a limited number of rounds.",
        "Napoleon was a gunner and massed his batteries to tear a hole in the enemy line before the infantry went in. A field gun was pulled by six or eight horses."
    ),
    // Of Formations
    e!(
        "line",
        Formations,
        "Line",
        "Every musket can bear: the most fire, the least depth.",
        "Men stand three deep across a wide front, so nearly all of them can fire. Line is slow to move and vulnerable to horse on its flanks.",
        "The British in particular trusted the two- or three-deep line, and its volleys broke many French columns in Spain."
    ),
    e!(
        "column",
        Formations,
        "Column",
        "Quick on the march and heavy in the assault, but few can fire.",
        "A narrow, deep block. It marches faster and keeps order over rough ground, and its weight helps in a charge with the bayonet. Only the front ranks can fire, and round shot ploughs through its depth.",
        "French columns of attack, screened by skirmishers, carried the armies of the Revolution across Europe."
    ),
    e!(
        "square",
        Formations,
        "Square",
        "Proof against horse; a fine target for guns.",
        "The battalion faces outward on four sides, bayonets levelled. Horse almost never breaks a steady square. But it barely moves, its fire is spread four ways, and guns or foot firing into it do terrible damage.",
        "At Waterloo British squares stood all afternoon against repeated French cavalry charges, losing more to the guns between charges than to the horsemen."
    ),
    // Of Orders
    e!(
        "march",
        Orders,
        "March",
        "Right-click the ground: the selection marches there.",
        "The order goes by courier unless the unit is in earshot of the general (in the easier command modes, chosen in Settings, hold Shift for the general's eye: orders arrive at once). Units march in the formation they are in.",
        "An order could take a quarter of an hour to reach a battalion across the field, and the situation had often changed when it arrived."
    ),
    e!(
        "attack",
        Orders,
        "Attack",
        "The general attacks the point you click.",
        "You give the general an intent rather than each unit an order. He sends his battalions forward, forms them for the assault and commits reserves as he sees fit.",
        "Commanders-in-chief rarely handled battalions. They told a corps or division commander what to achieve, and trusted him with how."
    ),
    e!(
        "general",
        Orders,
        "The General",
        "Your general rides where you send him (Z) and back to his men (X).",
        "Men within 300 m of their general take fire better and rally sooner, even running men with the enemy close. Within 250 m of the enemy he can be hit: wounded, his staff works at half pace; fallen, slower still, and his presence is gone.",
        "Ney had five horses shot under him at Waterloo; Lannes fell at Aspern. A marshal's place was where the men could see him, and it cost them."
    ),
    e!(
        "holdline",
        Orders,
        "Hold and Dig",
        "The general holds a line at the point you click and digs in.",
        "The general forms a line facing the enemy at the point and sets idle men to dig trenches where doctrine allows.",
        "Field works were common in sieges and long stands: a ditch and parapet halved the losses of the men behind them."
    ),
    e!(
        "charge",
        Orders,
        "Charge",
        "Horse works round to the target's weakest side and charges home.",
        "Pick an enemy unit. The horse rides to its flank or rear if it can, then charges. Foot in square shrugs it off; foot in line or shaken foot may break.",
        "Timing was all: a charge at a battalion already wavering under fire could sweep it away, a charge at fresh troops only wasted horses."
    ),
    e!(
        "gunsmove",
        Orders,
        "Guns Forward",
        "The guns limber up, move to the point and unlimber there.",
        "Guns cannot fire while they move. Put them where they can see their targets, and with friends nearby.",
        "Bold batteries galloped forward to canister range to blast the enemy line before an assault. It was costly and decisive."
    ),
    e!(
        "road",
        Orders,
        "March by Road",
        "March along the roads and deploy in line at the point.",
        "Units far from the enemy march in column on the road, far faster than across country, and deploy at the end. Columns on one road can jam; the army reroutes round long jams.",
        "Armies lived and moved on roads. A corps of 25,000 men on one road stretched for many miles."
    ),
    e!(
        "halt",
        Orders,
        "Halt",
        "Stop where they stand.",
        "Halted men re-dress their ranks and recover order.",
        "A halt let sergeants close the files and officers count the missing."
    ),
    e!(
        "works",
        Orders,
        "Field Works",
        "Lay out trenches, abatis, batteries or redoubts; the nearest men dig.",
        "A work begins as a blueprint and gives cover as it is built: a half-built redoubt gives half cover. The works your doctrines allow are offered.",
        "Engineers laid out works with stakes and tape; the infantry dug them. A redoubt took hundreds of men a day."
    ),
    e!(
        "all",
        Orders,
        "The Whole Army",
        "Select every unit at once.",
        "With nothing selected, formation orders go to all the foot, charges to all the horse, and guns orders to every battery.",
        "Few generals could direct a whole army at once; they relied on their corps commanders."
    ),
    // Of Command
    e!(
        "command",
        Command,
        "Headquarters",
        "Orders start from the general and ride out at a horse's pace.",
        "Every order leaves headquarters. Units near the general hear it at once; the rest wait for a courier. The further the unit, the staler the order when it arrives.",
        "Staff officers and aides-de-camp rode the field all day with written orders. Many were killed or captured, and their orders with them."
    ),
    e!(
        "courier",
        Command,
        "Couriers",
        "A rider carrying orders. He can be delayed, or taken.",
        "A courier rides from headquarters to the unit. If he passes near the enemy he may be taken and the order lost.",
        "Orders were written in duplicate and sent by two riders when they mattered."
    ),
    e!(
        "belief",
        Command,
        "Reports of the Enemy",
        "What headquarters believes, not what is there.",
        "Units report the enemy they can see, and the report rides back to headquarters. Red markers show where the enemy was when last reported; a report grows stale with time.",
        "Generals fought on reports hours old. Napoleon at Waterloo did not know the Prussians were coming until he saw them."
    ),
    // Of Fire and Spirit
    e!(
        "musket",
        Fire,
        "The Musket",
        "Smoothbore and inaccurate: deadly only in volleys, and close.",
        "Men fire at enemies in range and in front of them. Most balls miss, more so in smoke and rain. Every volley leaves smoke that hides both sides.",
        "The smoothbore flintlock could hit a man-sized target at 50 m. At 200 m only massed volleys did real harm."
    ),
    e!(
        "roundshot",
        Fire,
        "Round Shot",
        "Solid iron balls that bounce through ranks at long range.",
        "Guns fire round shot at distant targets. Deep formations (columns, squares) suffer most. In deep mud the shot buries itself instead of bouncing.",
        "A six- or eight-pound ball could kill a whole file of men from front to back."
    ),
    e!(
        "canister",
        Fire,
        "Canister",
        "A tin of musket balls: a giant shotgun at close range.",
        "Close in, guns switch to canister. Nothing stands long in front of it.",
        "Canister made attacking a formed battery head-on almost suicidal."
    ),
    e!(
        "smoke",
        Fire,
        "Powder Smoke",
        "Every shot makes smoke. It drifts with the wind and hides men.",
        "Smoke lowers accuracy and blocks sight. On a still day a firefight can blind both sides.",
        "Black powder made such thick smoke that battles were often fought half blind."
    ),
    e!(
        "cohesion",
        Fire,
        "Order in the Ranks",
        "How well the ranks are dressed: drives accuracy and steadiness.",
        "Marching, fire and casualties disorder the ranks. Halted men re-dress. A disordered unit fires worse and breaks more easily in a charge.",
        "Sergeants with halberds or pikes stood behind the ranks to close the files as men fell."
    ),
    e!(
        "resolve",
        Fire,
        "Resolve",
        "Willingness to stay. When it runs out, men run.",
        "Fire, losses, flanking and fear of horse wear resolve down. A unit goes from steady to shaken, wavering, and finally routing. Rest and a calm hour restore it.",
        "Most battles were decided by morale, not killing: one side decided it had had enough."
    ),
    e!(
        "quality",
        Fire,
        "Quality",
        "Experience and spirit: veterans take stress better than recruits.",
        "Quality divides the stress a unit takes. Raw regiments start low; camp drill raises it to a line regiment's standard, and only battle makes veterans.",
        "Napoleon's Guard was made of veterans of many campaigns and was held back for the decisive moment."
    ),
    e!(
        "rout",
        Fire,
        "Rout",
        "The unit has broken and is running. It will not obey.",
        "Routing men flee away from the enemy. Given time and distance some rally; pursuing horse can cut them down.",
        "Most of the killing in a battle often came after one side broke."
    ),
    // Of the Campaign
    e!(
        "supply",
        Campaign,
        "Supply",
        "Men must eat. Out of supply they eat their packs, then starve and straggle.",
        "Units near a depot town, any town we hold, or their corps' baggage train are fed. Out of supply they eat the bread in their packs, then forage what the country gives, then go hungry and fall out.",
        "Armies of the period lived partly off the land. Russia in 1812 showed what happens when the land gives nothing."
    ),
    e!(
        "depot",
        Campaign,
        "Depot",
        "A magazine of bread and powder: feeds units far around it.",
        "Built in a town we hold, a depot feeds units over a much wider reach than the town alone.",
        "Magazines along the line of march let armies move fast without stripping the country."
    ),
    e!(
        "forage",
        Campaign,
        "Forage",
        "What the country gives: farms and pasture feed men, heath and snow do not.",
        "Out of supply, men take what they find. Fields, orchards and pastures give most; snow buries it all.",
        "Foraging parties stripped the country bare, and the peasants rarely forgave it."
    ),
    e!(
        "train",
        Campaign,
        "Baggage Train",
        "The corps' wagons: bread, cartridges and shoes on the move.",
        "A corps' train follows it and feeds units near it like a depot. Trains are slow and can be taken by the enemy.",
        "Wagons, carts and camp followers could outnumber the fighting men on the road."
    ),
    e!(
        "forced",
        Campaign,
        "Forced Marches",
        "Half as fast again on the road, at a price in stragglers.",
        "A regiment on a forced march goes half as fast again, but two in a hundred fall out each hour and the rest arrive tired.",
        "\"The Emperor makes war with our legs\", said his soldiers: Ulm in 1805 was won by marching before a shot was fired."
    ),
    e!(
        "coats",
        Campaign,
        "Coats and Facings",
        "The colour of a regiment's coat.",
        "A coat's colour changes how far off the regiment is seen and how quickly it rallies: bright coats are seen sooner, but men take heart under their own colours.",
        "French blue, British red and Austrian white were badges of the nation; dyes ran short in long wars, and coats faded to every shade of brown."
    ),
    e!(
        "town",
        Campaign,
        "Towns",
        "Towns give men, money and supply to whoever holds them.",
        "A town is held by the side whose formed troops stand near it. It feeds our units nearby, pays into the purse, and can raise regiments and build.",
        "Fortified towns controlled roads and river crossings; a campaign was often a contest for them."
    ),
    e!(
        "hold",
        Campaign,
        "Holding Ground",
        "Who holds which towns, and where the armies meet.",
        "Formed troops near a town take it from the other side. A town under siege still holds until its garrison is gone.",
        "Control of the country meant control of its roads, bread and recruits."
    ),
    e!(
        "siege",
        Campaign,
        "Siege",
        "A town ringed by the enemy, its garrison wasting.",
        "Enemy troops around a town besiege it; its garrison shrinks each hour until it falls.",
        "Vauban's methods of siege made the fall of a fortress a matter of weeks and engineering."
    ),
    e!(
        "raise",
        Campaign,
        "Raising Regiments",
        "Spend recruits and coin at a town to raise foot, horse or guns.",
        "New regiments are raw. Drill them in camp, fed and far from the enemy, before they meet veterans.",
        "Conscription gave France vast armies; training them was another matter."
    ),
    e!(
        "doctrine",
        Campaign,
        "Doctrine and Drill",
        "How the army fights: schools of fire, shock, guns, light troops and horse.",
        "Doctrine points earned on campaign buy drills that change the army's rules: faster reloading, steadier squares, heavier guns, new works.",
        "Each army had its own drill book and habits, changed slowly by hard lessons."
    ),
    e!(
        "purse",
        Campaign,
        "The Purse",
        "Coin from the towns we hold.",
        "Towns pay into the purse each day. It pays for raising regiments and building.",
        "War was paid for with taxes, loans and the plunder of conquered states."
    ),
    // Of the Country and the Weather
    e!(
        "going",
        Country,
        "Going",
        "How fast men can move over the ground.",
        "Roads are fastest. Fields and grass are fair, woods and marsh slow, water impassable except at bridges and fords. Mud and snow slow everything.",
        "Staff officers read maps for roads, bridges and fords before anything else."
    ),
    e!(
        "cover",
        Country,
        "Cover",
        "Woods, towns and works shelter men from fire.",
        "Men in cover take fewer hits. Field works give the most, and they are built where you choose.",
        "Farm buildings like Hougoumont at Waterloo became fortresses held all day."
    ),
    e!(
        "sight",
        Country,
        "Sight",
        "What our men and officers can see: shortened by night, weather, smoke and hills.",
        "A unit sees formed bodies out to a few kilometres in daylight. Hills and woods block the view, smoke hides men, and rain, snow and fog shorten it. What is seen is reported back to headquarters.",
        "Generals climbed church towers and hills with telescopes. Beyond them, it was guesswork and reports."
    ),
    e!(
        "weather",
        Country,
        "Weather",
        "Rain wets powder, fog blinds, snow and mud slow the march.",
        "Wet weather raises misfires and shortens sight. Mud slows men and buries round shot. Snow covers forage.",
        "Rain before Waterloo delayed the battle's start until the ground dried enough for the guns."
    ),
    e!(
        "night",
        Country,
        "Night",
        "In the dark men see a few hundred metres at best.",
        "Sight falls to about 250 m at night. Battles usually end at dusk.",
        "Night attacks were rare, confused and feared."
    ),
    // Of the Staff's Maps (the overlays)
    e!(
        "ov_supply",
        Overlays,
        "Supply Map",
        "Where our men are fed: green fed, straw foraging, red hungry.",
        "Green: within reach of a depot, a held town or a baggage train. Straw: out of supply, but the country gives some food (darker is richer). Red: nothing to eat. Units out of supply are ringed in red.",
        "Quartermasters kept maps of magazines and of the country already eaten bare."
    ),
    e!(
        "ov_ground",
        Overlays,
        "Ground Map",
        "How fast men move, and where they find cover.",
        "Gold: quick going (roads and bridges). Clear: ordinary fields and grass. Brown, darker for worse: slow going (woods, marsh, rock, deep mud). Blue: water, impassable but at bridges and fords. Green hatching: cover from fire (woods, towns, walls).",
        "Military surveyors drew roads, fords and woods before they drew anything else."
    ),
    e!(
        "ov_sight",
        Overlays,
        "Sight Map",
        "What we can see now; the rest is dimmed. Red marks: the enemy as last reported.",
        "Clear: seen by at least one of our units or officers. Dimmed: hidden by distance, hills, night or weather. Red marks are reports, fading as they age.",
        "The 'fog of war' was quite literal on a smoky, misty field."
    ),
    e!(
        "ov_fire",
        Overlays,
        "Fire Map",
        "Where muskets and guns reach: blue ours, red the enemy's as reported.",
        "Deep colour: musket reach in front of each battalion, and canister around the guns. Pale colour: where only round shot reaches. Blue is ours, red the enemy as reported; where they overlap is the killing ground.",
        "Officers judged ranges by eye; a good one knew to the pace where his guns could reach."
    ),
    e!(
        "ov_hold",
        Overlays,
        "Holding Map",
        "Who holds the ground: towns and the front where the armies meet.",
        "Each town's ground is washed in its holder's colour. Across the field, blue where our strength is greater, red where the enemy's (as reported) is. The line between is the front.",
        "Campaign maps were coloured by hand with pins and washes as reports came in."
    ),
    e!(
        "ov_command",
        Overlays,
        "Command Map",
        "How long an order takes to arrive, by courier from headquarters.",
        "Rings around headquarters mark each minute of a courier's ride, and the wash darkens as orders grow staler. Within the general's earshot orders are heard at once. Lines show couriers riding now, to the unit they seek.",
        "Wellington rode his line all day to be within earshot of where it mattered."
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_unique_and_every_chapter_has_entries() {
        for (i, a) in ENTRIES.iter().enumerate() {
            assert!(!ENTRIES[i + 1..].iter().any(|b| b.key == a.key), "duplicate key {}", a.key);
            assert!(!a.tip.is_empty() && !a.game.is_empty() && !a.period.is_empty(), "{} is incomplete", a.key);
        }
        for c in Chapter::ALL {
            assert!(chapter(c).count() > 0, "{c:?} is empty");
        }
    }
}
