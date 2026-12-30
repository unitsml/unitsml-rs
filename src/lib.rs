//! Exact quantity operations over structural unit operands and the UnitsDB register.
mod asciiunits;
#[cfg(feature = "cli")]
pub mod cli;
pub mod definition;
pub mod equivalency;
mod ffi;
mod kind;
#[cfg(feature = "localization")]
pub mod localization;
mod logarithmic;
mod register;
#[cfg(feature = "render")]
pub mod render;
mod ucum;
mod wire;

pub use asciiunits::terms_from_asciiunits;
pub use definition::{Definition, Definitions, ResolvedInitialUnit};
pub use kind::{combine_kinds, KindError, QuantityKind};

pub use num_rational::BigRational as Rational;
pub use register::{Register, Registration};
#[cfg(feature = "render")]
pub use render::{
    normalize_expression, render_model, split_input, RenderError, RenderExtras, RenderFormat,
    RenderOptions,
};
pub use ucum::{from_ucum, to_ucum, to_ucum_model};
pub use wire::{decode_definitions, decode_register, evaluate_json, WireError};

use num_bigint::BigInt;
use num_traits::{One, Zero};
use std::{cmp::Ordering, collections::BTreeMap, fmt};

pub type Dimensions = BTreeMap<String, Rational>;

/// The crate version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The UnitsDB data release tag bundled by the pinned `unitsdb-rs` dataset.
pub fn unitsdb_data_version() -> Option<&'static str> {
    unitsdb_rs::provenance()
        .pointer("/data/tag")
        .and_then(serde_json::Value::as_str)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Scale {
    Ratio,
    Interval,
    Difference,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum Error {
    UnsupportedOperand,
    UnknownUnit(String),
    UnknownPrefix(String),
    MissingConversion(String),
    InvalidRegister(String),
    InconsistentDimensions(String),
    UnsupportedScale(String),
    ScaleOperation {
        scale: Scale,
        operation: &'static str,
    },
    DimensionMismatch,
    AffineComposition,
    InexactPower,
    /// A named equivalence does not exist.
    UnknownEquivalence(String),
    /// An equivalence cannot classify one of the operand dimensions.
    UnclassifiableDimension {
        source: Option<String>,
        target: Option<String>,
    },
    /// The named equivalence does not relate the two dimension classes.
    EquivalenceMismatch {
        equivalence: String,
        source: String,
        target: String,
    },
    /// The named equivalence applies to absolute quantities only.
    EquivalenceDifference(String),
    /// A conversion relation the register declares cannot be evaluated.
    Conversion(String),
    /// An expression cannot be written in UCUM, or a UCUM code cannot be read.
    Ucum(String),
    InvalidNumber(String),
    ResourceLimit,
    DivisionByZero,
}

impl Error {
    pub fn result_class(&self) -> &'static str {
        if *self == Self::DivisionByZero {
            "indeterminate"
        } else {
            "error"
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownEquivalence(name) => write!(
                f,
                "unknown equivalence {name:?}; known: {}",
                equivalency::NAMES.join(", ")
            ),
            Self::UnclassifiableDimension { source, target } => write!(
                f,
                "equivalence cannot classify the dimensions {source:?} and {target:?}"
            ),
            Self::EquivalenceMismatch {
                equivalence,
                source,
                target,
            } => write!(
                f,
                "{equivalence} equivalence does not relate {source} and {target}"
            ),
            Self::EquivalenceDifference(equivalence) => write!(
                f,
                "the {equivalence} equivalence applies to absolute quantities, not differences"
            ),
            Self::Conversion(detail) | Self::Ucum(detail) => f.write_str(detail),
            other => write!(f, "{other:?}"),
        }
    }
}

impl std::error::Error for Error {}

/// Parse an exact decimal, integer, or numerator/denominator ratio.
pub fn rational(text: &str) -> Result<Rational, Error> {
    if text.len() > 8192 {
        return Err(Error::ResourceLimit);
    }
    let invalid = || Error::InvalidNumber(text.to_owned());
    if let Some((numerator, denominator)) = text.split_once('/') {
        let numerator = integer(numerator).ok_or_else(invalid)?;
        let denominator = integer(denominator).ok_or_else(invalid)?;
        if denominator.is_zero() {
            return Err(invalid());
        }
        return Ok(Rational::new(numerator, denominator));
    }
    let (decimal, exponent) = match text.split_once(['e', 'E']) {
        Some((decimal, exponent)) => (decimal, exponent.parse::<i32>().map_err(|_| invalid())?),
        None => (text, 0),
    };
    let unsigned = decimal.strip_prefix(['+', '-']).unwrap_or(decimal);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let digits = format!("{whole}{fraction}");
    let mut numerator = integer(&digits).ok_or_else(invalid)?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid());
    }
    if decimal.starts_with('-') {
        numerator = -numerator;
    }
    let shift = i64::from(exponent) - fraction.len() as i64;
    if shift.unsigned_abs() > 8192 {
        return Err(Error::ResourceLimit);
    }
    let power = BigInt::from(10).pow(shift.unsigned_abs() as u32);
    Ok(if shift < 0 {
        Rational::new(numerator, power)
    } else {
        Rational::from_integer(numerator * power)
    })
}

fn integer(text: &str) -> Option<BigInt> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// An already parsed leaf. IDs and unambiguous UnitsDB lookup spellings are accepted.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct UnitTerm {
    pub unit: String,
    pub prefix: Option<String>,
    pub power: Rational,
}

impl UnitTerm {
    pub fn new(unit: impl Into<String>) -> Self {
        Self {
            unit: unit.into(),
            prefix: None,
            power: Rational::one(),
        }
    }
}

/// Unit identity as registered by UnitsDB, independent of its conversion data.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct IdentifiedUnit {
    terms: Vec<UnitTerm>,
}

impl IdentifiedUnit {
    pub fn terms(&self) -> &[UnitTerm] {
        &self.terms
    }
}

/// A magnitude with known unit identities. Resolve conversion metadata before
/// doing dimensional or scale-aware arithmetic.
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct IdentifiedQuantity {
    magnitude: Rational,
    unit: IdentifiedUnit,
}

impl IdentifiedQuantity {
    pub fn new(magnitude: Rational, unit: IdentifiedUnit) -> Self {
        Self { magnitude, unit }
    }

    pub fn magnitude(&self) -> &Rational {
        &self.magnitude
    }

    pub fn unit(&self) -> &IdentifiedUnit {
        &self.unit
    }

    pub fn with_conversions(&self, register: &Register) -> Result<Quantity, Error> {
        Ok(Quantity::new(
            self.magnitude.clone(),
            register.resolve_identified(&self.unit)?,
        ))
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Unit {
    terms: Vec<UnitTerm>,
    dimensions: Dimensions,
    factor: Rational,
    offset: Rational,
    scale: Scale,
}

impl Unit {
    pub fn terms(&self) -> &[UnitTerm] {
        &self.terms
    }

    pub fn dimensions(&self) -> &Dimensions {
        &self.dimensions
    }

    pub fn scale(&self) -> Scale {
        self.scale
    }

    /// Match an exact nonempty dimension vector against the UnitsDB catalog.
    pub fn dimension_id(&self) -> Option<&'static str> {
        register::dimension_id(&self.dimensions)
    }

    pub fn factor(&self) -> &Rational {
        &self.factor
    }

    pub fn offset(&self) -> &Rational {
        &self.offset
    }

    fn identity() -> Self {
        Self {
            terms: Vec::new(),
            dimensions: Dimensions::new(),
            factor: Rational::one(),
            offset: Rational::zero(),
            scale: Scale::Ratio,
        }
    }

    fn combine(&self, other: &Self, divide: bool) -> Self {
        let mut dimensions = self.dimensions.clone();
        for (name, power) in &other.dimensions {
            *dimensions.entry(name.clone()).or_default() +=
                if divide { -power } else { power.clone() };
        }
        dimensions.retain(|_, power| !power.is_zero());
        let factor = if divide {
            &self.factor / &other.factor
        } else {
            &self.factor * &other.factor
        };
        let mut powers = BTreeMap::<_, Rational>::new();
        for (terms, inverse) in [(&self.terms, false), (&other.terms, divide)] {
            for term in terms {
                *powers
                    .entry((term.unit.clone(), term.prefix.clone()))
                    .or_default() += if inverse {
                    -&term.power
                } else {
                    term.power.clone()
                };
            }
        }
        let terms = powers
            .into_iter()
            .filter_map(|((unit, prefix), power)| {
                (!power.is_zero()).then_some(UnitTerm {
                    unit,
                    prefix,
                    power,
                })
            })
            .collect();
        Self {
            terms,
            dimensions,
            factor,
            ..Self::identity()
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Quantity {
    magnitude: Rational,
    unit: Unit,
    scale: Scale,
}

impl Quantity {
    pub fn new(magnitude: Rational, unit: Unit) -> Self {
        let scale = unit.scale;
        Self {
            magnitude,
            unit,
            scale,
        }
    }

    pub fn scalar(magnitude: Rational) -> Self {
        Self::new(magnitude, Unit::identity())
    }

    pub fn difference(magnitude: Rational, unit: Unit) -> Self {
        Self {
            magnitude,
            unit,
            scale: Scale::Difference,
        }
    }

    pub fn magnitude(&self) -> &Rational {
        &self.magnitude
    }

    pub fn unit(&self) -> &Unit {
        &self.unit
    }

    pub fn scale(&self) -> Scale {
        self.scale
    }

    pub fn canonical_magnitude(&self) -> Rational {
        let value = &self.magnitude * &self.unit.factor;
        if self.scale == Scale::Difference {
            value
        } else {
            value + &self.unit.offset
        }
    }

    pub fn convert(&self, unit: &Unit) -> Result<Self, Error> {
        self.check_dimensions(unit)?;
        let source = logarithmic::level_unit(&self.unit)?;
        let target = logarithmic::level_unit(unit)?;
        if source.is_some() || target.is_some() {
            return self.logarithmic_convert(unit, source.as_ref(), target.as_ref());
        }
        self.plain_convert(unit)
    }

    /// Convert across dimensions through a named physical equivalence. An
    /// equivalence is ignored when the dimensions already match (a plain
    /// conversion), and refused for a difference operand.
    pub fn convert_with_equivalence(&self, unit: &Unit, equivalence: &str) -> Result<Self, Error> {
        let equivalence = equivalency::resolve(equivalence)?;
        if self.unit.dimensions == unit.dimensions {
            return self.convert(unit);
        }
        if self.scale == Scale::Difference {
            return Err(Error::EquivalenceDifference(equivalence.name().to_owned()));
        }
        let (source_class, target_class) = (
            equivalency::classify(&self.unit.dimensions),
            equivalency::classify(&unit.dimensions),
        );
        let (Some(source_class), Some(target_class)) = (source_class, target_class) else {
            return Err(Error::UnclassifiableDimension {
                source: self.unit.dimension_id().map(str::to_owned),
                target: unit.dimension_id().map(str::to_owned),
            });
        };
        let relation = equivalency::relation(equivalence, source_class, target_class)?;
        let si_target = relation.apply(&self.canonical_magnitude())?;
        let magnitude = (si_target - &unit.offset) / &unit.factor;
        Ok(Self::new(magnitude, unit.clone()))
    }

    fn plain_convert(&self, unit: &Unit) -> Result<Self, Error> {
        let mut value = self.canonical_magnitude();
        if self.scale != Scale::Difference {
            value -= &unit.offset;
        }
        let magnitude = value / &unit.factor;
        Ok(if self.scale == Scale::Difference {
            Self::difference(magnitude, unit.clone())
        } else {
            Self::new(magnitude, unit.clone())
        })
    }

    /// Conversion when either side is a logarithmic level unit: the level and
    /// the linear side meet in the canonical SI value.
    fn logarithmic_convert(
        &self,
        unit: &Unit,
        source: Option<&logarithmic::LevelUnit>,
        target: Option<&logarithmic::LevelUnit>,
    ) -> Result<Self, Error> {
        let si_value = match source {
            Some(source) => logarithmic::si_from_level(source, &self.magnitude)?,
            None => self.canonical_magnitude(),
        };
        let magnitude = match target {
            Some(target) => logarithmic::level_from_si(target, &si_value)?,
            None => (&si_value - &unit.offset) / &unit.factor,
        };
        Ok(Self::new(magnitude, unit.clone()))
    }

    pub fn add(&self, rhs: &Self) -> Result<Self, Error> {
        self.sum(rhs, false)
    }

    pub fn subtract(&self, rhs: &Self) -> Result<Self, Error> {
        self.sum(rhs, true)
    }

    fn sum(&self, rhs: &Self, subtract: bool) -> Result<Self, Error> {
        self.check_dimensions(&rhs.unit)?;
        let (absolute, difference) = (
            self.scale != Scale::Difference,
            rhs.scale == Scale::Difference,
        );
        let aligned = rhs.convert(&self.unit)?.magnitude;
        let magnitude = if subtract {
            &self.magnitude - aligned
        } else {
            &self.magnitude + aligned
        };
        Ok(if (!absolute && difference) || (subtract && !difference) {
            Self::difference(magnitude, self.unit.clone())
        } else {
            Self::new(magnitude, self.unit.clone())
        })
    }

    pub fn compare(&self, rhs: &Self) -> Result<Ordering, Error> {
        self.check_dimensions(&rhs.unit)?;
        if (self.scale == Scale::Difference) != (rhs.scale == Scale::Difference) {
            return Err(Error::ScaleOperation {
                scale: Scale::Difference,
                operation: "comparison with absolute",
            });
        }
        Ok(self.canonical_magnitude().cmp(&rhs.canonical_magnitude()))
    }

    pub fn multiply(&self, rhs: &Self) -> Result<Self, Error> {
        self.product(rhs, false)
    }

    pub fn divide(&self, rhs: &Self) -> Result<Self, Error> {
        self.product(rhs, true)
    }

    pub fn ratio(&self, rhs: &Self) -> Result<Rational, Error> {
        self.check_dimensions(&rhs.unit)?;
        self.require_ratio("ratio")?;
        rhs.require_ratio("ratio")?;
        Ok(self.divide(rhs)?.canonical_magnitude())
    }

    fn product(&self, rhs: &Self, divide: bool) -> Result<Self, Error> {
        let operation = if divide { "division" } else { "multiplication" };
        self.require_ratio(operation)?;
        rhs.require_ratio(operation)?;
        let magnitude = if divide {
            if rhs.magnitude.is_zero() {
                return Err(Error::DivisionByZero);
            }
            &self.magnitude / &rhs.magnitude
        } else {
            &self.magnitude * &rhs.magnitude
        };
        Ok(Self::new(magnitude, self.unit.combine(&rhs.unit, divide)))
    }

    pub fn scale_by(&self, factor: &Rational) -> Result<Self, Error> {
        self.require_ratio("scaling")?;
        Ok(Self {
            magnitude: &self.magnitude * factor,
            ..self.clone()
        })
    }

    pub fn divide_by(&self, divisor: &Rational) -> Result<Self, Error> {
        if divisor.is_zero() {
            return Err(Error::DivisionByZero);
        }
        self.scale_by(&divisor.recip())
    }

    fn check_dimensions(&self, rhs: &Unit) -> Result<(), Error> {
        if self.unit.dimensions != rhs.dimensions {
            return Err(Error::DimensionMismatch);
        }
        Ok(())
    }

    fn require_ratio(&self, operation: &'static str) -> Result<(), Error> {
        if self.scale == Scale::Interval {
            return Err(Error::ScaleOperation {
                scale: self.scale,
                operation,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn exposes_the_crate_version_and_bundled_unitsdb_tag() {
        assert_eq!(super::VERSION, env!("CARGO_PKG_VERSION"));
        assert!(super::unitsdb_data_version().is_some_and(|tag| tag.starts_with('v')));
    }
}
