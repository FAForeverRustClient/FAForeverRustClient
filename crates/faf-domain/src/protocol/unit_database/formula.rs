//! Statistics a player defines: `unit.Defense.Health / unit.Economy.BuildCostMass`.
//!
//! The FAF unit database runs such a formula as JavaScript. This reads the
//! part of the language that is an expression: arithmetic, comparisons,
//! `&&`, `||`, `??`, `!`, `a ? b : c`, brackets, `unit` paths with `.`, `?.`
//! and `['...']`, `Math` and `.includes`, so formulas can be moved between
//! the two. It cannot run anything else.
//!
//! A label can name variables in brackets, `power(X, Y)`, which the formula
//! then uses and the player sets per unit or for all.

use crate::protocol::blueprint::{LuaKey, LuaTable, LuaValue};

use super::{set_number, GameConstants, Unit, WeaponGroup};

/// The unit values offered beside the formula.
pub const VARIABLES: &[&str] = &[
    "Air.CombatTurnSpeed",
    "Air.MaxAirspeed",
    "Air.MinAirspeed",
    "Air.StartTurnDistance",
    "Air.TurnSpeed",
    "Defense.Health",
    "Defense.RegenRate",
    "Defense.Shield.PersonalBubble",
    "Defense.Shield.PersonalShield",
    "Defense.Shield.ShieldMaxHealth",
    "Defense.Shield.ShieldRechargeTime",
    "Defense.Shield.ShieldRegenRate",
    "Defense.Shield.ShieldRegenStartTime",
    "Defense.Shield.ShieldSize",
    "Defense.Shield.ShieldSpillOverDamageMod",
    "Economy.BuildCostEnergy",
    "Economy.BuildCostMass",
    "Economy.BuildRate",
    "Economy.BuildTime",
    "Economy.MaintenanceConsumptionPerSecondEnergy",
    "Economy.ProductionPerSecondEnergy",
    "Economy.ProductionPerSecondMass",
    "Economy.StorageEnergy",
    "Economy.StorageMass",
    "ID",
    "Intel.MaxVisionRadius",
    "Intel.MinVisionRadius",
    "Intel.OmniRadius",
    "Intel.RadarRadius",
    "Intel.RadarStealthFieldRadius",
    "Intel.ReactivateTime",
    "Intel.RemoteViewingRadius",
    "Intel.SonarRadius",
    "Intel.SonarStealthFieldRadius",
    "Intel.VisionRadius",
    "Intel.WaterVisionRadius",
    "Physics.BackUpDistance",
    "Physics.Elevation",
    "Physics.FuelRechargeRate",
    "Physics.FuelUseTime",
    "Physics.LandSpeedMultiplier",
    "Physics.MaxSpeed",
    "Physics.MaxSpeedReverse",
    "Physics.SniperModeSpeedMultiplier",
    "Physics.SubSpeedMultiplier",
    "Physics.TurnRate",
    "Physics.WaterSpeedMultiplier",
    "Transport.Class1Capacity",
    "Transport.Class2AttachSize",
    "Transport.Class3AttachSize",
    "Transport.SlotsLarge",
    "Transport.SlotsMedium",
    "Transport.SlotsSmall",
    "VeteranMassMult",
    "Weapons['ALL'].DPS",
    "Weapons['ALL'].FullCycleDamage",
    "Weapons['ALL'].MaxDamageRadius",
    "Weapons['ALL'].MaxMaxRadius",
    "Weapons['ALL'].MinDamageRadius",
    "Weapons['ALL'].MinMaxRadius",
    "Wreckage.HealthMult",
    "Wreckage.MassMult",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Undefined,
    Bool(bool),
    Number(f64),
    Text(String),
    Table(LuaTable),
    /// `Math`, which only its members are of use.
    Math,
}

impl Value {
    fn from_lua(value: Option<&LuaValue>) -> Self {
        match value {
            None => Self::Undefined,
            Some(LuaValue::Bool(flag)) => Self::Bool(*flag),
            Some(LuaValue::Number(number)) => Self::Number(*number),
            Some(LuaValue::String(text)) => Self::Text(text.clone()),
            Some(LuaValue::Table(table)) => Self::Table(table.clone()),
        }
    }

    /// Text typed for a variable: a number if it is one.
    pub fn typed(text: &str) -> Self {
        text.trim()
            .parse()
            .map_or_else(|_| Self::Text(text.to_owned()), Self::Number)
    }

    fn truthy(&self) -> bool {
        match self {
            Self::Undefined => false,
            Self::Bool(flag) => *flag,
            Self::Number(number) => *number != 0.0 && !number.is_nan(),
            Self::Text(text) => !text.is_empty(),
            Self::Table(_) | Self::Math => true,
        }
    }

    fn number(&self) -> f64 {
        match self {
            Self::Bool(flag) => f64::from(u8::from(*flag)),
            Self::Number(number) => *number,
            Self::Text(text) if text.trim().is_empty() => 0.0,
            Self::Text(text) => text.trim().parse().unwrap_or(f64::NAN),
            Self::Undefined | Self::Table(_) | Self::Math => f64::NAN,
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Undefined => "undefined".into(),
            Self::Bool(flag) => flag.to_string(),
            Self::Number(number) => number.to_string(),
            Self::Text(text) => text.clone(),
            Self::Table(_) | Self::Math => "[object]".into(),
        }
    }

    fn equals(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Undefined, Self::Undefined) => true,
            (Self::Undefined, _) | (_, Self::Undefined) => false,
            _ => self.number() == other.number(),
        }
    }
}

/// Why a formula has no value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormulaError(pub String);

type Result<T> = std::result::Result<T, FormulaError>;

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(FormulaError(message.into()))
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Name(String),
    Sign(&'static str),
}

const SIGNS: [&str; 28] = [
    "===", "!==", "**", "?.", "??", "&&", "||", "==", "!=", "<=", ">=", "+", "-", "*", "/", "%",
    "<", ">", "!", "?", ":", "(", ")", "[", "]", ".", ",", ";",
];

fn tokens(source: &str) -> Result<Vec<Token>> {
    let mut found = Vec::new();
    let mut rest = source.trim_start();
    while let Some(first) = rest.chars().next() {
        let starts_number = first.is_ascii_digit()
            || (first == '.' && rest[1..].starts_with(|c: char| c.is_ascii_digit()));
        let used = if starts_number {
            let mut end = rest
                .find(|c: char| !c.is_ascii_digit() && c != '.')
                .unwrap_or(rest.len());
            if rest[end..].starts_with(['e', 'E']) {
                let digits = rest[end + 1..].trim_start_matches(['+', '-']);
                let sign = rest.len() - end - 1 - digits.len();
                let length = digits
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(digits.len());
                if length > 0 && sign <= 1 {
                    end += 1 + sign + length;
                }
            }
            let Ok(number) = rest[..end].parse() else {
                return fail(format!("“{}” is not a number", &rest[..end]));
            };
            found.push(Token::Number(number));
            end
        } else if matches!(first, '\'' | '"') {
            let Some(length) = rest[1..].find(first) else {
                return fail("a quote is not closed");
            };
            found.push(Token::Text(rest[1..=length].to_owned()));
            length + 2
        } else if first.is_alphabetic() || matches!(first, '_' | '$') {
            let end = rest
                .find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '$'))
                .unwrap_or(rest.len());
            found.push(Token::Name(rest[..end].to_owned()));
            end
        } else if let Some(sign) = SIGNS.iter().find(|sign| rest.starts_with(**sign)) {
            found.push(Token::Sign(sign));
            sign.len()
        } else {
            return fail(format!("“{first}” cannot be used here"));
        };
        rest = rest[used..].trim_start();
    }
    Ok(found)
}

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Value(Value),
    Name(String),
    Member(Box<Expr>, Box<Expr>, bool),
    Call(Box<Expr>, String, Vec<Expr>),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Choice(Box<Expr>, Box<Expr>, Box<Expr>),
}

/// Operators from the loosest to the tightest.
const LEVELS: [&[&str]; 7] = [
    &["??", "||"],
    &["&&"],
    &["===", "!==", "==", "!="],
    &["<=", ">=", "<", ">"],
    &["+", "-"],
    &["*", "/", "%"],
    &["**"],
];

/// Deeper than any formula, and shallow enough for the stack.
const MAX_DEPTH: usize = 64;

struct Parser {
    tokens: Vec<Token>,
    position: usize,
    depth: usize,
}

impl Parser {
    fn sign(&mut self, wanted: &[&str]) -> Option<&'static str> {
        match self.tokens.get(self.position) {
            Some(Token::Sign(sign)) if wanted.contains(sign) => {
                self.position += 1;
                Some(sign)
            }
            _ => None,
        }
    }

    fn expect(&mut self, sign: &str) -> Result<()> {
        match self.sign(&[sign]) {
            Some(_) => Ok(()),
            None => fail(format!("“{sign}” is missing")),
        }
    }

    fn expression(&mut self) -> Result<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return fail("the formula is nested too deeply");
        }
        let condition = self.level(0)?;
        let result = if self.sign(&["?"]).is_some() {
            let yes = self.expression()?;
            self.expect(":")?;
            let no = self.expression()?;
            Expr::Choice(Box::new(condition), Box::new(yes), Box::new(no))
        } else {
            condition
        };
        self.depth -= 1;
        Ok(result)
    }

    fn level(&mut self, level: usize) -> Result<Expr> {
        let Some(signs) = LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.level(level + 1)?;
        while let Some(sign) = self.sign(signs) {
            // `2 ** 3 ** 2` groups from the right.
            let right = if sign == "**" {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return fail("the formula is nested too deeply");
                }
                let right = self.level(level)?;
                self.depth -= 1;
                right
            } else {
                self.level(level + 1)?
            };
            left = Expr::Binary(sign, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return fail("the formula is nested too deeply");
        }
        let result = match self.sign(&["!", "-", "+"]) {
            Some(sign) => Expr::Unary(sign, Box::new(self.unary()?)),
            None => self.postfix()?,
        };
        self.depth -= 1;
        Ok(result)
    }

    fn name(&mut self) -> Result<String> {
        match self.tokens.get(self.position) {
            Some(Token::Name(name)) => {
                self.position += 1;
                Ok(name.clone())
            }
            _ => fail("a name is missing after the dot"),
        }
    }

    fn postfix(&mut self) -> Result<Expr> {
        let mut value = self.primary()?;
        while let Some(sign) = self.sign(&[".", "?.", "["]) {
            let optional = sign == "?.";
            if sign == "[" || (optional && self.sign(&["["]).is_some()) {
                let key = self.expression()?;
                self.expect("]")?;
                value = Expr::Member(Box::new(value), Box::new(key), optional);
                continue;
            }
            let name = self.name()?;
            if self.sign(&["("]).is_some() {
                let mut arguments = Vec::new();
                while self.sign(&[")"]).is_none() {
                    if !arguments.is_empty() {
                        self.expect(",")?;
                    }
                    arguments.push(self.expression()?);
                }
                value = Expr::Call(Box::new(value), name, arguments);
            } else {
                let key = Expr::Value(Value::Text(name));
                value = Expr::Member(Box::new(value), Box::new(key), optional);
            }
        }
        Ok(value)
    }

    fn primary(&mut self) -> Result<Expr> {
        if self.sign(&["("]).is_some() {
            let inner = self.expression()?;
            self.expect(")")?;
            return Ok(inner);
        }
        let Some(token) = self.tokens.get(self.position).cloned() else {
            return fail("the formula ends too early");
        };
        self.position += 1;
        Ok(match token {
            Token::Number(number) => Expr::Value(Value::Number(number)),
            Token::Text(text) => Expr::Value(Value::Text(text)),
            Token::Name(name) => match name.as_str() {
                "true" => Expr::Value(Value::Bool(true)),
                "false" => Expr::Value(Value::Bool(false)),
                "null" | "undefined" => Expr::Value(Value::Undefined),
                "NaN" => Expr::Value(Value::Number(f64::NAN)),
                "Infinity" => Expr::Value(Value::Number(f64::INFINITY)),
                "Math" => Expr::Value(Value::Math),
                _ => Expr::Name(name),
            },
            Token::Sign(sign) => return fail(format!("“{sign}” cannot be used here")),
        })
    }
}

/// A formula, read once and evaluated per unit.
#[derive(Debug, Clone, PartialEq)]
pub struct Formula(Expr);

impl Formula {
    pub fn parse(source: &str) -> Result<Self> {
        let mut parser = Parser {
            tokens: tokens(source)?,
            position: 0,
            depth: 0,
        };
        let expression = parser.expression()?;
        while parser.sign(&[";"]).is_some() {}
        if parser.position < parser.tokens.len() {
            return fail("an operator is missing");
        }
        Ok(Self(expression))
    }

    /// The value for a unit, given its [`values`] and the label's variables.
    pub fn evaluate(&self, unit: &LuaTable, variables: &[(String, Value)]) -> Result<Value> {
        evaluate(&self.0, unit, variables)
    }
}

fn evaluate(expr: &Expr, unit: &LuaTable, variables: &[(String, Value)]) -> Result<Value> {
    let run = |expr: &Expr| evaluate(expr, unit, variables);
    Ok(match expr {
        Expr::Value(value) => value.clone(),
        Expr::Name(name) => {
            if let Some((_, value)) = variables.iter().find(|(own, _)| own == name) {
                value.clone()
            } else if name == "unit" {
                Value::Table(unit.clone())
            } else {
                return fail(format!("“{name}” is not known"));
            }
        }
        Expr::Member(..) => return member(expr, unit, variables),
        Expr::Call(object, name, arguments) => {
            let object = run(object)?;
            let arguments: Vec<Value> = arguments.iter().map(run).collect::<Result<_>>()?;
            return call(&object, name, &arguments);
        }
        Expr::Unary(sign, value) => {
            let value = run(value)?;
            match *sign {
                "!" => Value::Bool(!value.truthy()),
                "-" => Value::Number(-value.number()),
                _ => Value::Number(value.number()),
            }
        }
        Expr::Choice(condition, yes, no) => {
            return run(if run(condition)?.truthy() { yes } else { no })
        }
        Expr::Binary(sign, left, right) => {
            let left = run(left)?;
            match *sign {
                "&&" if !left.truthy() => return Ok(left),
                "||" if left.truthy() => return Ok(left),
                "??" if left != Value::Undefined => return Ok(left),
                "&&" | "||" | "??" => return run(right),
                _ => {}
            }
            let right = run(right)?;
            let (a, b) = (left.number(), right.number());
            match *sign {
                "+" if matches!(left, Value::Text(_)) || matches!(right, Value::Text(_)) => {
                    Value::Text(left.text() + &right.text())
                }
                "+" => Value::Number(a + b),
                "-" => Value::Number(a - b),
                "*" => Value::Number(a * b),
                "/" => Value::Number(a / b),
                "%" => Value::Number(a % b),
                "**" => Value::Number(a.powf(b)),
                "<" => Value::Bool(a < b),
                ">" => Value::Bool(a > b),
                "<=" => Value::Bool(a <= b),
                ">=" => Value::Bool(a >= b),
                "==" | "===" => Value::Bool(left.equals(&right)),
                _ => Value::Bool(!left.equals(&right)),
            }
        }
    })
}

/// A path such as `unit.Defense.Health`, walked without copying the tables
/// on the way.
fn member(expr: &Expr, unit: &LuaTable, variables: &[(String, Value)]) -> Result<Value> {
    let mut keys = Vec::new();
    let mut root = expr;
    while let Expr::Member(object, key, optional) = root {
        keys.push((evaluate(key, unit, variables)?, *optional));
        root = object;
    }
    let held;
    let mut table = match root {
        Expr::Name(name) if name == "unit" && !variables.iter().any(|(own, _)| own == name) => {
            Some(unit)
        }
        _ => {
            held = evaluate(root, unit, variables)?;
            match &held {
                Value::Table(table) => Some(table),
                Value::Math => {
                    return match keys.last() {
                        Some((Value::Text(name), _)) if name == "PI" => {
                            Ok(Value::Number(std::f64::consts::PI))
                        }
                        Some((Value::Text(name), _)) if name == "E" => {
                            Ok(Value::Number(std::f64::consts::E))
                        }
                        _ => fail("Math has no such value"),
                    }
                }
                Value::Undefined => None,
                _ => return Ok(Value::Undefined),
            }
        }
    };
    let count = keys.len();
    for (index, (key, optional)) in keys.into_iter().rev().enumerate() {
        let Some(current) = table else {
            if optional {
                return Ok(Value::Undefined);
            }
            return fail(format!("“{}” is not set for this unit", key.text()));
        };
        let found = match &key {
            // JavaScript counts a list from 0, Lua from 1.
            Value::Number(position) => current.index(*position as i64 + 1),
            Value::Text(name) if name == "length" => {
                return Ok(Value::Number(current.sequence().count() as f64))
            }
            other => current.get(&other.text()),
        };
        if index + 1 == count {
            return Ok(Value::from_lua(found));
        }
        table = found.and_then(LuaValue::as_table);
    }
    Ok(Value::Undefined)
}

fn call(object: &Value, name: &str, arguments: &[Value]) -> Result<Value> {
    let numbers: Vec<f64> = arguments.iter().map(Value::number).collect();
    let first = numbers.first().copied().unwrap_or(f64::NAN);
    match (object, name) {
        (Value::Math, _) => {
            // `f64::min` skips NaN, JavaScript's does not.
            let fold = |start: f64, pick: fn(f64, f64) -> f64| {
                if numbers.iter().any(|number| number.is_nan()) {
                    f64::NAN
                } else {
                    numbers.iter().copied().fold(start, pick)
                }
            };
            Ok(Value::Number(match name {
                "min" => fold(f64::INFINITY, f64::min),
                "max" => fold(f64::NEG_INFINITY, f64::max),
                "round" => (first + 0.5).floor(),
                "floor" => first.floor(),
                "ceil" => first.ceil(),
                "trunc" => first.trunc(),
                "abs" => first.abs(),
                "sign" if first == 0.0 => 0.0,
                "sign" => first.signum(),
                "sqrt" => first.sqrt(),
                "cbrt" => first.cbrt(),
                "exp" => first.exp(),
                "log" => first.ln(),
                "log2" => first.log2(),
                "log10" => first.log10(),
                "pow" => first.powf(numbers.get(1).copied().unwrap_or(f64::NAN)),
                _ => return fail(format!("Math.{name} is not supported")),
            }))
        }
        (Value::Table(table), "includes") => {
            Ok(Value::Bool(arguments.first().is_some_and(|wanted| {
                table
                    .sequence()
                    .any(|own| Value::from_lua(Some(own)).equals(wanted))
            })))
        }
        (Value::Text(text), "includes") => Ok(Value::Bool(
            arguments
                .first()
                .is_some_and(|wanted| text.contains(&wanted.text())),
        )),
        _ => fail(format!("“{name}” is not supported")),
    }
}

/// What `unit` stands for in a formula: the blueprint's values with the
/// game's defaults filled in, and `Weapons` summed up by group.
pub fn values(unit: &Unit, constants: &GameConstants) -> LuaTable {
    let mut result = unit.values.clone();
    let mut set = |name: &str, value: LuaValue| result.set(LuaKey::Name(name.to_owned()), value);
    let mut section = |path: &str, changes: &[(&str, f64)]| {
        if let Some(own) = unit.values.table(&[path]) {
            let mut own = own.clone();
            for (name, value) in changes {
                set_number(&mut own, name, *value);
            }
            set(path, LuaValue::Table(own));
        }
    };
    section("Defense", &[("Health", unit.max_health())]);
    if let Some(share) = unit.positive(&["Wreckage", "MassMult"]) {
        let share = share * constants.wreckage_share(unit.tech);
        section("Wreckage", &[("MassMult", share)]);
    }
    if let Some(shield) = unit.values.table(&["Defense", "Shield"]) {
        let mut shield = shield.clone();
        for (name, default) in [
            ("ShieldRechargeTime", constants.shield_recharge_time),
            ("ShieldSpillOverDamageMod", constants.shield_overspill),
        ] {
            if shield.get(name).is_none() {
                set_number(&mut shield, name, default);
            }
        }
        let mut defense = result.table(&["Defense"]).cloned().unwrap_or_default();
        defense.set(LuaKey::Name("Shield".into()), LuaValue::Table(shield));
        result.set(LuaKey::Name("Defense".into()), LuaValue::Table(defense));
    }
    if let Some(share) = unit.veterancy_multiplier(constants) {
        set_number(&mut result, "VeteranMassMult", share);
    }
    let list = |items: &[String]| {
        let mut table = LuaTable::default();
        for (index, item) in (1..).zip(items) {
            table.set(LuaKey::Index(index), LuaValue::String(item.clone()));
        }
        LuaValue::Table(table)
    };
    let mut text = |name: &str, value: &str| {
        result.set(
            LuaKey::Name(name.to_owned()),
            LuaValue::String(value.to_owned()),
        );
    };
    text("ID", &unit.id);
    text("id", &unit.id);
    text("name", unit.name.as_deref().unwrap_or_default());
    text("Description", &unit.description);
    text("faction", &unit.faction);
    text(
        "tech",
        if unit.tech == 4 {
            "EXP"
        } else {
            ["T1", "T2", "T3"][usize::from(unit.tech.clamp(1, 3) - 1)]
        },
    );
    result.set(LuaKey::Name("Categories".into()), list(&unit.categories));
    if !unit.weapons.is_empty() {
        let mut weapons = LuaTable::default();
        for group in &unit.weapons {
            weapons.set(
                LuaKey::Name(group.name.clone()),
                LuaValue::Table(summed(std::slice::from_ref(group))),
            );
        }
        weapons.set(
            LuaKey::Name("ALL".into()),
            LuaValue::Table(summed(&unit.weapons)),
        );
        result.set(LuaKey::Name("Weapons".into()), LuaValue::Table(weapons));
    }
    result
}

fn summed(groups: &[WeaponGroup]) -> LuaTable {
    let weapons = || groups.iter().flat_map(|group| &group.weapons);
    let ranges: Vec<f64> = weapons()
        .map(|weapon| weapon.range.unwrap_or(0.0))
        .collect();
    let radii: Vec<f64> = weapons()
        .flat_map(|weapon| match &weapon.nuke {
            Some(nuke) => vec![nuke.inner_radius, nuke.outer_radius],
            None => vec![weapon.damage_radius.unwrap_or(0.0)],
        })
        .collect();
    let most = |values: &[f64]| values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let least = |values: &[f64]| values.iter().copied().fold(f64::INFINITY, f64::min);
    let mut table = LuaTable::default();
    for (name, value) in [
        ("DPS", weapons().filter_map(|weapon| weapon.dps).sum()),
        (
            "FullCycleDamage",
            weapons()
                .map(|weapon| weapon.shot_damage * weapon.shots)
                .sum(),
        ),
        ("MaxMaxRadius", most(&ranges)),
        ("MinMaxRadius", least(&ranges)),
        ("MaxDamageRadius", most(&radii)),
        ("MinDamageRadius", least(&radii)),
    ] {
        set_number(&mut table, name, value);
    }
    table
}

/// A statistic's label, taken apart around its variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    /// Up to and including the opening bracket.
    pub before: String,
    pub variables: Vec<String>,
    /// From the closing bracket on.
    pub after: String,
}

/// Why a label's brackets do not name variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelError {
    Brackets,
    Name(String),
    Reserved(String),
    Twice(String),
}

/// `power(X, Y)` names two variables; a label without brackets names none.
pub fn parse_label(label: &str) -> std::result::Result<Label, LabelError> {
    let plain = || Label {
        before: label.to_owned(),
        variables: Vec::new(),
        after: String::new(),
    };
    let (open, close) = match (label.find('('), label.find(')')) {
        (None, None) => return Ok(plain()),
        (Some(open), Some(close)) if open < close => (open, close),
        _ => return Err(LabelError::Brackets),
    };
    if label[open + 1..close].contains('(') || label[close + 1..].contains(['(', ')']) {
        return Err(LabelError::Brackets);
    }
    let mut variables: Vec<String> = Vec::new();
    for name in label[open + 1..close].split(',').map(str::trim) {
        let valid = name.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '_' | '$'))
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '$'));
        if !valid {
            return Err(LabelError::Name(name.to_owned()));
        }
        if matches!(
            name,
            "unit" | "Math" | "ID" | "true" | "false" | "null" | "undefined" | "NaN" | "Infinity"
        ) {
            return Err(LabelError::Reserved(name.to_owned()));
        }
        if variables.iter().any(|own| own == name) {
            return Err(LabelError::Twice(name.to_owned()));
        }
        variables.push(name.to_owned());
    }
    Ok(Label {
        before: label[..=open].to_owned(),
        variables,
        after: label[close..].to_owned(),
    })
}
