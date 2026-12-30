//! UnitsDB lookups the renderers use, over the bundled unitsdb-rs dataset.
//!
//! The lookup orders mirror unitsdb-ts (itself a port of unitsml-ruby's
//! database access): symbol maps are built historic-first then in dataset
//! order with later writes winning, identifier maps keep the first record, and
//! a record's dimension components follow the schema's field order.

use serde_json::Value;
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
    let mut found = None;
    for historic in [true, false] {
        for unit in records(Collection::Units) {
            let is_historic = unit.get("status").and_then(Value::as_str) == Some("historic");
            if is_historic != historic {
                continue;
            }
            for symbol in array_field(unit, "symbols") {
                if str_field(symbol, "id") == Some(id) {
                    found = Some(unit);
                }
            }
        }
    }
    found
}

/// `unitsdb.findUnitById`: first record carrying the identifier wins.
pub(crate) fn find_unit_by_id(id: &str) -> Option<&'static Value> {
    records(Collection::Units).iter().find(|unit| {
        array_field(unit, "identifiers")
            .iter()
            .any(|identifier| str_field(identifier, "id") == Some(id))
    })
}

/// `unitsdb.findPrefixBySymbolName`: later records win on the ASCII symbol.
pub(crate) fn find_prefix_by_symbol_name(ascii: &str) -> Option<&'static Value> {
    let mut found = None;
    for prefix in records(Collection::Prefixes) {
        for symbol in array_field(prefix, "symbols") {
            if let Some(name) = str_field(symbol, "ascii") {
                if !name.is_empty() && name == ascii {
                    found = Some(prefix);
                }
            }
        }
    }
    found
}

/// `unitsdb.findPrefixById`: first record carrying the identifier wins.
pub(crate) fn find_prefix_by_id(id: &str) -> Option<&'static Value> {
    records(Collection::Prefixes).iter().find(|prefix| {
        array_field(prefix, "identifiers")
            .iter()
            .any(|identifier| str_field(identifier, "id") == Some(id))
    })
}

/// `unitsdb.prefixSymbolNames`: distinct ASCII prefix symbols in insertion
/// order, sorted stably by length (shortest first).
pub(crate) fn prefix_symbol_names() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for prefix in records(Collection::Prefixes) {
        for symbol in array_field(prefix, "symbols") {
            if let Some(name) = str_field(symbol, "ascii") {
                if !name.is_empty() && !names.iter().any(|seen| seen == name) {
                    names.push(name.to_owned());
                }
            }
        }
    }
    names.sort_by_key(String::len);
    names
}

/// `unitsdb.findDimensionById`.
pub(crate) fn find_dimension_by_id(id: &str) -> Option<&'static Value> {
    records(Collection::Dimensions)
        .iter()
        .find(|dimension| str_field(dimension, "id") == Some(id))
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
    records(Collection::Dimensions)
        .iter()
        .find(|dimension| dimension_vector(dimension) == vector)
}

/// `unitsdb.findQuantityById`: by record id, then by identifier, first wins.
pub(crate) fn find_quantity_by_id(id: &str) -> Option<&'static Value> {
    let quantities = records(Collection::Quantities);
    if let Some(quantity) = quantities
        .iter()
        .find(|quantity| str_field(quantity, "id") == Some(id))
    {
        return Some(quantity);
    }
    quantities.iter().find(|quantity| {
        array_field(quantity, "identifiers")
            .iter()
            .any(|identifier| str_field(identifier, "id") == Some(id))
    })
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
    records(Collection::Dimensions).iter().find(|dimension| {
        dimension_components(dimension)
            .iter()
            .any(|(_, component)| {
                array_field(component, "symbols")
                    .iter()
                    .any(|symbol| str_field(symbol, "id") == Some(symbol_id))
            })
    })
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
