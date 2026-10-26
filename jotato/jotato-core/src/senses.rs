//! jotato: senses maps. A JSON file naming values in a cart's memory so bots/tools read
//! "player_x" instead of raw addresses. Format: jotato/docs/senses.md.

use crate::Error;
use crate::peek::Peek;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenseType {
    U8,
    U16Be,
    U16Le,
    S16Be,
    /// One bit of a byte (`bit` 0..=7).
    BoolBit(u8),
}

impl SenseType {
    pub fn len(self) -> usize {
        match self {
            SenseType::U8 | SenseType::BoolBit(_) => 1,
            _ => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sense {
    pub name: String,
    pub addr: u32,
    pub ty: SenseType,
    pub unit: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SensesMap {
    pub cart: String,
    pub system: String,
    pub senses: Vec<Sense>,
}

const SYSTEMS: [&str; 2] = ["genesis", "snes"];
const TOP_KEYS: [&str; 4] = ["cart", "system", "notes", "senses"];
const SENSE_KEYS: [&str; 6] = ["name", "addr", "type", "bit", "unit", "notes"];

fn err(path: &str, msg: &str) -> Error {
    Error(format!("senses: {path}: {msg}"))
}

fn check_keys(obj: &serde_json::Map<String, Value>, allowed: &[&str], path: &str) -> Result<(), Error> {
    match obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(err(path, &format!("unknown key {k:?}"))),
        None => Ok(()),
    }
}

fn opt_str(obj: &serde_json::Map<String, Value>, key: &str, path: &str) -> Result<Option<String>, Error> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(err(path, &format!("{key} must be a string"))),
    }
}

fn parse_addr(v: &Value, path: &str) -> Result<u32, Error> {
    let a = match v {
        Value::String(s) => {
            let h = s.strip_prefix("0x").or_else(|| s.strip_prefix('$'));
            h.and_then(|h| u32::from_str_radix(h, 16).ok())
                .ok_or_else(|| err(path, "addr string must be hex like \"0xFF0000\" or \"$FF0000\""))?
        }
        Value::Number(n) => n
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| err(path, "addr must be a non-negative integer"))?,
        _ => return Err(err(path, "addr must be a hex string or integer")),
    };
    if a > 0xFF_FFFF {
        return Err(err(path, "addr beyond 24-bit bus"));
    }
    Ok(a)
}

/// Parse and validate a senses map (unknown keys, duplicate names and bad types are errors).
pub fn parse(json: &str) -> Result<SensesMap, Error> {
    let root: Value = serde_json::from_str(json).map_err(|e| err("$", &e.to_string()))?;
    let obj = root.as_object().ok_or_else(|| err("$", "must be an object"))?;
    check_keys(obj, &TOP_KEYS, "$")?;
    let cart = opt_str(obj, "cart", "$")?.ok_or_else(|| err("$", "missing cart"))?;
    let system = opt_str(obj, "system", "$")?.ok_or_else(|| err("$", "missing system"))?;
    if !SYSTEMS.contains(&system.as_str()) {
        return Err(err("$.system", &format!("{system:?} not one of {SYSTEMS:?}")));
    }
    opt_str(obj, "notes", "$")?;
    let list = obj
        .get("senses")
        .and_then(Value::as_array)
        .ok_or_else(|| err("$", "senses must be an array"))?;
    let mut senses: Vec<Sense> = Vec::new();
    for (i, s) in list.iter().enumerate() {
        let path = format!("$.senses[{i}]");
        let o = s.as_object().ok_or_else(|| err(&path, "must be an object"))?;
        check_keys(o, &SENSE_KEYS, &path)?;
        let name = opt_str(o, "name", &path)?.ok_or_else(|| err(&path, "missing name"))?;
        let ok_name = !name.is_empty()
            && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            && !name.starts_with(|c: char| c.is_ascii_digit());
        if !ok_name {
            return Err(err(&path, "name must be snake_case [a-z_][a-z0-9_]*"));
        }
        if senses.iter().any(|x| x.name == name) {
            return Err(err(&path, &format!("duplicate name {name:?}")));
        }
        let addr = parse_addr(o.get("addr").ok_or_else(|| err(&path, "missing addr"))?, &path)?;
        let tname = opt_str(o, "type", &path)?.ok_or_else(|| err(&path, "missing type"))?;
        let bit = o.get("bit");
        let ty = match tname.as_str() {
            "u8" => SenseType::U8,
            "u16be" => SenseType::U16Be,
            "u16le" => SenseType::U16Le,
            "s16be" => SenseType::S16Be,
            "bool_bit" => {
                let b = bit
                    .and_then(Value::as_u64)
                    .filter(|b| *b < 8)
                    .ok_or_else(|| err(&path, "bool_bit needs \"bit\": 0..=7"))?;
                SenseType::BoolBit(b as u8)
            }
            t => return Err(err(&path, &format!("unknown type {t:?}"))),
        };
        if bit.is_some() && !matches!(ty, SenseType::BoolBit(_)) {
            return Err(err(&path, "\"bit\" only allowed on bool_bit"));
        }
        let unit = opt_str(o, "unit", &path)?;
        let notes = opt_str(o, "notes", &path)?;
        senses.push(Sense { name, addr, ty, unit, notes });
    }
    Ok(SensesMap { cart, system, senses })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenseValue {
    Int(i64),
    Bool(bool),
}

impl Sense {
    pub fn read(&self, mem: &dyn Peek) -> Result<SenseValue, Error> {
        let b = mem.peek(self.addr, self.ty.len())?;
        Ok(match self.ty {
            SenseType::U8 => SenseValue::Int(b[0].into()),
            SenseType::U16Be => SenseValue::Int(u16::from_be_bytes([b[0], b[1]]).into()),
            SenseType::U16Le => SenseValue::Int(u16::from_le_bytes([b[0], b[1]]).into()),
            SenseType::S16Be => SenseValue::Int(i16::from_be_bytes([b[0], b[1]]).into()),
            SenseType::BoolBit(bit) => SenseValue::Bool(b[0] >> bit & 1 == 1),
        })
    }
}

impl SensesMap {
    pub fn get(&self, name: &str) -> Option<&Sense> {
        self.senses.iter().find(|s| s.name == name)
    }

    /// Read every sense, in file order.
    pub fn read_all(&self, mem: &dyn Peek) -> Result<Vec<(String, SenseValue)>, Error> {
        self.senses.iter().map(|s| Ok((s.name.clone(), s.read(mem)?))).collect()
    }
}
