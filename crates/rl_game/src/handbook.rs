//! The handbook: what a newcomer to the period needs to read the game, as
//! data. One source for the book on the screen (`hud::book`), the tooltips
//! (a HUD element tagged [`Lore`] adds its entry's [`Entry::tip`]) and any
//! overlay that wants to explain itself.
//!
//! Each entry has three voices: a one-line `tip` for hover text, `game` (how
//! it works in Ridgeline, in plain words) and `period` (what it was in the
//! wars of 1792 to 1815). Entries are keyed by a short id; [`entry`] finds
//! one, [`CHAPTERS`] orders them into the book.
//!
//! Keep `game` true to the sim: when a mechanic changes, change its entry.

use bevy::prelude::*;

/// A HUD element (or a part of one) that the handbook explains: its tooltip
/// adds the entry's tip, and F1 over it opens the book at that entry.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lore(pub &'static str);

/// What the pointer is over that the handbook explains, this frame (set by
/// the tooltip, read when F1 opens the book).
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct HoveredLore(pub Option<&'static str>);

pub struct Entry {
    pub key: &'static str,
    pub title: &'static str,
    /// One line for a tooltip.
    pub tip: &'static str,
    /// How it works in the game.
    pub game: &'static str,
    /// What it was in the period.
    pub period: &'static str,
    /// Related entries, by key.
    pub see: &'static [&'static str],
}

pub struct Chapter {
    pub numeral: &'static str,
    pub title: &'static str,
    /// Entries in reading order, by key.
    pub entries: &'static [&'static str],
}

/// The entry with this key.
pub fn entry(key: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.key == key)
}

/// The tooltip line for this key ("" when there is none).
pub fn tip(key: &str) -> &'static str {
    entry(key).map_or("", |e| e.tip)
}

/// The chapter an entry is in.
pub fn chapter_of(key: &str) -> Option<&'static Chapter> {
    CHAPTERS.iter().find(|c| c.entries.contains(&key))
}

/// The handbook entry for a formation, by the sim's name for it.
pub fn formation_key(f: rl_sim::Formation) -> &'static str {
    match f {
        rl_sim::Formation::Line => "line",
        rl_sim::Formation::Column => "column",
        rl_sim::Formation::Square => "square",
    }
}

pub fn arm_key(a: rl_sim::Arm) -> &'static str {
    match a {
        rl_sim::Arm::Infantry => "foot",
        rl_sim::Arm::Cavalry => "horse",
        rl_sim::Arm::Artillery => "guns",
    }
}

/// The keys and the mouse, for the last chapter.
pub const KEYS: &[(&str, &str)] = &[
    ("Left click", "select a unit (Shift adds, Tab all)"),
    ("Right click", "march the selection there"),
    ("1  2  3", "line, column, square"),
    ("H", "halt"),
    ("J / L", "the general attacks / holds and digs in, at the cursor"),
    ("K / G", "horse charge / guns move up, at the cursor"),
    ("M", "march by road and deploy at the cursor"),
    ("B", "lay out field works (B again for the next)"),
    ("Shift", "orders arrive at once (the general's eye)"),
    ("Space  + -", "pause, faster, slower"),
    ("WASD  Q E  R F", "pan, turn, tilt; the wheel zooms"),
    ("T", "tilt-shift focus on or off"),
    ("Y", "doctrine and drill"),
    ("P", "campaign: works at the town nearest the cursor"),
    ("U  I  O", "campaign: raise foot, horse, guns"),
    ("C  N", "campaign: the map; the army (raise, rename)"),
    ("F5", "campaign: quick save"),
    ("Esc", "book of orders: save, load, leave"),
    ("F1", "this handbook; over anything marked, its page"),
];

pub const CHAPTERS: &[Chapter] = &[
    Chapter { numeral: "I", title: "Of the Age and its Armies", entries: &["age", "armies", "ranks"] },
    Chapter { numeral: "II", title: "Of the Three Arms", entries: &["foot", "horse", "guns", "elites"] },
    Chapter { numeral: "III", title: "Of Formations", entries: &["line", "column", "square", "road"] },
    Chapter { numeral: "IV", title: "Of Fire and Shock", entries: &["musketry", "artillery_fire", "smoke", "shock", "cartridges"] },
    Chapter { numeral: "V", title: "Of the Spirit of Troops", entries: &["morale", "order", "resolve", "quality", "will", "night"] },
    Chapter { numeral: "VI", title: "Of Command", entries: &["couriers", "general_eye", "officers", "marshal", "reports", "coats"] },
    Chapter { numeral: "VII", title: "Of the Ground and the Sky", entries: &["going", "cover", "weather", "works", "forts"] },
    Chapter {
        numeral: "VIII",
        title: "Of the Campaign",
        entries: &["towns", "sieges", "supply", "train", "bread_shoes", "forced_march", "raising", "drill", "doctrine", "time"],
    },
    Chapter { numeral: "IX", title: "Of Orders and Keys", entries: &["keys"] },
];

pub const ENTRIES: &[Entry] = &[
    // I
    Entry {
        key: "age",
        title: "The Age of the Musket",
        tip: "1792 to 1815: mass armies of conscripts, fighting by drill, smoke and nerve.",
        game: "You command a French corps on an island, from one battalion to the whole army. Every soldier is simulated: each man loads, fires and runs on his own, and the battle is decided by how the men hold, not by hit points. Orders take time to arrive, the smoke hides the field, and night ends the day's fighting.",
        period: "The wars of the French Revolution and of Napoleon set all Europe under arms. France raised armies of citizens by the levée en masse and conscription, and organised them into self-contained corps that could march apart and fight together. Battles were won less by killing than by breaking the enemy's will to stand: a regiment that ran was beaten however few it had lost.",
        see: &["armies", "will", "ranks"],
    },
    Entry {
        key: "armies",
        title: "The Two Armies",
        tip: "Blue is ours, the French; red is the Allied army. Each has its own nation, coats and school of war.",
        game: "The French are yours; the Allied army is commanded by the computer's marshal, who sees only what his men report. Each world gives each side a nation with its own name, coats and a school of war it leans to. On the panels and the maps, blue is always French and red always Allied, whatever colour the coats are.",
        period: "Against France stood shifting coalitions of Austria, Prussia, Russia, Britain, Spain and the German states, each with its own drill, dress and habits. A French officer of 1809 might face white-coated Austrians one year and red-coated British the next, and had to learn each enemy's way of fighting.",
        see: &["coats", "marshal", "doctrine"],
    },
    Entry {
        key: "ranks",
        title: "Of Battalions, Brigades and Corps",
        tip: "The battalion (some 600 to 800 men) is the piece you move; regiments of horse and batteries of guns beside it.",
        game: "The unit you select and order is a battalion of foot, a regiment of horse or a battery of guns. Officers command groups of them and turn the general's intent into orders. On campaign an army is one or more corps, each with its own commander and baggage train.",
        period: "A battalion of six to nine companies, perhaps 600 to 840 men at full strength, was the tactical unit of foot. Two or three battalions made a regiment, two regiments a brigade, two brigades a division, and two to four divisions with horse and guns a corps of 20,000 to 30,000: a small army able to fight alone for a day until the others came up.",
        see: &["foot", "officers", "train"],
    },
    // II
    Entry {
        key: "foot",
        title: "The Foot",
        tip: "Infantry: the queen of battle. It holds ground, gives fire and takes it, and is the measure of an army's will.",
        game: "Foot fight in line, column or square and fire their muskets by the man. They are slow, but nothing else can take and hold ground. An army is counted broken when half its foot are running, so the foot decide every battle.",
        period: "Musket-armed infantry made up three quarters of any army. The smoothbore musket was accurate to perhaps a hundred paces, fired two or three times a minute and carried a bayonet for the last argument. Its strength was in numbers, drill and the courage to stand in the open under fire.",
        see: &["line", "musketry", "morale"],
    },
    Entry {
        key: "horse",
        title: "The Horse",
        tip: "Cavalry: fast and terrible against foot caught out of square, helpless against a steady one.",
        game: "Horse move quickly, ride round to a target's weakest face and charge (K). Foot in line or column that are caught by a charge may break at once; a square stands. Horse sweep up stragglers, raid towns and take couriers and baggage. They cannot hold a town alone.",
        period: "Heavy cavalry, cuirassiers and carabiniers, charged home to break formed troops; light cavalry, hussars, chasseurs and lancers, scouted, screened, raided and pursued. A charge relied on shock and terror more than the sword: horses will not ride into a hedge of bayonets that holds, but men who turn and run are cut down.",
        see: &["square", "shock", "couriers"],
    },
    Entry {
        key: "guns",
        title: "The Guns",
        tip: "Artillery: round shot at long range, canister close in. Deadly to columns and squares; must be guarded.",
        game: "A battery unlimbers where you send it (G) and fires round shot that bounces through ranks on hard ground, and canister at close range. Guns need their horse teams to move: starve the horses and the battery is stuck. Batteries lost count against the army's will.",
        period: "Napoleon, an artillery officer, massed guns to blow a hole in the enemy line before the assault. Field guns of 6, 8 or 12 pounds threw iron balls a kilometre and more; at short range, canister turned a gun into a giant shotgun. A battery without infantry or horse close by was easy prey.",
        see: &["artillery_fire", "doctrine"],
    },
    Entry {
        key: "elites",
        title: "Grenadiers and Elites",
        tip: "The flank companies, the best men of each battalion, can be drawn into a combined battalion of elites.",
        game: "Two to six battalions can each give up their flank company to form a combined grenadier battalion. It is better than the best of its parents, but each parent loses a company and some of its quality.",
        period: "Each battalion kept its tallest and steadiest men in a grenadier company and its nimblest in a light company. Commanders often pulled them out into ad hoc battalions of grenadiers for a hard assault, at the cost of weakening the line battalions they came from.",
        see: &["quality"],
    },
    // III
    Entry {
        key: "line",
        title: "The Line",
        tip: "Line (1): every musket can bear. Best for fire and against round shot; slow and fragile in the open against horse.",
        game: "In line the battalion stands two or three ranks deep across a wide front, so every man in the front ranks can fire. A round shot that strikes a line takes two men rather than a file. It marches slowly and keeps its order poorly over broken ground, and horse that catch it on the flank can roll it up.",
        period: "The line was the formation of fire. The British stood in two ranks, most Continental armies in three. A well-drilled line could deliver a volley that stopped an attacking column in its tracks, but it took skill and steadiness to manoeuvre one without it falling into disorder.",
        see: &["column", "musketry", "shock"],
    },
    Entry {
        key: "column",
        title: "The Column",
        tip: "Column (2): quick on the march and heavy in the charge, but few muskets can fire and guns plough it.",
        game: "A column of divisions is two companies wide and the rest behind. It moves faster and keeps its order better than a line, and carries weight in a bayonet charge; drums beat the pas de charge as it goes in. Only its front can fire, and a round shot passes through file after file.",
        period: "The French revolutionary armies, short of drill, attacked in columns covered by swarms of skirmishers. The column was a formation for movement and shock: it aimed to arrive, not to shoot. Against a steady line that held its fire, as the British did in Spain, it could be shot to pieces at the moment of contact.",
        see: &["line", "shock", "artillery_fire"],
    },
    Entry {
        key: "square",
        title: "The Square",
        tip: "Square (3): proof against horse on every face, but slow, few muskets per side, and a fine target for guns.",
        game: "A hollow square faces outward on four sides. Horse cannot break a steady square, so battalions form one when enemy horse is reported close. It cannot move well, and round shot and canister strike it hard: the enemy's answer to your square is his guns.",
        period: "The square was the infantry's fortress against cavalry. At Waterloo the British squares stood through charge after charge of French cuirassiers. The danger was the combination: horse forced the foot into square, then guns and infantry fire tore the packed ranks apart.",
        see: &["horse", "guns", "morale"],
    },
    Entry {
        key: "road",
        title: "On the March by Road",
        tip: "March by road (M): columns move fast on roads but strung out, and must deploy before they can fight.",
        game: "Far from the enemy a battalion on the road is a column with a head and a tail. Columns queue behind each other, jam at crossroads, and look for another road when stuck. At the end of the road they file off and form line at their places. The march order (M) takes the whole selection by road and deploys it facing the enemy.",
        period: "Armies moved on roads, and roads were few and bad. A corps of 25,000 on a single road stretched some 25 km. Napoleon's speed came from marching corps on separate roads within a day of each other, 'march divided, fight united', and concentrating on the field.",
        see: &["going", "forced_march", "train"],
    },
    // IV
    Entry {
        key: "musketry",
        title: "Musketry",
        tip: "Each man loads and fires on his own clock; most balls miss, and fire wears down order and nerve more than numbers.",
        game: "Every man in the front ranks reloads and fires along his own line of aim; balls are traced against real men. Most miss. Fire under 100 m is far deadlier than at 200 m. Rain, snow and fog add misfires, and smoke spoils aim. Fire suppresses: men under it lose order and resolve even when few fall.",
        period: "The musket of the day was a smoothbore flintlock firing a soft lead ball of about 17 mm. In battle perhaps one ball in several hundred struck a man. The first volley, carefully loaded, was the best; after that, fire became ragged 'fire at will' in thickening smoke.",
        see: &["smoke", "cartridges", "resolve"],
    },
    Entry {
        key: "artillery_fire",
        title: "Round Shot and Canister",
        tip: "Round shot bounces through the ranks on hard ground and buries in soft; canister sweeps the ground close in.",
        game: "Round shot is traced over the ground and ricochets on hard ground; in fields, swamp and deep mud it buries itself. A ball through a column kills along its whole depth, through a line only two men. Canister at close range scatters balls like a shotgun.",
        period: "Gunners aimed to make the ball strike the ground before the target and skip through it at the height of a man. Soft or ploughed ground smothered the bounce, which is why commanders sought positions behind reverse slopes and in wet fields. Canister, a tin can of musket balls, was the gunners' answer to an assault.",
        see: &["guns", "column", "going"],
    },
    Entry {
        key: "smoke",
        title: "Powder Smoke",
        tip: "Every shot adds smoke; the wind carries it. It hides units from view and spoils aim.",
        game: "Black powder makes thick white smoke. In Ridgeline it is part of the battle: every shot adds to it, the wind (shown on the top bar) carries it, it spreads and thins. Thick smoke hides units from spotters, spoils aim, and can make men fire on their friends in coats like the enemy's.",
        period: "After a few volleys a battlefield vanished in smoke, lit by flashes. Officers rode blind, aimed at sounds and shapes, and sent messengers to find out what was happening a few hundred paces away. Many accounts of the great battles say the writer saw almost nothing.",
        see: &["musketry", "reports", "coats"],
    },
    Entry {
        key: "shock",
        title: "The Charge and Shock",
        tip: "A charge is decided before contact: one side's nerve breaks. Fresh fire, order and resolve decide which.",
        game: "When foot attack with the bayonet or horse charge, the clash is decided before contact: the attacker's order and resolve against the defender's, a fresh volley and the formation. The loser breaks and runs; rarely do both stand. Attack (J) sends the general's foot in; Charge (K) sends horse.",
        period: "Bayonet fights were rare. Usually one side gave way before the other arrived: either the defenders' fire stopped the attack, or the sight of a column coming on with drums beating broke them. The art was to make the enemy believe he was beaten.",
        see: &["morale", "column", "horse"],
    },
    Entry {
        key: "cartridges",
        title: "Cartridges and Ammunition",
        tip: "A man carries some 50 rounds and a gun some 120. Out of ammunition, a unit can only use the bayonet.",
        game: "The unit card shows rounds in the pouches. Units in supply and well away from the enemy refill every hour; units out of cartridges fall back to refill, or go in with the bayonet.",
        period: "A soldier carried perhaps 50 to 60 paper cartridges, each holding powder and ball; a long firefight could empty his pouch in an hour. Ammunition wagons followed the army, and a regiment that ran dry had to be relieved.",
        see: &["musketry", "supply", "train"],
    },
    // V
    Entry {
        key: "morale",
        title: "Morale",
        tip: "Steady, shaken, wavering, routing: how far a unit's nerve has gone. Routing units run and must rally.",
        game: "A unit is steady, shaken, wavering or routing. Fire, losses, a charge, friends running nearby and being outflanked push it down; rest, officers and steady friends bring it back. A routing unit runs from the enemy and will not obey until it rallies. Bright coats help officers find their men and rally them faster.",
        period: "The decisive factor of the age. Men stood in the open to be shot at because of drill, pride, comradeship and fear of their officers. When that broke, a battalion became a mob in minutes, and could rarely be used again that day.",
        see: &["order", "resolve", "will"],
    },
    Entry {
        key: "order",
        title: "Order in the Ranks",
        tip: "Order (cohesion): how well the ranks are formed. Ragged ranks fire worse and break sooner.",
        game: "Order falls when men march over rough ground, change formation, take fire or lose men, and is shown on the field as ragged ranks. Halted, formed troops recover it. A unit with little order loses the clash of a charge.",
        period: "Drill existed to keep men in their places so that orders could be obeyed and volleys delivered. A battalion that lost its alignment was half-beaten: officers spent the quiet moments of every battle 'dressing the ranks'.",
        see: &["resolve", "shock"],
    },
    Entry {
        key: "resolve",
        title: "Resolve",
        tip: "Resolve: the unit's will to stay. It drains under fire and losses and governs its morale.",
        game: "Resolve is the unit's nerve. It drains with fire and losses, faster in raw troops, and decides its state of morale. Steady officers and inspiring ones nearby slow the drain and speed the rally.",
        period: "Contemporaries spoke of 'moral force'. Napoleon is said to have held that in war the moral is to the material as three to one.",
        see: &["morale", "officers", "quality"],
    },
    Entry {
        key: "quality",
        title: "Quality, Drill and Veterans",
        tip: "Quality: raw recruits are about 0.6, drilled troops 1.0; only battle makes veterans above that.",
        game: "Quality improves aim, reload speed, order and nerve. New regiments are raw (0.6). Fed troops resting far from the enemy drill, up to 1.0 (1.1 with camps of instruction). Only battle makes veterans beyond that, and drafts of recruits dilute a regiment's quality.",
        period: "A conscript could be taught to load and march in a few weeks, but it took a campaign to make a soldier. Veteran regiments were precious and hard to replace, and the quality of Napoleon's armies fell steadily as the old soldiers were used up.",
        see: &["drill", "raising"],
    },
    Entry {
        key: "will",
        title: "The Army's Will and the End of a Battle",
        tip: "Each army's will falls with men lost and running. An army breaks when half its foot run or its will is spent.",
        game: "Each side has a will for the battle, shown on the top bar. It falls with men lost since the first shot, men of battalions now running, and batteries lost, and climbs back as runners rally. An army is beaten when half its foot are running, when its will is spent, or at nightfall, when the weaker leaves the field.",
        period: "Battles of the age seldom ended in annihilation. A commander who judged his army could take no more withdrew, often in good order, and the winner held the field. Who held the field the next morning was how a victory was counted.",
        see: &["morale", "night"],
    },
    Entry {
        key: "night",
        title: "Nightfall",
        tip: "Fighting stops at dusk: the side with less will leaves the field.",
        game: "Dusk comes from the day of the year and the latitude. At civil dusk an undecided battle ends and the side with less will withdraws. Night also cuts how far officers can see.",
        period: "Without lights or radios, armies could not fight at night. Many battles were saved by darkness: a beaten army slipped away under cover of it. At Waterloo, Wellington is said to have wished for 'night or Blücher'.",
        see: &["will", "weather"],
    },
    // VI
    Entry {
        key: "couriers",
        title: "Couriers and Orders",
        tip: "Orders ride by courier unless the general is within earshot; they arrive late, and riders can be taken.",
        game: "An order to a unit beyond earshot of its commander is carried by a rider, slowed by the ground. It arrives later than you gave it and is carried out if it still makes sense. Riders near enemy troops, above all horse, may be taken, and the papers tell the enemy where you meant to go. The unit card shows a courier on its way.",
        period: "Orders went by aide-de-camp at the gallop, written in haste or carried by word of mouth. They could take an hour to cross a battlefield, arrive after the situation had changed, or never arrive at all. Important orders were sent by two or three riders on different routes.",
        see: &["general_eye", "officers", "reports"],
    },
    Entry {
        key: "general_eye",
        title: "The General's Eye",
        tip: "Hold Shift with an order and it arrives at once, as if the general stood beside the unit.",
        game: "Holding Shift sends an order at once, without a courier. Use it to learn the game; a closer feel for the period comes from letting your orders ride.",
        period: "The coup d'œil, the general's glance that took in the ground and the moment, was the gift every commander wanted. A general who rode forward to see for himself could give orders on the spot, at the risk of losing sight of the rest of his army.",
        see: &["couriers"],
    },
    Entry {
        key: "officers",
        title: "Officers and their Characters",
        tip: "Officers turn your intent into orders, each in his own way: bold or cautious, quick or plodding.",
        game: "Attack (J) and Hold (L) are given to the general, whose officers draw up the lines and send the battalions in. Officers have traits: bold, cautious, quick (faster staff work), plodding, steady (their battalions take less strain) or inspiring (battalions near them rally faster).",
        period: "Napoleon's marshals and generals were as different as his battles: Ney brave and rash, Davout exact and relentless, Grouchy cautious to a fault. A commander learned which subordinate to send where.",
        see: &["couriers", "marshal"],
    },
    Entry {
        key: "marshal",
        title: "The Enemy Marshal",
        tip: "The Allied marshal plans on what his men report, seeks battle when strong enough and goes for your capital.",
        game: "The computer's marshal sees only what his officers report, kept for three days. He builds, raises regiments, takes undefended towns, raids with his horse, and offers battle when he judges himself stronger. His orders ride like yours and can be taken. Taking your home town ends the campaign.",
        period: "A Marshal of the Empire commanded a corps or an army. The title was the highest honour Napoleon could give, and marshals were expected to act on their own judgement far from the Emperor's eye.",
        see: &["reports", "towns"],
    },
    Entry {
        key: "reports",
        title: "Reports and the Fog of War",
        tip: "Headquarters knows only what someone saw. Reports are late and old ones are forgotten.",
        game: "Headquarters acts on reports, which arrive late and only from what someone could see through woods, buildings, smoke, rain and dark. Contacts not seen for twenty minutes are dropped. The survey map shows the enemy where last reported.",
        period: "Clausewitz, who fought in these wars, wrote that much of what is reported in war is contradictory, more is false, and most is uncertain. Cavalry patrols, spies and prisoners were the only sources.",
        see: &["smoke", "couriers"],
    },
    Entry {
        key: "coats",
        title: "The Colour of the Coat",
        tip: "Bright coats are seen farther but rally faster; drab coats hide. Like coats may be fired on in smoke.",
        game: "How far a battalion is seen depends on the contrast between its coat and the ground behind it: rifle green in a wood is hard to see, white on green fields easy. Vivid coats rally faster because officers can find their men. In thick smoke, a coat like the enemy's may draw friendly fire. Click a coat in the army sheet to change it.",
        period: "Bright uniforms were meant to be seen: to tell friend from foe in the smoke, to impress, and to help officers rally their men. Riflemen wore green to hide. More than one battalion was shot at by its own side in the confusion.",
        see: &["smoke", "morale"],
    },
    // VII
    Entry {
        key: "going",
        title: "The Going",
        tip: "Each ground has its pace: highways fastest, woods, marsh and slopes slow; mud and snow slower still.",
        game: "Highways are fastest, then roads, tracks, fields, woods, heath, swamp and mountain. Slopes slow men climbing. Rain soaks the ground into mud, snow lies, and rivers flood their fords; guns bog down off the highway in deep mud. Water is crossed at bridges and fords.",
        period: "Most roads were unpaved and turned to mud in rain; Napoleon called mud the fifth element of war. Bridges and fords were the keys to every campaign, and armies fought over them.",
        see: &["road", "weather"],
    },
    Entry {
        key: "cover",
        title: "Cover",
        tip: "Towns, woods, orchards and works stop shot; forts most of all.",
        game: "Fire into towns, woods, orchards, swamp, rock or behind buildings is stopped more often. Field works give cover as they rise; forts give the most (citadel 75%, town wall 65%, redoubt 55%). Woods, orchards and buildings also block sight.",
        period: "Farms, villages and walls became fortresses: Hougoumont and La Haye Sainte at Waterloo, Aspern and Essling in 1809. Fighting for a village could consume whole divisions.",
        see: &["works", "forts", "going"],
    },
    Entry {
        key: "weather",
        title: "The Weather",
        tip: "Rain, snow and fog shorten sight, add misfires, cut foraging and turn roads to mud.",
        game: "The sky changes through the day and the season: clear, cloudy, overcast, rain, storm, snow and fog. Bad weather shortens sight and the range at which men will fire, adds misfires, cuts foraging and soaks the ground into mud. The top bar shows the weather and the wind.",
        period: "Rain could make muskets useless: wet powder will not fire. The Russian winter of 1812 destroyed the Grande Armée more than any battle, and the rain on the night before Waterloo delayed the French attack by hours.",
        see: &["going", "musketry", "supply"],
    },
    Entry {
        key: "works",
        title: "Field Works",
        tip: "Trenches, abatis, gun batteries and redoubts: dug by men in man-hours, they give cover as they rise.",
        game: "Press B (or Works on the card) to lay out the works your doctrines allow; idle battalions nearby dig them. A trench (300 man-hours) gives half cover, an abatis of felled trees little, a gun battery (900) more, and a redoubt (2,400) most. Hold (L) has the general dig in where he stands. Works go within 1 km of your troops.",
        period: "Armies dug in when they meant to stand: the redoubts of Borodino, the lines of Torres Vedras that saved Portugal. Sappers and pioneers did the skilled work, and the infantry did the digging.",
        see: &["cover", "doctrine"],
    },
    Entry {
        key: "forts",
        title: "Fortresses",
        tip: "The city's walls, the citadel and the bridge redoubts give the best cover; a walled town is twice as hard to take.",
        game: "The city has a bastioned wall with gates, a star citadel stands on high ground near it, and redoubts cover the big bridges. A fortified town needs twice the garrison and twice as long to take.",
        period: "The bastioned fortress, perfected by Vauban a century before, still guarded borders and river crossings. Sieges were slow and methodical, and many campaigns turned on a fortress that could not be left behind.",
        see: &["sieges", "cover"],
    },
    // VIII
    Entry {
        key: "towns",
        title: "Towns and the Purse",
        tip: "Towns give recruits, coin and supply each hour, and doctrine points each day. Your home town is your capital.",
        game: "A town belongs to whoever alone has formed troops within 800 m. Each yields recruits and money every hour and feeds troops near it; buildings (depot, barracks, academy) cost money and take days. Each side has a home town: lose yours and the campaign is lost.",
        period: "Armies lived on the country they occupied. Towns gave quarters, bread, horses, recruits and taxes, which is why a war of manoeuvre was a war for towns and the roads between them.",
        see: &["sieges", "supply", "raising"],
    },
    Entry {
        key: "sieges",
        title: "Sieges and Raids",
        tip: "Formed foot and guns stronger than the garrison take a town in hours; horse alone only raid it.",
        game: "Each town has a garrison (400, 150 or 50 by size) that recovers over time. Only formed foot and guns stronger than the garrison, alone near the town, can invest it; it falls after 6, 4 or 2 hours. Horse alone raid instead: the town yields nothing for a day.",
        period: "Small towns fell to whoever arrived in strength; light cavalry swept the country to requisition, burn and frighten. Holding a district meant garrisons, and garrisons ate up armies.",
        see: &["towns", "forts", "horse"],
    },
    Entry {
        key: "supply",
        title: "Supply and Foraging",
        tip: "Near a friendly town, depot or train, men eat. Beyond, they forage, go hungry and straggle.",
        game: "Units within 2 km of a town their side holds, within the supply range of a depot (6 km, 9 with the depot network) or within 2.5 km of their train are fed. Others forage what the ground gives (fields best), grow hungry and, past half-starved, lose men who leave the army. Units in supply far from the enemy refill their ammunition.",
        period: "'An army marches on its stomach.' The French lived off the land to march fast, and it worked in rich country. In poor country, Spain or Russia, the armies starved, and more men were lost to hunger and sickness than to battle.",
        see: &["train", "bread_shoes", "towns"],
    },
    Entry {
        key: "train",
        title: "The Baggage Train",
        tip: "Each corps' train carries bread, cartridges and shoes. Guard it: an enemy who reaches it plunders it.",
        game: "Each corps has a train that follows its commander by road with bread, cartridges and shoes, refilled at depots. Camp followers slow it but help men recover in camp; you can send them away. An enemy that reaches an unguarded train takes it, and its men stop to plunder.",
        period: "Behind every army came wagons, sutlers, wives and children, servants and the wounded. The train slowed the march but kept the army alive, and capturing the enemy's baggage was a temptation few soldiers could resist.",
        see: &["supply", "bread_shoes"],
    },
    Entry {
        key: "bread_shoes",
        title: "Bread and Shoes",
        tip: "Four days' bread in the packs carries men out of supply; shoes wear out with the road.",
        game: "Out of supply, men eat what their packs hold before hunger starts; issue four days' bread from the army sheet where there is supply. Shoes wear with every kilometre, faster in mud and on forced marches; barefoot battalions march slower and lose men. The train re-shoes them.",
        period: "Napoleon's soldiers marched with four days' bread in their packs to free them from the wagons. Shoes were as important as muskets: whole regiments marched barefoot, and the Emperor ordered spare pairs by the hundred thousand.",
        see: &["supply", "forced_march"],
    },
    Entry {
        key: "forced_march",
        title: "The Forced March",
        tip: "Half as fast again, but men fall out on the road and arrive tired.",
        game: "In the army sheet, a battalion can be put on forced march: it moves half as fast again, but 2% an hour fall out on the road and the rest arrive tired. Stragglers come back if their battalion is fed and safe, unless enemy horse sweeps them up.",
        period: "Speed won campaigns. Davout's corps marched about 110 km in two days to reach Austerlitz; the cost was paid in stragglers who limped along behind for days.",
        see: &["road", "bread_shoes"],
    },
    Entry {
        key: "raising",
        title: "Raising Regiments",
        tip: "Towns with barracks raise foot, horse and guns for recruits and coin. New men are raw.",
        game: "From the army sheet or with U, I and O, raise a battalion, a regiment of horse or a battery at a town with a barracks that can raise them, for recruits and money. The men are raw and need drilling in camp.",
        period: "France raised over two million men between 1800 and 1814 by conscription. The 'Marie-Louises' of 1813, boys called up early, fought bravely but could not replace the veterans lost in Russia.",
        see: &["quality", "drill", "towns"],
    },
    Entry {
        key: "drill",
        title: "Drill in Camp",
        tip: "Fed troops halted far from the enemy drill: quality, order and resolve improve.",
        game: "Battalions that are fed, halted and far from the enemy drill: their quality rises toward 1.0 (1.1 with camps of instruction), and their order and resolve recover. Drill slows as it nears the cap.",
        period: "The camp of Boulogne in 1803 to 1805, where the army that won at Austerlitz drilled for two years, made the finest army Napoleon ever led.",
        see: &["quality", "doctrine"],
    },
    Entry {
        key: "doctrine",
        title: "Doctrine and the Schools of War",
        tip: "Doctrine points buy drill, tactics and works. Each school (fire, shock, guns...) wins its own way.",
        game: "On campaign you earn doctrine points each day (faster with towns and an academy) and spend them in the doctrine sheet (Y). Each school of war has its way: fire wins the firefight with two-rank lines and better locks; shock breaks the enemy with the quick step, the bayonet and horse; guns grinds him down with the grand battery, then holds.",
        period: "Every army argued about how to fight: line or column, fire or bayonet, how many guns. After 1806 the Prussians rebuilt their army on new principles; the British trusted the two-rank line; the French massed guns more and more as the quality of their infantry fell.",
        see: &["works", "drill", "armies"],
    },
    Entry {
        key: "time",
        title: "The Clock and the Pace of Time",
        tip: "Time runs from a quarter speed to 2048 times; it drops to x4 when the armies first meet.",
        game: "The top bar shows the hour, the day and the pace of time; the buttons (or + and -) halve and double it. On a quiet campaign day x2048 passes an hour in a couple of seconds. First contact drops the pace to x4 so you do not miss the battle. Opening a sheet or this book stops the clock.",
        period: "A campaign was weeks of marching for a day of battle, and a battle hours of waiting for minutes of crisis.",
        see: &["will", "night"],
    },
    // IX
    Entry {
        key: "keys",
        title: "Orders and Keys",
        tip: "F1 opens this book; over anything marked in the handbook, F1 opens its page.",
        game: "",
        period: "",
        see: &[],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_in_one_chapter_and_every_chapter_entry_exists() {
        for e in ENTRIES {
            let n = CHAPTERS.iter().filter(|c| c.entries.contains(&e.key)).count();
            assert_eq!(n, 1, "{} is in {n} chapters", e.key);
            assert!(!e.tip.is_empty(), "{} has no tip", e.key);
        }
        for c in CHAPTERS {
            for k in c.entries {
                assert!(entry(k).is_some(), "chapter {} names a missing entry {k}", c.title);
            }
        }
    }

    #[test]
    fn see_also_points_at_entries() {
        for e in ENTRIES {
            for k in e.see {
                assert!(entry(k).is_some(), "{} sees missing {k}", e.key);
                assert_ne!(*k, e.key);
            }
        }
        let mut keys: Vec<_> = ENTRIES.iter().map(|e| e.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), ENTRIES.len(), "duplicate keys");
    }
}
