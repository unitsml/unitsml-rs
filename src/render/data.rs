//! UnitsDB lookups the renderers use, over the bundled unitsdb-rs dataset.
//!
//! The lookup orders mirror unitsdb-ts (itself a port of unitsml-ruby's
//! database access): symbol maps are built historic-first then in dataset
//! order with later writes winning, identifier maps keep the first record, and
//! a record's dimension components follow the schema's field order.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;
use unitsdb_rs::{records, Collection};

/// Fixed component order of a UnitsDB dimension record (the YAML field order,
/// which `serde_json`'s default sorted map would otherwise lose).
pub(crate) const DIMENSION_COMPONENTS: [&str; 8] = [
    "length",
    "mass",
    "time",
    "electric_current",
    "thermodynamic_temperature",
    "amount_of_substance",
    "luminous_intensity",
    "plane_angle",
];

/// The DIMS_VECTOR order unitsml uses for dimension-vector lookups, in the
/// dimension names of `unitsml-ruby Utility::DIMS_VECTOR`.
pub(crate) const DIMS_VECTOR: [&str; 8] = [
    "ThermodynamicTemperature",
    "AmountOfSubstance",
    "LuminousIntensity",
    "ElectricCurrent",
    "PlaneAngle",
    "Length",
    "Mass",
    "Time",
];

/// The same order as UnitsDB dimension record component keys.
const DIM_VECTOR_KEYS: [&str; 8] = [
    "thermodynamic_temperature",
    "amount_of_substance",
    "luminous_intensity",
    "electric_current",
    "plane_angle",
    "length",
    "mass",
    "time",
];

pub(crate) fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .filter(|field| !field.is_null())
        .and_then(Value::as_str)
}

fn array_field<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// `unitsdb.findUnitBySymbolId`: historic units first, then the rest, in
/// dataset order; the symbol's last write wins.
pub(crate) fn find_unit_by_symbol_id(id: &str) -> Option<&'static Value> {
    unit_index().by_symbol.get(id).copied()
}

/// `unitsdb.findUnitById`: first record carrying the identifier wins.
pub(crate) fn find_unit_by_id(id: &str) -> Option<&'static Value> {
    unit_index().by_id.get(id).copied()
}

struct UnitIndex {
    by_symbol: HashMap<&'static str, &'static Value>,
    by_id: HashMap<&'static str, &'static Value>,
}

static UNIT_INDEX: OnceLock<UnitIndex> = OnceLock::new();

fn unit_index() -> &'static UnitIndex {
    UNIT_INDEX.get_or_init(|| {
        let mut by_symbol = HashMap::new();
        for historic in [true, false] {
            for unit in records(Collection::Units) {
                let is_historic = unit.get("status").and_then(Value::as_str) == Some("historic");
                if is_historic != historic {
                    continue;
                }
                for symbol in array_field(unit, "symbols") {
                    if let Some(id) = str_field(symbol, "id") {
                        by_symbol.insert(id, unit);
                    }
                }
            }
        }
        let mut by_id = HashMap::new();
        for unit in records(Collection::Units) {
            for identifier in array_field(unit, "identifiers") {
                if let Some(id) = str_field(identifier, "id") {
                    by_id.entry(id).or_insert(unit);
                }
            }
        }
        UnitIndex { by_symbol, by_id }
    })
}

/// `unitsdb.findPrefixBySymbolName`: later records win on the ASCII symbol.
pub(crate) fn find_prefix_by_symbol_name(ascii: &str) -> Option<&'static Value> {
    prefix_index().by_symbol.get(ascii).copied()
}

/// `unitsdb.findPrefixById`: first record carrying the identifier wins.
pub(crate) fn find_prefix_by_id(id: &str) -> Option<&'static Value> {
    prefix_index().by_id.get(id).copied()
}

struct PrefixIndex {
    by_symbol: HashMap<&'static str, &'static Value>,
    by_id: HashMap<&'static str, &'static Value>,
    symbol_names: Vec<String>,
}

static PREFIX_INDEX: OnceLock<PrefixIndex> = OnceLock::new();

fn prefix_index() -> &'static PrefixIndex {
    PREFIX_INDEX.get_or_init(|| {
        let mut by_symbol = HashMap::new();
        let mut names: Vec<String> = Vec::new();
        for prefix in records(Collection::Prefixes) {
            for symbol in array_field(prefix, "symbols") {
                if let Some(name) = str_field(symbol, "ascii") {
                    if !name.is_empty() {
                        by_symbol.insert(name, prefix);
                        if !names.iter().any(|seen| seen == name) {
                            names.push(name.to_owned());
                        }
                    }
                }
            }
        }
        names.sort_by_key(String::len);
        let mut by_id = HashMap::new();
        for prefix in records(Collection::Prefixes) {
            for identifier in array_field(prefix, "identifiers") {
                if let Some(id) = str_field(identifier, "id") {
                    by_id.entry(id).or_insert(prefix);
                }
            }
        }
        PrefixIndex {
            by_symbol,
            by_id,
            symbol_names: names,
        }
    })
}

/// `unitsdb.prefixSymbolNames`: distinct ASCII prefix symbols in insertion
/// order, sorted stably by length (shortest first).
pub(crate) fn prefix_symbol_names() -> &'static [String] {
    &prefix_index().symbol_names
}

/// `unitsdb.findDimensionById`.
pub(crate) fn find_dimension_by_id(id: &str) -> Option<&'static Value> {
    dimension_index().by_id.get(id).copied()
}

/// The exponent vector string a dimension record answers to.
pub(crate) fn dimension_vector(dimension: &Value) -> String {
    DIM_VECTOR_KEYS
        .iter()
        .map(|key| dimension_vector_power(dimension.get(*key)))
        .collect::<Vec<_>>()
        .join(":")
}

fn dimension_vector_power(component: Option<&Value>) -> String {
    match component.and_then(|component| component.get("power")) {
        Some(Value::Number(power)) => js_number_string(power.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(power)) => power.clone(),
        _ => String::new(),
    }
}

/// `unitsdb.findDimensionByVector`: the first dimension whose exponent vector
/// matches.
pub(crate) fn find_dimension_by_vector(vector: &str) -> Option<&'static Value> {
    dimension_index().by_vector.get(vector).copied()
}

struct DimensionIndex {
    by_id: HashMap<&'static str, &'static Value>,
    by_vector: HashMap<String, &'static Value>,
    by_symbol: HashMap<&'static str, &'static Value>,
}

static DIMENSION_INDEX: OnceLock<DimensionIndex> = OnceLock::new();

fn dimension_index() -> &'static DimensionIndex {
    DIMENSION_INDEX.get_or_init(|| {
        let mut by_id = HashMap::new();
        let mut by_vector = HashMap::new();
        let mut by_symbol = HashMap::new();
        for dimension in records(Collection::Dimensions) {
            if let Some(id) = str_field(dimension, "id") {
                by_id.entry(id).or_insert(dimension);
            }
            by_vector
                .entry(dimension_vector(dimension))
                .or_insert(dimension);
            for (_, component) in dimension_components(dimension) {
                for symbol in array_field(component, "symbols") {
                    if let Some(id) = str_field(symbol, "id") {
                        by_symbol.entry(id).or_insert(dimension);
                    }
                }
            }
        }
        DimensionIndex {
            by_id,
            by_vector,
            by_symbol,
        }
    })
}

struct QuantityIndex {
    by_record_id: HashMap<&'static str, &'static Value>,
    by_identifier: HashMap<&'static str, &'static Value>,
}

static QUANTITY_INDEX: OnceLock<QuantityIndex> = OnceLock::new();

/// `unitsdb.findQuantityById`: by record id, then by identifier, first wins.
pub(crate) fn find_quantity_by_id(id: &str) -> Option<&'static Value> {
    let index = QUANTITY_INDEX.get_or_init(|| {
        let mut by_record_id = HashMap::new();
        let mut by_identifier = HashMap::new();
        for quantity in records(Collection::Quantities) {
            if let Some(record_id) = str_field(quantity, "id") {
                by_record_id.entry(record_id).or_insert(quantity);
            }
            for identifier in array_field(quantity, "identifiers") {
                if let Some(identifier_id) = str_field(identifier, "id") {
                    by_identifier.entry(identifier_id).or_insert(quantity);
                }
            }
        }
        QuantityIndex {
            by_record_id,
            by_identifier,
        }
    });
    index
        .by_record_id
        .get(id)
        .or_else(|| index.by_identifier.get(id))
        .copied()
}

/// Components of a dimension record in schema field order, with their values.
pub(crate) fn dimension_components(dimension: &Value) -> Vec<(&'static str, &Value)> {
    DIMENSION_COMPONENTS
        .iter()
        .filter_map(|key| {
            dimension
                .get(*key)
                .filter(|component| !component.is_null())
                .map(|component| (*key, component))
        })
        .collect()
}

/// The dimension record owning a dimension symbol id (`dim_L`, ...).
pub(crate) fn dimension_for_symbol(symbol_id: &str) -> Option<&'static Value> {
    dimension_index().by_symbol.get(symbol_id).copied()
}

pub(crate) fn unit_nist_id(unit: &Value) -> Option<&str> {
    array_field(unit, "identifiers")
        .iter()
        .find(|identifier| str_field(identifier, "type") == Some("nist"))
        .and_then(|identifier| str_field(identifier, "id"))
}

pub(crate) fn unit_en_name(unit: &Value) -> Option<&str> {
    array_field(unit, "names")
        .iter()
        .find(|name| str_field(name, "lang") == Some("en"))
        .and_then(|name| str_field(name, "value"))
}

pub(crate) fn prefix_nist_id(prefix: &Value) -> Option<&str> {
    array_field(prefix, "identifiers")
        .iter()
        .find(|identifier| str_field(identifier, "type") == Some("nist"))
        .and_then(|identifier| str_field(identifier, "id"))
}

pub(crate) fn prefix_en_name(prefix: &Value) -> Option<&str> {
    array_field(prefix, "names")
        .iter()
        .find(|name| str_field(name, "lang") == Some("en"))
        .and_then(|name| str_field(name, "value"))
}

/// The unit record's quantity with the data-declared primary flag, resolved to
/// its quantity record (`QuantityKind.primaryFor`).
pub(crate) fn primary_quantity_for(unit: &Value) -> Result<Option<&'static Value>, String> {
    let references = array_field(unit, "quantity_references");
    if references.is_empty() {
        return Ok(None);
    }
    let flagged: Vec<&Value> = references
        .iter()
        .filter(|reference| reference.get("primary").and_then(Value::as_bool) == Some(true))
        .collect();
    let chosen = if flagged.len() == 1 {
        flagged[0]
    } else if flagged.is_empty() {
        if references.len() > 1 {
            return Err(format!(
                "unit {} has {} quantity references and none is marked primary",
                unit_label(unit),
                references.len()
            ));
        }
        let sole = &references[0];
        if sole.get("primary").is_some_and(|value| !value.is_null()) {
            return Err(format!(
                "unit {} marks its only quantity reference primary: false",
                unit_label(unit)
            ));
        }
        sole
    } else {
        return Err(format!(
            "unit {} marks {} quantity references primary",
            unit_label(unit),
            flagged.len()
        ));
    };
    let id = str_field(chosen, "id").ok_or_else(|| {
        format!(
            "unit {} has a quantity reference without an id",
            unit_label(unit)
        )
    })?;
    if id.trim().is_empty() {
        return Err(format!("unknown quantity kind {id:?}"));
    }
    find_quantity_by_id(id)
        .map(Some)
        .ok_or_else(|| format!("unknown quantity kind {id:?}"))
}

fn unit_label(unit: &Value) -> String {
    let first = array_field(unit, "identifiers")
        .first()
        .and_then(|identifier| str_field(identifier, "id"));
    match first {
        Some(id) => format!("{id:?}"),
        None => "null".to_owned(),
    }
}

/// `unitDimensionId`: the unit's dimension reference, or its primary
/// quantity's dimension.
pub(crate) fn unit_dimension_id(unit: &Value) -> Result<Option<String>, String> {
    if let Some(reference) = unit
        .get("dimension_reference")
        .filter(|value| !value.is_null())
    {
        if let Some(id) = str_field(reference, "id") {
            return Ok(Some(id.to_owned()));
        }
    }
    Ok(primary_quantity_for(unit)?
        .and_then(|quantity| quantity.get("dimension_reference"))
        .filter(|value| !value.is_null())
        .and_then(|reference| str_field(reference, "id"))
        .map(str::to_owned))
}

/// JavaScript `String(number)` for the values the renderers produce.
pub(crate) fn js_number_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-Infinity".to_owned()
        } else {
            "Infinity".to_owned()
        };
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

/// `String(Math.round(value * 10) / 10).replace(/\.0$/, "")`.
pub(crate) fn js_float_display(value: f64) -> String {
    if !value.is_finite() {
        return js_number_string(value);
    }
    let rounded = ((value * 10.0) + 0.5).floor() / 10.0;
    let text = js_number_string(rounded);
    text.strip_suffix(".0").map(str::to_owned).unwrap_or(text)
}
