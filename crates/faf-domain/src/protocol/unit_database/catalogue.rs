//! Which units belong together, in which order, and which a search finds.
//!
//! The types, the sections and the order within them are the FAF unit
//! database's (`categorizerData/`, FAForever/etfreeman-db, MIT): a unit's
//! type is its tech level and description, with a table for the counterparts
//! that the four factions describe differently.

use super::{Unit, UnitClass};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    Land,
    Air,
    Naval,
    Construction,
    Weapons,
    Support,
    Intelligence,
    Economy,
    Factories,
    Experimental,
    Other,
}

impl Section {
    /// The order of the build icons.
    pub const BY_TIER: [Section; 11] = [
        Self::Land,
        Self::Air,
        Self::Naval,
        Self::Construction,
        Self::Weapons,
        Self::Support,
        Self::Intelligence,
        Self::Economy,
        Self::Factories,
        Self::Experimental,
        Self::Other,
    ];
    /// The order of the list by type.
    pub const BY_TYPE: [Section; 11] = [
        Self::Land,
        Self::Air,
        Self::Naval,
        Self::Construction,
        Self::Weapons,
        Self::Factories,
        Self::Support,
        Self::Economy,
        Self::Intelligence,
        Self::Experimental,
        Self::Other,
    ];
}

/// The factions in the order their rows stand in.
pub const FACTIONS: [&str; 4] = ["uef", "cybran", "aeon", "seraphim"];

const TYPES: &[(&str, &[&str])] = &[
    ("T3 Land Factory", &["ZEB9601"]),
    (
        "Direct Fire Experimental",
        &["UEL0401", "UAL0401", "XSL0401", "URL0402", "XRL0403"],
    ),
    (
        "Air Experimental",
        &["URA0401", "XRL0401", "UAA0310", "XSA0402"],
    ),
    ("Naval Experimental", &["UES0401", "UAS0401"]),
    (
        "Indirect Fire Experimental",
        &["UEB2401", "URL0401", "XSB2401", "XAB2307"],
    ),
    ("Other Experimental", &["XAB1401", "XEA0002", "XEB2402"]),
    ("T3 Engineering Drone", &["UEA0003"]),
    ("T1 Bot/Tank", &["UEL0201", "URL0107", "UAL0201", "XSL0201"]),
    ("T1 Land Scout", &["XSL0101"]),
    (
        "T2 Heavy Tank/Assault Bot",
        &["UEL0202", "URL0202", "UAL0202", "XSL0202"],
    ),
    ("T2 Bot", &["DRL0204", "DEL0204"]),
    (
        "T2 Hover/Amphibious Tank",
        &["UEL0203", "XAL0203", "XSL0203", "URL0203"],
    ),
    (
        "T3 Heavy Assault Bot/Tank",
        &["XEL0305", "XRL0305", "UAL0303", "XSL0303"],
    ),
    ("T3 Assault Bot", &["UEL0303", "URL0303"]),
    (
        "T1 Mobile Anti-Air",
        &["UEL0104", "URL0104", "UAL0104", "XSL0104"],
    ),
    ("T1 Anti-Air Turret", &["XSB2104"]),
    (
        "T2 Mobile Anti-Air",
        &["URL0205", "UAL0205", "UEL0205", "XSL0205"],
    ),
    (
        "T3 Mobile Anti-Air",
        &["DELK002", "DSLK004", "DRLK001", "DALK003"],
    ),
    ("T1 Anti-Air Boat", &["UAS0102"]),
    ("T2 Submarine", &["XRS0204", "XAS0204"]),
    ("T1 Air Staging Facility", &["XSB5202"]),
    ("T3 Anti-Air SAM Launcher", &["XSB2304"]),
    ("T3 Omni Sensor Array", &["XSB3104"]),
    ("T3 Heavy Shield Generator", &["URB4207"]),
    (
        "T3 Heavy/Anti-Air Gunship",
        &["UEA0305", "XRA0305", "XAA0305"],
    ),
];

const SECTIONS: &[(Section, &[&str])] = &[
    (
        Section::Construction,
        &[
            "Engineer",
            "Field Engineer",
            "Support Armored Command Unit",
            "Armored Command Unit",
            "ACU Engineering Drone",
            "Engineering Drone",
            "Engineering Station",
            "T3 Crab Egg (Engineer)",
        ],
    ),
    (
        Section::Land,
        &[
            "Bot/Tank",
            "Light Assault Bot",
            "Mobile Light Artillery",
            "Tank Destroyer",
            "Mobile Anti-Air",
            "Land Scout",
            "Heavy Tank/Assault Bot",
            "Hover/Amphibious Tank",
            "EMP Tank",
            "Bot",
            "Mobile Missile Launcher",
            "Mobile Shield Generator",
            "Mobile Stealth Field System",
            "Mobile Bomb",
            "Heavy Assault Bot/Tank",
            "Assault Bot",
            "Sniper Bot",
            "Mobile Heavy Artillery",
            "Mobile Missile Platform",
            "Shield Disruptor",
            "Crab Egg",
        ],
    ),
    (
        Section::Air,
        &[
            "Interceptor",
            "Attack Bomber",
            "Light Gunship",
            "Air Scout",
            "Light Air Transport",
            "Combat Fighter",
            "Fighter/Bomber",
            "Gunship",
            "Torpedo Bomber",
            "Guided Missile",
            "Air Transport",
            "Air Superiority Fighter",
            "Strategic Bomber",
            "Heavy/Anti-Air Gunship",
            "Spy Plane",
            "Heavy Air Transport",
        ],
    ),
    (
        Section::Naval,
        &[
            "Attack Submarine",
            "Frigate",
            "Anti-Air Boat",
            "Submarine",
            "Destroyer",
            "Cruiser",
            "Torpedo Boat",
            "Anti-Submersible Boat",
            "Shield Boat",
            "Counter-Intelligence Boat",
            "Submarine Hunter",
            "Battleship",
            "Strategic Missile Submarine",
            "Tactical Submarine",
            "Aircraft Carrier",
            "Battlecruiser",
            "Missile Ship",
        ],
    ),
    (
        Section::Experimental,
        &[
            "Direct Fire Experimental",
            "Air Experimental",
            "Naval Experimental",
            "Indirect Fire Experimental",
            "Other Experimental",
        ],
    ),
    (
        Section::Weapons,
        &[
            "Point Defense",
            "Anti-Air Turret",
            "Torpedo Launcher",
            "Anti-Air Flak Artillery",
            "Artillery Installation",
            "Tactical Missile Launcher",
            "Tactical Missile Defense",
            "Heavy Point Defense",
            "Anti-Air SAM Launcher",
            "Torpedo Ambushing System",
            "Heavy Artillery Installation",
            "Rocket Artillery Installation",
            "Rapid-Fire Artillery Installation",
            "Strategic Missile Launcher",
            "Strategic Missile Defense",
        ],
    ),
    (
        Section::Support,
        &[
            "Wall Section",
            "Air Staging Facility",
            "Shield Generator",
            "Stealth Shield Generator",
            "Heavy Shield Generator",
            "Heavy Stealth Shield Generator",
        ],
    ),
    (
        Section::Intelligence,
        &[
            "Radar System",
            "Sonar System",
            "Stealth Field Generator",
            "Omni Sensor Array",
            "Sonar Platform",
            "Perimeter Monitoring System",
            "Quantum Optics Facility",
        ],
    ),
    (
        Section::Economy,
        &[
            "Mass Extractor",
            "Power Generator",
            "Hydrocarbon Power Plant",
            "Energy Storage",
            "Mass Storage",
            "Mass Fabricator",
        ],
    ),
    (
        Section::Factories,
        &[
            "Land Factory",
            "Air Factory",
            "Naval Factory",
            "Quantum Gateway",
        ],
    ),
];

/// Moves of a unit within its row of build icons, by type.
const UNIT_MOVES: &[(&str, i64)] = &[
    ("T2 Mobile Bomb", 1_000),
    ("T1 Light Assault Bot", 100),
    ("T2 Bot", 1_000),
    ("T3 Assault Bot", 2),
    ("T3 Heavy Assault Bot/Tank", -10),
    ("T3 Strategic Missile Defense", -1_996),
    ("T1 Light Gunship", 10),
    ("T1 Anti-Air Boat", 500),
    ("T2 Torpedo Boat", 100),
    ("T3 Aircraft Carrier", 2),
    ("T3 Quantum Gateway", 10_000),
    ("T1 Engineering Drone", 1_000),
    ("T2 Engineer", -1_000),
    ("T2 Field Engineer", -1_000),
    ("T3 Engineering Station", 1_000),
    ("T3 Engineering Drone", 1_000),
    ("T3 Omni Sensor Array", -100_000),
    ("Direct Fire Experimental", -1_000),
    ("T3 Mobile Anti-Air", -1_000),
    ("T2 Tactical Missile Launcher", -100),
    ("T3 Heavy Artillery Installation", -1_000),
    ("T3 Anti-Air SAM Launcher", -10_000),
];

/// Moves of a type within its section.
const TYPE_MOVES: &[(&str, f64)] = &[
    ("T1 Light Gunship", 10.0),
    ("T1 Engineering Drone", 1_000.0),
    ("T2 Engineering Station", 9_000.0),
    ("T3 Quantum Gateway", 9_800.0),
    ("Direct Fire Experimental", -100.0),
    ("Other Experimental", 1_000.0),
    ("T1 Mass Extractor", -100.0),
    ("T2 Mass Extractor", -100.0),
    ("T3 Mass Extractor", -100.0),
    ("T3 Strategic Missile Defense", -1_996.0),
    ("T2 Mobile Shield Generator", -10.0),
    ("T1 Anti-Air Boat", 500.0),
    ("T2 Torpedo Boat", 100.0),
    ("T3 Battlecruiser", -2.0),
    ("T3 Heavy Point Defense", 1_000.0),
    ("T3 Torpedo Ambushing System", 1_000.0),
];

fn section_named(name: &str) -> Option<Section> {
    SECTIONS
        .iter()
        .find(|(_, types)| types.contains(&name))
        .map(|(section, _)| *section)
}

pub(super) fn kind_and_section(id: &str, tech: u8, description: &str) -> (String, Section) {
    let kind = TYPES.iter().find(|(_, ids)| ids.contains(&id)).map_or_else(
        || format!("T{tech} {description}"),
        |(name, _)| (*name).to_owned(),
    );
    let mut plain = kind.as_str();
    if let Some(rest) = plain.strip_prefix('T') {
        if rest.len() > 1 && rest.as_bytes()[0].is_ascii_digit() && rest.as_bytes()[1] == b' ' {
            plain = &rest[2..];
        }
    }
    if let (Some(open), true) = (plain.find('('), plain.contains(')')) {
        plain = &plain[..open];
    }
    let plain = plain.trim();
    let plain = plain.strip_suffix(" HQ").unwrap_or(plain).trim();
    let section = section_named(&kind)
        .or_else(|| section_named(plain))
        .unwrap_or(Section::Other);
    (kind, section)
}

/// The number at the end of an id, which orders units the way the game's own
/// designers numbered them: `UEL0201` is 201.
fn unit_number(id: &str) -> i64 {
    let tail: Vec<u8> = id
        .bytes()
        .rev()
        .take(4)
        .take_while(u8::is_ascii_digit)
        .collect();
    tail.iter()
        .rev()
        .fold(0, |number, digit| number * 10 + i64::from(digit - b'0'))
}

pub(super) fn unit_order(id: &str, kind: &str, egg: bool) -> i64 {
    unit_number(id)
        + if egg { 10_000 } else { 0 }
        + if id == "UEB2401" { 10_000 } else { 0 }
        + UNIT_MOVES
            .iter()
            .find(|(name, _)| *name == kind)
            .map_or(0, |(_, shift)| *shift)
}

fn type_order(kind: &str, units: &[&Unit]) -> f64 {
    let sum: i64 = units
        .iter()
        .map(|unit| {
            unit_number(&unit.id)
                + i64::from(unit.tech) * 10_000
                + if unit.has_category("CRABEGG") {
                    1_000
                } else {
                    0
                }
        })
        .sum();
    sum as f64 / units.len().max(1) as f64
        + TYPE_MOVES
            .iter()
            .find(|(name, _)| *name == kind)
            .map_or(0.0, |(_, shift)| *shift)
}

/// A faction's units side by side.
#[derive(Debug, Clone, PartialEq)]
pub struct FactionRow<'a> {
    pub faction: &'a str,
    pub units: Vec<&'a Unit>,
}

/// One tech level, or one type, of a section.
#[derive(Debug, Clone, PartialEq)]
pub struct Block<'a> {
    pub name: String,
    pub rows: Vec<FactionRow<'a>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shelf<'a> {
    pub section: Section,
    pub blocks: Vec<Block<'a>>,
}

fn rows<'a>(units: &[&'a Unit]) -> Vec<FactionRow<'a>> {
    FACTIONS
        .iter()
        .filter_map(|faction| {
            let mut own: Vec<&Unit> = units
                .iter()
                .copied()
                .filter(|unit| unit.faction == *faction)
                .collect();
            own.sort_by_key(|unit| unit.sort_order);
            (!own.is_empty()).then_some(FactionRow {
                faction,
                units: own,
            })
        })
        .collect()
}

fn shelves<'a>(
    units: &[&'a Unit],
    order: &[Section],
    blocks: impl Fn(&[&'a Unit]) -> Vec<Block<'a>>,
) -> Vec<Shelf<'a>> {
    order
        .iter()
        .filter_map(|section| {
            let own: Vec<&Unit> = units
                .iter()
                .copied()
                .filter(|unit| unit.section == *section)
                .collect();
            (!own.is_empty()).then(|| Shelf {
                section: *section,
                blocks: blocks(&own),
            })
        })
        .collect()
}

/// Build icons: a section's tech levels, each with a row per faction.
pub fn by_tier<'a>(units: &[&'a Unit]) -> Vec<Shelf<'a>> {
    shelves(units, &Section::BY_TIER, |units| {
        (1..=4)
            .filter_map(|tech| {
                let own: Vec<&Unit> = units
                    .iter()
                    .copied()
                    .filter(|unit| unit.tech == tech)
                    .collect();
                (!own.is_empty()).then(|| Block {
                    name: if tech == 4 {
                        "EXP".to_owned()
                    } else {
                        format!("T{tech}")
                    },
                    rows: rows(&own),
                })
            })
            .collect()
    })
}

/// The list by type: a line per type with every faction's unit of it.
/// `all` orders the types, so a filter does not move them about.
pub fn by_type<'a>(units: &[&'a Unit], all: &[Unit]) -> Vec<Shelf<'a>> {
    shelves(units, &Section::BY_TYPE, |units| {
        let mut kinds: Vec<&str> = units.iter().map(|unit| unit.kind.as_str()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let mut ordered: Vec<(f64, &str)> = kinds
            .into_iter()
            .map(|kind| {
                let members: Vec<&Unit> = all.iter().filter(|unit| unit.kind == kind).collect();
                (type_order(kind, &members), kind)
            })
            .collect();
        ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
        ordered
            .into_iter()
            .map(|(_, kind)| {
                let own: Vec<&Unit> = units
                    .iter()
                    .copied()
                    .filter(|unit| unit.kind == kind)
                    .collect();
                Block {
                    name: kind.to_owned(),
                    rows: rows(&own),
                }
            })
            .collect()
    })
}

/// What a search can look in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchField {
    Id,
    Name,
    Description,
    Faction,
    Class,
    Type,
    Categories,
    Abilities,
}

impl SearchField {
    pub const ALL: [SearchField; 8] = [
        Self::Id,
        Self::Name,
        Self::Description,
        Self::Faction,
        Self::Class,
        Self::Type,
        Self::Categories,
        Self::Abilities,
    ];
    pub const DEFAULT: [SearchField; 5] = [
        Self::Id,
        Self::Name,
        Self::Description,
        Self::Faction,
        Self::Class,
    ];

    /// The name it is remembered by.
    pub fn key(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::Name => "name",
            Self::Description => "description",
            Self::Faction => "faction",
            Self::Class => "kind",
            Self::Type => "type",
            Self::Categories => "categories",
            Self::Abilities => "abilities",
        }
    }

    fn finds(self, unit: &Unit, term: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(term);
        match self {
            Self::Id => has(&unit.id),
            Self::Name => unit.name.as_deref().is_some_and(has),
            Self::Description => has(&unit.description),
            Self::Faction => has(&unit.faction),
            Self::Class => unit.class.map(UnitClass::name).is_some_and(has),
            Self::Type => has(&unit.kind),
            Self::Categories => unit.categories.iter().any(|text| has(text)),
            Self::Abilities => unit.abilities.iter().any(|text| has(text)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Query {
    Term(String),
    Not(Box<Query>),
    All(Vec<Query>),
    Any(Vec<Query>),
}

/// A search such as `tank && !(uef || aeon)`: `&&` for both, `||` for either,
/// `!` to leave out, brackets to group. A part still being typed (`tank &&`)
/// is left out rather than finding nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct Search(Option<Query>);

/// The search's brackets do not match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadSearch;

impl Search {
    pub fn parse(text: &str) -> Result<Self, BadSearch> {
        let mut parser = SearchParser {
            tokens: tokens(&text.to_lowercase()),
            position: 0,
            balanced: true,
        };
        let query = parser.any();
        if parser.balanced && parser.position == parser.tokens.len() {
            Ok(Self(query))
        } else {
            Err(BadSearch)
        }
    }

    pub fn finds(&self, unit: &Unit, fields: &[SearchField]) -> bool {
        fn test(query: &Query, unit: &Unit, fields: &[SearchField]) -> bool {
            match query {
                Query::Term(term) => fields.iter().any(|field| field.finds(unit, term)),
                Query::Not(inner) => !test(inner, unit, fields),
                Query::All(parts) => parts.iter().all(|part| test(part, unit, fields)),
                Query::Any(parts) => parts.iter().any(|part| test(part, unit, fields)),
            }
        }
        self.0
            .as_ref()
            .is_none_or(|query| test(query, unit, fields))
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    And,
    Or,
    Not,
    Open,
    Close,
    Term(String),
}

fn tokens(text: &str) -> Vec<Token> {
    fn flush(term: &mut String, found: &mut Vec<Token>) {
        let word = term.trim();
        if !word.is_empty() {
            found.push(Token::Term(word.to_owned()));
        }
        term.clear();
    }
    let mut found = Vec::new();
    let mut term = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        let token = match letter {
            '&' | '|' => {
                // A single one separates words and means nothing else.
                if letters.next_if_eq(&letter).is_none() {
                    flush(&mut term, &mut found);
                    continue;
                }
                if letter == '&' {
                    Token::And
                } else {
                    Token::Or
                }
            }
            '!' => Token::Not,
            '(' => Token::Open,
            ')' => Token::Close,
            _ => {
                term.push(letter);
                continue;
            }
        };
        flush(&mut term, &mut found);
        found.push(token);
    }
    flush(&mut term, &mut found);
    found
}

struct SearchParser {
    tokens: Vec<Token>,
    position: usize,
    balanced: bool,
}

impl SearchParser {
    fn take(&mut self, token: &Token) -> bool {
        let found = self.tokens.get(self.position) == Some(token);
        self.position += usize::from(found);
        found
    }

    fn joined(
        &mut self,
        by: &Token,
        part: fn(&mut Self) -> Option<Query>,
        join: fn(Vec<Query>) -> Query,
    ) -> Option<Query> {
        let mut parts: Vec<Query> = part(self).into_iter().collect();
        while self.take(by) {
            parts.extend(part(self));
        }
        if parts.len() > 1 {
            Some(join(parts))
        } else {
            parts.pop()
        }
    }

    fn any(&mut self) -> Option<Query> {
        self.joined(&Token::Or, Self::all, Query::Any)
    }

    fn all(&mut self) -> Option<Query> {
        self.joined(&Token::And, Self::one, Query::All)
    }

    fn one(&mut self) -> Option<Query> {
        match self.tokens.get(self.position)?.clone() {
            Token::And | Token::Or | Token::Close => None,
            Token::Term(term) => {
                self.position += 1;
                Some(Query::Term(term))
            }
            Token::Not => {
                self.position += 1;
                self.one().map(|inner| Query::Not(Box::new(inner)))
            }
            Token::Open => {
                self.position += 1;
                let inner = self.any();
                self.balanced &= self.take(&Token::Close);
                inner
            }
        }
    }
}
