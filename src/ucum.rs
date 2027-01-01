//! UCUM interop (unitsml/unitsdb#190).
//!
//! [`to_ucum`] composes the UCUM code of an expression's resolved units and
//! prefixes from the `ucum` identifiers on their UnitsDB records (the
//! informative `ucum:...:code:<CODE>` reference stands in until a record
//! carries the identifier). [`from_ucum`] reads a UCUM code back into terms
//! through those same codes. Ported from unitsml-ruby `lib/unitsml/ucum.rb`
//! and unitsml-ts `src/ucum.ts`.
//!
//! A formula is a flat product of unit powers, so nested groups flatten.
//! Roots, fractional powers, dimensions and numeric factors have no UCUM
//! spelling and refuse.
use crate::{register, Error, Rational, UnitTerm};
use num_bigint::BigInt;
use num_traits::One;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use unitsdb_rs::{records, Collection};

/// Compose the UCUM code of an expression's terms, e.g. `kg.m.s-2` for
/// kg*m/s^2.
pub fn to_ucum(terms: &[UnitTerm]) -> Result<String, Error> {
    if terms.is_empty() {
        return Err(Error::Ucum(
            "[unitsml] Cannot express an empty expression in UCUM.".to_owned(),
        ));
    }
    let mut codes = Vec::with_capacity(terms.len());
    for term in terms {
        codes.push(term_code(term)?);
    }
    Ok(codes.join("."))
}

/// Compose the UCUM code of an AsciiUnits structural model.
pub fn to_ucum_model(model: &Value) -> Result<String, Error> {
    let mut terms = Vec::new();
    collect_model(model, &Rational::one(), 0, &mut terms)?;
    to_ucum(&terms)
}

/// Read a UCUM code into UnitsML terms (unit and prefix lookup spellings).
pub fn from_ucum(code: &str) -> Result<Vec<UnitTerm>, Error> {
    let text = code.trim();
    if text.is_empty() {
        return Err(Error::Ucum("[unitsml] Empty UCUM code.".to_owned()));
    }
    let symbols = symbol_tables();
    let mut terms = Vec::new();
    let mut invert = false;
    for token in separators(text) {
        match token {
            "." => invert = false,
            "/" => invert = true,
            atom_token => {
                let (atom, exponent) = split_atom(atom_token)?;
                let (prefix, unit) = symbols.resolve(&atom, text)?;
                let power = if invert { -exponent } else { exponent };
                terms.push(UnitTerm {
                    unit,
                    prefix,
                    power: Rational::from_integer(power),
                });
                invert = false;
            }
        }
    }
    if terms.is_empty() {
        return Err(Error::Ucum("[unitsml] Empty UCUM code.".to_owned()));
    }
    Ok(terms)
}

fn term_code(term: &UnitTerm) -> Result<String, Error> {
    let mut text = prefix_code(term.prefix.as_deref())?;
    text.push_str(&unit_code(&term.unit)?);
    let Some(exponent) = integer_exponent(term) else {
        return Err(Error::Ucum(format!(
            "[unitsml] UCUM exponents are integers: {} has power {}.",
            term.unit, term.power
        )));
    };
    if exponent.is_one() {
        Ok(text)
    } else {
        Ok(format!("{text}{exponent}"))
    }
}

fn integer_exponent(term: &UnitTerm) -> Option<BigInt> {
    term.power.is_integer().then(|| term.power.numer().clone())
}

fn unit_code(name: &str) -> Result<String, Error> {
    let code = register::find_unit(name).and_then(ucum_code);
    code.ok_or_else(|| Error::Ucum(format!("[unitsml] No UCUM code for the unit {name:?}.")))
}

fn prefix_code(name: Option<&str>) -> Result<String, Error> {
    let Some(name) = name else {
        return Ok(String::new());
    };
    let code = register::find_prefix(name).and_then(ucum_code);
    code.ok_or_else(|| Error::Ucum(format!("[unitsml] No UCUM code for the prefix {name:?}.")))
}

/// The UCUM code of a UnitsDB record: its `ucum` identifier, else the code
/// in its informative UCUM reference.
fn ucum_code(record: &Value) -> Option<String> {
    identifier_code(record).or_else(|| reference_code(record))
}

fn identifier_code(record: &Value) -> Option<String> {
    record
        .get("identifiers")?
        .as_array()?
        .iter()
        .find(|identifier| identifier.get("type").and_then(Value::as_str) == Some("ucum"))?
        .get("id")?
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn reference_code(record: &Value) -> Option<String> {
    let uri = record
        .get("references")?
        .as_array()?
        .iter()
        .find(|reference| reference.get("authority").and_then(Value::as_str) == Some("ucum"))?
        .get("uri")?
        .as_str()?;
    code_reference(uri)
}

/// The code of the informative reference `ucum:<path>:code:<code>`:
/// everything after the `code` path segment.
fn code_reference(uri: &str) -> Option<String> {
    let segments: Vec<&str> = uri.strip_prefix("ucum:")?.split(':').collect();
    let marker = segments.iter().position(|segment| *segment == "code")?;
    if marker < 1 || marker >= segments.len() - 1 || segments[..marker].iter().any(|s| s.is_empty())
    {
        return None;
    }
    Some(segments[marker + 1..].join(":"))
}

fn model_error(kind: &str) -> Error {
    Error::Ucum(format!(
        "[unitsml] Cannot express {kind} in UCUM: only products of unit powers have a UCUM code."
    ))
}

fn collect_model(
    node: &Value,
    exponent: &Rational,
    depth: usize,
    terms: &mut Vec<UnitTerm>,
) -> Result<(), Error> {
    if depth >= 128 || terms.len() >= 256 {
        return Err(Error::ResourceLimit);
    }
    let Some(fields) = node.as_object() else {
        return Err(model_error("node"));
    };
    if let Some(unit) = node["unitName"].as_str() {
        if fields
            .keys()
            .any(|key| !matches!(key.as_str(), "unitName" | "prefix" | "powerNumerator"))
        {
            return Err(model_error("unit"));
        }
        let prefix = fields
            .get("prefix")
            .map(|prefix| {
                prefix["prefixName"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| model_error("prefix"))
            })
            .transpose()?;
        let power = fields
            .get("powerNumerator")
            .map(|power| {
                let value = power["value"]
                    .as_str()
                    .ok_or_else(|| model_error("power"))?;
                crate::rational(value)
            })
            .transpose()?
            .unwrap_or_else(Rational::one);
        terms.push(UnitTerm {
            unit: unit.to_owned(),
            prefix,
            power: exponent * power,
        });
        return Ok(());
    }
    if node.get("dimensionName").is_some() {
        return Err(model_error("Dimension"));
    }
    if fields.len() == 3 && node["open"] == "(" && node["close"] == ")" {
        return collect_model(&node["value"], exponent, depth + 1, terms);
    }
    if fields.len() != 1 {
        return Err(model_error("node"));
    }
    match &node["value"] {
        Value::Array(children) if !children.is_empty() => {
            let mut signed = exponent.clone();
            let mut pending_operator = true;
            for child in children {
                match child["text"].as_str() {
                    Some(symbol)
                        if !pending_operator
                            && child.as_object().is_some_and(|obj| obj.len() == 1) =>
                    {
                        match symbol {
                            "/" | "//" => signed = -signed,
                            "*" => {}
                            spaces
                                if !spaces.is_empty()
                                    && spaces.chars().all(char::is_whitespace) => {}
                            _ => return Err(model_error("extender")),
                        }
                        pending_operator = true;
                    }
                    Some(_) => return Err(model_error("extender")),
                    None => {
                        collect_model(child, &signed, depth + 1, terms)?;
                        pending_operator = false;
                    }
                }
            }
            if pending_operator {
                return Err(model_error("node"));
            }
            Ok(())
        }
        // A single object-valued field is the parser's Sqrt node.
        Value::Object(_) => Err(model_error("Sqrt")),
        _ => Err(model_error("Number")),
    }
}

/// Split a UCUM code into atoms and the `.` / `/` separators.
fn separators(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = 0;
    for (index, ch) in text.char_indices() {
        if ch == '.' || ch == '/' {
            if index > start {
                tokens.push(&text[start..index]);
            }
            tokens.push(&text[index..index + 1]);
            start = index + ch.len_utf8();
        }
    }
    if start < text.len() {
        tokens.push(&text[start..]);
    }
    tokens
}

fn unexpected_atom(token: &str) -> Error {
    Error::Ucum(format!("[unitsml] Unexpected UCUM atom {token:?}."))
}

/// "km" -> ("km", 1); "s-2" -> ("s", -2); "[degF]2" -> ("[degF]", 2).
fn split_atom(token: &str) -> Result<(String, BigInt), Error> {
    if !token.starts_with('[') {
        let Some(start) = exponent_start(token) else {
            return Ok((token.to_owned(), BigInt::one()));
        };
        let exponent = parse_exponent(&token[start..]).ok_or_else(|| unexpected_atom(token))?;
        return Ok((token[..start].to_owned(), exponent));
    }
    let Some(close) = token.find(']') else {
        return Err(Error::Ucum(format!(
            "[unitsml] Unterminated UCUM atom {token:?}."
        )));
    };
    let atom = token[..=close].to_owned();
    let rest = &token[close + 1..];
    if rest.is_empty() {
        return Ok((atom, BigInt::one()));
    }
    let exponent = parse_exponent(rest).ok_or_else(|| unexpected_atom(token))?;
    Ok((atom, exponent))
}

/// The index where a trailing signed-integer exponent starts in the token
/// ("s-2" -> 1), or `None` when it carries none; the atom before it is always
/// non-empty. Scanned backwards, so the work is linear in the token length.
fn exponent_start(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    let mut digits = bytes.len();
    while digits > 0 && bytes[digits - 1].is_ascii_digit() {
        digits -= 1;
    }
    if digits == bytes.len() {
        return None;
    }
    if digits == 0 {
        // A token made only of digits still has a one-character atom before
        // its exponent ("99" is the atom "9" to the power 9).
        return (bytes.len() > 1).then_some(1);
    }
    let signed = digits - 1;
    if signed >= 1 && (bytes[signed] == b'+' || bytes[signed] == b'-') {
        Some(signed)
    } else {
        Some(digits)
    }
}

fn parse_exponent(text: &str) -> Option<BigInt> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let magnitude = BigInt::parse_bytes(digits.as_bytes(), 10)?;
    Some(if text.starts_with('-') {
        -magnitude
    } else {
        magnitude
    })
}

/// UCUM code to UnitsML symbol spellings, built once from the bundled
/// UnitsDB dataset and reused by every `from_ucum` call.
struct SymbolTables {
    units: BTreeMap<String, String>,
    /// Prefix code → symbol, sorted longest code first so a longer prefix
    /// wins over a shorter one.
    prefixes: Vec<(String, String)>,
}

impl SymbolTables {
    fn load() -> Self {
        let mut units = BTreeMap::new();
        for record in records(Collection::Units) {
            if let (Some(code), Some(symbol)) = (ucum_code(record), first_symbol(record, "id")) {
                units.insert(code, symbol.to_owned());
            }
        }
        let mut by_code = BTreeMap::new();
        for record in records(Collection::Prefixes) {
            if let (Some(code), Some(symbol)) = (ucum_code(record), first_symbol(record, "ascii")) {
                by_code.insert(code, symbol.to_owned());
            }
        }
        let mut prefixes: Vec<(String, String)> = by_code.into_iter().collect();
        prefixes.sort_by(|left, right| {
            right
                .0
                .len()
                .cmp(&left.0.len())
                .then_with(|| left.0.cmp(&right.0))
        });
        Self { units, prefixes }
    }

    /// The UnitsML spelling of a UCUM atom: the unit's code, or a prefix code
    /// followed by a unit code ("km", "MHz", "k[degF]").
    fn resolve(&self, atom: &str, code: &str) -> Result<(Option<String>, String), Error> {
        if let Some(unit) = self.units.get(atom) {
            return Ok((None, unit.clone()));
        }
        for (prefix, symbol) in &self.prefixes {
            if atom.len() > prefix.len() && atom.starts_with(prefix.as_str()) {
                if let Some(unit) = self.units.get(&atom[prefix.len()..]) {
                    return Ok((Some(symbol.clone()), unit.clone()));
                }
            }
        }
        Err(Error::Ucum(format!(
            "[unitsml] Unknown UCUM unit {atom:?} in {code:?}."
        )))
    }
}

fn symbol_tables() -> &'static SymbolTables {
    static SYMBOL_TABLES: OnceLock<SymbolTables> = OnceLock::new();
    SYMBOL_TABLES.get_or_init(SymbolTables::load)
}

fn first_symbol<'a>(record: &'a Value, field: &str) -> Option<&'a str> {
    record
        .get("symbols")?
        .as_array()?
        .first()?
        .get(field)?
        .as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exponent_scanning_matches_the_reference_cases() {
        assert_eq!(split_atom("km").unwrap().0, "km");
        assert_eq!(
            split_atom("s-2").unwrap(),
            ("s".to_owned(), BigInt::from(-2))
        );
        assert_eq!(split_atom("s2").unwrap(), ("s".to_owned(), BigInt::from(2)));
        assert_eq!(
            split_atom("[degF]2").unwrap(),
            ("[degF]".to_owned(), BigInt::from(2))
        );
        assert_eq!(split_atom("99").unwrap(), ("9".to_owned(), BigInt::from(9)));
        assert_eq!(split_atom("9").unwrap(), ("9".to_owned(), BigInt::one()));
        assert!(split_atom("[degF").is_err());
        assert!(split_atom("[degF]x").is_err());
    }

    #[test]
    fn reference_codes_take_the_code_path_segment() {
        assert_eq!(code_reference("ucum:prefix:code:d"), Some("d".to_owned()));
        assert_eq!(
            code_reference("ucum:unit:si:code:Cel"),
            Some("Cel".to_owned())
        );
        assert_eq!(
            code_reference("ucum:base-unit:code:C"),
            Some("C".to_owned())
        );
        assert_eq!(code_reference("http://example.com"), None);
        assert_eq!(code_reference("ucum:code:x"), None);
        assert_eq!(code_reference("ucum:unit:code:"), Some(String::new()));
        assert_eq!(code_reference("ucum:unit::code:x"), None);
    }
}
