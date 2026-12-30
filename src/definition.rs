//! UnitsML 1.0 conversion definitions.
//!
//! A UnitsML conversion element relates a unit to its `initialUnit`:
//!
//! - `Float64ConversionFrom` is the exact linear equation
//!   `y = d + ((b / c) (x + a))` forward and
//!   `x = (c / b) (y - d) - a` inverse, with lexical decimal attributes
//!   preserved verbatim and the XSD defaults `a = 0`, `b = 1`, `c = 1`,
//!   `d = 0` applied where an attribute is absent.
//! - `SpecialConversionFrom` and `WSDLConversionFrom` are refused, never
//!   approximated.
//!
//! Ported from unitsml-ruby `Unitsml::Conversion::Definition` and
//! unitsml-ts `src/conversion.ts`. Exact rational arithmetic throughout.
use crate::register;
use crate::{rational, Error, Rational};
use num_traits::{One, Signed, Zero};
use roxmltree::Document;
use serde_json::Value;
use std::collections::BTreeMap;
use unitsdb_rs::{find, Lookup};

/// Caller-supplied document-local units: a `#fragment` without its `#` to
/// any value the caller can resolve, consulted before the register.
pub type DocumentUnits = BTreeMap<String, Value>;

/// The UnitsML conversion element kind.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ConversionKind {
    Float64,
    Special,
    Wsdl,
}

impl ConversionKind {
    /// The element local name as written in UnitsML XML.
    pub fn element_name(self) -> &'static str {
        match self {
            Self::Float64 => "Float64ConversionFrom",
            Self::Special => "SpecialConversionFrom",
            Self::Wsdl => "WSDLConversionFrom",
        }
    }
}

fn conversion_kind(name: &str) -> Option<ConversionKind> {
    match name {
        "Float64ConversionFrom" => Some(ConversionKind::Float64),
        "SpecialConversionFrom" => Some(ConversionKind::Special),
        "WSDLConversionFrom" => Some(ConversionKind::Wsdl),
        _ => None,
    }
}

/// The lexical attributes of one conversion element. Decimal attributes stay
/// strings ("273.15" never becomes a double).
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ConversionModel {
    pub kind: ConversionKind,
    pub id: Option<String>,
    pub initial_unit: Option<String>,
    pub initial_addend: Option<String>,
    pub multiplicand: Option<String>,
    pub divisor: Option<String>,
    pub final_addend: Option<String>,
    pub exact: Option<bool>,
}

impl ConversionModel {
    /// The lexical decimal attribute with the XSD default applied:
    /// `initial_addend` 0, `multiplicand` 1, `divisor` 1, `final_addend` 0.
    /// Accepts the snake_case and XML attribute names; `None` for any other
    /// name.
    pub fn lexical_decimal(&self, name: &str) -> Option<&str> {
        match name {
            "initial_addend" | "initialAddend" => {
                Some(self.initial_addend.as_deref().unwrap_or("0"))
            }
            "multiplicand" => Some(self.multiplicand.as_deref().unwrap_or("1")),
            "divisor" => Some(self.divisor.as_deref().unwrap_or("1")),
            "final_addend" | "finalAddend" => Some(self.final_addend.as_deref().unwrap_or("0")),
            _ => None,
        }
    }
}

/// Read the first UnitsML conversion element (`Float64ConversionFrom`,
/// `SpecialConversionFrom`, or `WSDLConversionFrom`) from XML — a bare
/// element or one nested in a `Unit`/`Conversions` document.
pub fn parse_conversion_xml(xml: &str) -> Result<ConversionModel, Error> {
    let document = Document::parse(xml).map_err(|error| {
        Error::Conversion(format!("invalid conversion definition XML: {error}"))
    })?;
    let element = document
        .descendants()
        .find(|node| node.is_element() && conversion_kind(node.tag_name().name()).is_some())
        .ok_or_else(|| {
            Error::Conversion("no UnitsML conversion element in the given XML".to_owned())
        })?;
    let kind = conversion_kind(element.tag_name().name()).expect("matched conversion element");
    // attribute() matches the local name, so `xml:id` and `id` both resolve.
    let attribute = |name: &str| element.attribute(name).map(str::to_owned);
    let id = attribute("id");
    let initial_unit = attribute("initialUnit");
    if kind != ConversionKind::Float64 {
        return Ok(ConversionModel {
            kind,
            id,
            initial_unit,
            initial_addend: None,
            multiplicand: None,
            divisor: None,
            final_addend: None,
            exact: None,
        });
    }
    // The reference model casts true/t/1/y/yes (in any case) to true and
    // leaves any other spelling not exact.
    let exact = attribute("exact").map(|raw| {
        matches!(
            raw.to_ascii_lowercase().as_str(),
            "true" | "t" | "1" | "y" | "yes"
        )
    });
    Ok(ConversionModel {
        kind,
        id,
        initial_unit,
        initial_addend: attribute("initialAddend"),
        multiplicand: attribute("multiplicand"),
        divisor: attribute("divisor"),
        final_addend: attribute("finalAddend"),
        exact,
    })
}

/// Ruby `String#inspect` for the identifiers the refusal messages quote.
fn inspect(value: Option<&str>) -> String {
    match value {
        Some(text) => format!("{text:?}"),
        None => "nil".to_owned(),
    }
}

/// A parsed conversion definition together with the caller's document-local
/// units. Only `Float64ConversionFrom` is executable; the other kinds are
/// refused when building the definition.
#[derive(Debug, Clone)]
pub struct Definition {
    model: ConversionModel,
    document_units: DocumentUnits,
}

impl Definition {
    /// Wrap a parsed model. `SpecialConversionFrom` and `WSDLConversionFrom`
    /// refuse as non-executable.
    pub fn from_model(
        model: ConversionModel,
        document_units: DocumentUnits,
    ) -> Result<Self, Error> {
        match model.kind {
            ConversionKind::Float64 => Ok(Self {
                model,
                document_units,
            }),
            ConversionKind::Special => Err(Error::Conversion(format!(
                "SpecialConversionFrom {} is not executable: non-linear conversions have no linear approximation",
                inspect(model.id.as_deref())
            ))),
            ConversionKind::Wsdl => Err(Error::Conversion(format!(
                "WSDLConversionFrom {} is not executable: remote conversions are not evaluated",
                inspect(model.id.as_deref())
            ))),
        }
    }

    /// Parse a conversion element from XML and wrap it.
    pub fn from_xml(xml: &str, document_units: DocumentUnits) -> Result<Self, Error> {
        Self::from_model(parse_conversion_xml(xml)?, document_units)
    }

    pub fn model(&self) -> &ConversionModel {
        &self.model
    }

    /// Whether the model is exact (`true`, `t`, `1`, `y`, or `yes`; absent
    /// and any other spelling is not exact).
    pub fn exact(&self) -> bool {
        self.model.exact == Some(true)
    }

    /// The linear coefficients `(a, b, c, d)` as exact rationals. As in the
    /// reference, surrounding whitespace in a lexical decimal is ignored.
    pub fn coefficients(&self) -> Result<(Rational, Rational, Rational, Rational), Error> {
        let lexical = |name| {
            rational(
                self.model
                    .lexical_decimal(name)
                    .expect("known lexical decimal attribute")
                    .trim(),
            )
        };
        Ok((
            lexical("initial_addend")?,
            lexical("multiplicand")?,
            lexical("divisor")?,
            lexical("final_addend")?,
        ))
    }

    /// Forward: the initial unit's value into this unit,
    /// `y = d + ((b / c) (x + a))`.
    pub fn forward(&self, value: &Rational) -> Result<Rational, Error> {
        let (a, b, c, d) = self.coefficients()?;
        let ratio = quotient(&b, &c, "divisor")?;
        Ok(&d + &ratio * (value + &a))
    }

    /// Inverse: from this unit back to the initial unit,
    /// `x = (c / b) (y - d) - a`.
    pub fn inverse(&self, value: &Rational) -> Result<Rational, Error> {
        let (a, b, c, d) = self.coefficients()?;
        let ratio = quotient(&c, &b, "multiplicand")?;
        Ok(&ratio * (value - &d) - &a)
    }

    fn initial_unit_uri(&self) -> &str {
        self.model.initial_unit.as_deref().unwrap_or("")
    }

    /// The initial unit's `#fragment` without its `#`, or the URI as given.
    pub fn initial_unit_id(&self) -> &str {
        let uri = self.initial_unit_uri();
        uri.strip_prefix('#').unwrap_or(uri)
    }

    /// The initial unit's register record. Fragment (and IRDI/URI-reference)
    /// forms resolve through their fragment; plain URIs through the
    /// register's reference index. An unresolvable URI refuses with a typed
    /// error naming it.
    pub fn initial_unit_record(&self) -> Result<&'static Value, Error> {
        let uri = self.initial_unit_uri();
        let record = if let Some((_, fragment)) = uri.split_once('#') {
            find(Lookup::UnitId, fragment)
        } else if uri.starts_with("http") {
            find(Lookup::UnitUri, uri)
        } else {
            find(Lookup::UnitId, uri)
        };
        record.ok_or_else(|| {
            Error::Conversion(format!(
                "unresolvable initialUnit {}: not found in the register",
                inspect(Some(uri))
            ))
        })
    }

    /// Document-local units first, the register second.
    pub fn resolve_initial_unit(&self) -> Result<ResolvedInitialUnit<'_>, Error> {
        let uri = self.initial_unit_uri();
        if let Some(fragment) = uri.strip_prefix('#') {
            if let Some(value) = self.document_units.get(fragment) {
                return Ok(ResolvedInitialUnit::Document(value));
            }
        }
        Ok(ResolvedInitialUnit::Register(self.initial_unit_record()?))
    }
}

/// The result of resolving a definition's `initialUnit`.
#[derive(Debug)]
pub enum ResolvedInitialUnit<'a> {
    /// A document-local unit supplied by the caller (the value is echoed).
    Document(&'a Value),
    /// A register record from the pinned UnitsDB data.
    Register(&'static Value),
}

fn quotient(numerator: &Rational, denominator: &Rational, field: &str) -> Result<Rational, Error> {
    if denominator.is_zero() {
        return Err(Error::Conversion(format!(
            "conversion definition {field} is zero"
        )));
    }
    Ok(numerator / denominator)
}

/// Definitions keyed by unit identifier or symbol, as caller-supplied
/// conversion overrides on a `Register`.
#[derive(Debug, Clone, Default)]
pub struct Definitions {
    entries: BTreeMap<String, Definition>,
}

impl Definitions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: impl Into<String>, definition: Definition) -> Option<Definition> {
        self.entries.insert(key.into(), definition)
    }

    pub fn get(&self, key: &str) -> Option<&Definition> {
        self.entries.get(key)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The definition for a register record, matched by its identifier ids
    /// then symbol ids in record order (unitsml-ruby
    /// `Conversion.definition_for`).
    pub(crate) fn for_record(&self, record: &Value) -> Option<&Definition> {
        for field in ["identifiers", "symbols"] {
            let Some(items) = record.get(field).and_then(Value::as_array) else {
                continue;
            };
            for item in items {
                let Some(id) = item.get("id").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(definition) = self.entries.get(id) {
                    return Some(definition);
                }
            }
        }
        None
    }
}

/// `(factor, offset)` of a definition at a unit power, as unitsml-ruby
/// `Conversion.definition_result` computes it, including the agreement
/// check against canonical data.
pub(crate) fn definition_result(
    definition: &Definition,
    power: &Rational,
    record: &'static Value,
) -> Result<(Rational, Rational), Error> {
    let (a, b, c, d) = definition.coefficients()?;
    if (!a.is_zero() || !d.is_zero()) && !power.is_one() {
        return Err(Error::Conversion(format!(
            "affine unit raised to power {power}"
        )));
    }
    let ratio = quotient(&c, &b, "multiplicand")?;
    let factor = register::pow_exact(&ratio, power)?;
    let offset = if a.is_zero() && d.is_zero() {
        Rational::zero()
    } else {
        -(&ratio * &d) - &a
    };
    let initial = definition.initial_unit_record()?;
    let (initial_factor, initial_offset) = register::record_factor(initial)?;
    let computed = (
        &initial_factor * &factor,
        &initial_offset * &factor + &offset,
    );
    agree(record, definition, power, &computed)?;
    Ok(computed)
}

/// A definition and the register's canonical data describing the same unit
/// must agree within the importer's 1e-9 relative tolerance. Both are taken
/// at the same power (unitsml-ruby `Conversion#agree!`): a canonical
/// conversion with a non-zero offset exists only at power 1.
fn agree(
    record: &'static Value,
    definition: &Definition,
    power: &Rational,
    computed: &(Rational, Rational),
) -> Result<(), Error> {
    let Some((canonical_factor, canonical_offset)) = register::canonical(record)? else {
        return Ok(());
    };
    if !canonical_offset.is_zero() && !power.is_one() {
        return Err(Error::Conversion(format!(
            "affine unit raised to power {power}"
        )));
    }
    let factor = register::pow_exact(&canonical_factor, power)?;
    let offset = canonical_offset;
    let tolerance = Rational::from_integer(1_000_000_000.into());
    let agreed = [(&factor, &computed.0), (&offset, &computed.1)]
        .into_iter()
        .all(|(ours, theirs)| {
            let delta = (ours - theirs).abs();
            delta.is_zero() || delta <= ours.abs() / &tolerance
        });
    if agreed {
        return Ok(());
    }
    let symbol = record
        .get("symbols")
        .and_then(Value::as_array)
        .and_then(|symbols| symbols.first())
        .and_then(|symbol| symbol.get("id"))
        .and_then(Value::as_str);
    Err(Error::Conversion(format!(
        "conversion definition {} disagrees with canonical data for {}: canonical ({}, {}) vs definition ({}, {})",
        inspect(definition.model.id.as_deref()),
        inspect(symbol),
        factor,
        offset,
        computed.0,
        computed.1
    )))
}

/// `(factor, offset)` for a unit term carrying a definition, including the
/// prefix and the fractional-power path of unitsml-ruby
/// `Conversion.unit_result`.
pub(crate) fn definition_term(
    definition: &Definition,
    power: &Rational,
    prefix: &Rational,
    record: &'static Value,
) -> Result<(Rational, Rational), Error> {
    if !power.is_integer() {
        let (factor, offset) = definition_result(definition, &Rational::one(), record)?;
        if !offset.is_zero() {
            return Err(Error::Conversion(format!(
                "affine unit raised to power {power}"
            )));
        }
        return Ok((register::pow_exact(&(&factor * prefix), power)?, offset));
    }
    let (factor, offset) = definition_result(definition, power, record)?;
    Ok((factor * register::pow_exact(prefix, power)?, offset))
}
