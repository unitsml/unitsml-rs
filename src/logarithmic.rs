//! Logarithmic level conversion (unitsdb schema 2.3.0).
//!
//! A unit carrying `logarithmic_conversion` relates its level value L and the
//! linear value x by
//!
//! ```text
//! L = coefficient * log_base(x / x0),  x = x0 * base^(L / coefficient)
//! ```
//!
//! where `x0 = reference_value * reference_unit` (a dimensionless ratio when
//! `reference_unit` is absent). Ported from unitsml-ruby
//! `lib/unitsml/logarithmic.rb` and unitsml-ts `src/logarithmic.ts`. Exact
//! rational arithmetic throughout: a power or logarithm that is not rational
//! refuses, as a fractional unit power does.
use crate::{register, Error, Rational, Unit};
use num_bigint::BigInt;
use num_traits::{One, ToPrimitive, Zero};
use serde_json::Value;

/// A level unit: the unit record carrying the `logarithmic_conversion` and
/// the prefix factor of the unit (a prefix scales the level value).
pub(crate) struct LevelUnit {
    record: &'static Value,
    prefix: Rational,
}

/// Whether a unit record declares a `logarithmic_conversion`.
pub(crate) fn has_conversion(record: &Value) -> bool {
    record
        .get("logarithmic_conversion")
        .is_some_and(|value| !value.is_null())
}

/// The level unit a resolved unit denotes, or `None` when it is not one: a
/// single unit term at power 1 whose record carries a `logarithmic_conversion`.
pub(crate) fn level_unit(unit: &Unit) -> Result<Option<LevelUnit>, Error> {
    let terms = unit.terms();
    if terms.len() != 1 {
        return Ok(None);
    }
    let term = &terms[0];
    if !term.power.is_one() {
        return Ok(None);
    }
    let Some(record) = register::find_unit(&term.unit) else {
        return Ok(None);
    };
    if !has_conversion(record) {
        return Ok(None);
    }
    let prefix = register::prefix_factor(term.prefix.as_deref())?;
    Ok(Some(LevelUnit { record, prefix }))
}

/// The canonical SI value of a level value.
pub(crate) fn si_from_level(level: &LevelUnit, value: &Rational) -> Result<Rational, Error> {
    let x = linear_from_level(level.record, &(value * &level.prefix))?;
    let (factor, offset) = reference_factor(level.record)?;
    Ok(x * factor + offset)
}

/// The level value in the target's units for a canonical SI value.
pub(crate) fn level_from_si(level: &LevelUnit, si_value: &Rational) -> Result<Rational, Error> {
    let (factor, offset) = reference_factor(level.record)?;
    Ok(level_from_linear(level.record, &((si_value - offset) / factor))? / &level.prefix)
}

struct Declaration {
    base: String,
    coefficient: Rational,
    reference_value: Rational,
}

fn declaration(record: &Value) -> Result<Declaration, Error> {
    let conversion = record
        .get("logarithmic_conversion")
        .filter(|value| !value.is_null())
        .ok_or_else(|| Error::Conversion("missing logarithmic_conversion".to_owned()))?;
    let base = conversion
        .get("base")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Conversion("missing logarithmic base".to_owned()))?;
    let coefficient = rational_field(conversion, "coefficient")?;
    if coefficient.is_zero() {
        return Err(Error::Conversion(
            "the logarithmic coefficient is zero".to_owned(),
        ));
    }
    let reference_value = match conversion.get("reference_value") {
        None | Some(Value::Null) => Rational::one(),
        Some(_) => rational_field(conversion, "reference_value")?,
    };
    Ok(Declaration {
        base: base.to_owned(),
        coefficient,
        reference_value,
    })
}

fn rational_field(conversion: &Value, name: &str) -> Result<Rational, Error> {
    let text = conversion
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Conversion(format!("missing logarithmic {name}")))?;
    crate::rational(text)
}

/// x0 * base^(L / k).
fn linear_from_level(record: &Value, level: &Rational) -> Result<Rational, Error> {
    let declaration = declaration(record)?;
    let exponent = level / &declaration.coefficient;
    Ok(&declaration.reference_value * base_power(&declaration.base, &exponent)?)
}

/// k * log_base(x / x0).
fn level_from_linear(record: &Value, linear: &Rational) -> Result<Rational, Error> {
    let declaration = declaration(record)?;
    let ratio = linear / &declaration.reference_value;
    Ok(&declaration.coefficient * base_log(&declaration.base, &ratio)?)
}

/// `[factor, offset]` of the reference unit; `[1, 0]` for a dimensionless ratio.
fn reference_factor(record: &Value) -> Result<(Rational, Rational), Error> {
    let Some(reference) = record
        .get("logarithmic_conversion")
        .and_then(|conversion| conversion.get("reference_unit"))
        .filter(|value| !value.is_null())
    else {
        return Ok((Rational::one(), Rational::zero()));
    };
    let id = reference
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Conversion("missing logarithmic reference unit".to_owned()))?;
    let target = register::find_unit(id)
        .ok_or_else(|| Error::Conversion(format!("unknown logarithmic reference unit {id:?}")))?;
    register::record_factor(target)
}

fn base_power(base: &str, exponent: &Rational) -> Result<Rational, Error> {
    match base {
        "10" => {
            if !exponent.is_integer() {
                return Err(Error::InexactPower);
            }
            let power = exponent
                .numer()
                .to_i32()
                .filter(|n| n.unsigned_abs() <= 4096)
                .ok_or(Error::ResourceLimit)?;
            Ok(Rational::from_integer(BigInt::from(10)).pow(power))
        }
        "e" => {
            if exponent.is_zero() {
                Ok(Rational::one())
            } else {
                Err(Error::InexactPower)
            }
        }
        other => Err(Error::Conversion(format!(
            "unknown logarithmic base {other:?}"
        ))),
    }
}

fn base_log(base: &str, ratio: &Rational) -> Result<Rational, Error> {
    if ratio <= &Rational::zero() {
        return Err(Error::Conversion(format!(
            "the logarithm of {ratio} is not defined"
        )));
    }
    match base {
        "10" => {
            if let Some(exponent) = log10_exponent(ratio) {
                return Ok(Rational::from_integer(exponent));
            }
            Err(Error::InexactPower)
        }
        "e" => {
            if ratio.is_one() {
                Ok(Rational::zero())
            } else {
                Err(Error::InexactPower)
            }
        }
        other => Err(Error::Conversion(format!(
            "unknown logarithmic base {other:?}"
        ))),
    }
}

/// The integer n with ratio = 10^n, or `None` when there is none.
fn log10_exponent(ratio: &Rational) -> Option<BigInt> {
    if ratio.is_one() {
        return Some(BigInt::zero());
    }
    if ratio.denom().is_one() {
        return log10_integer(ratio.numer());
    }
    if !ratio.numer().is_one() {
        return None;
    }
    log10_integer(ratio.denom()).map(|exponent| -exponent)
}

fn log10_integer(number: &BigInt) -> Option<BigInt> {
    let ten = BigInt::from(10);
    let mut value = number.clone();
    let mut exponent = BigInt::zero();
    while (&value % &ten).is_zero() {
        value /= &ten;
        exponent += 1;
    }
    value.is_one().then_some(exponent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn leak(value: Value) -> &'static Value {
        Box::leak(Box::new(value))
    }

    #[test]
    fn decimal_powers_and_logarithms_are_exact_only_for_integer_powers() {
        let integer = |n: i64| Rational::from_integer(BigInt::from(n));
        assert_eq!(base_power("10", &integer(3)), Ok(integer(1000)));
        assert_eq!(
            base_power("10", &Rational::new(BigInt::from(3), BigInt::from(10))),
            Err(Error::InexactPower)
        );
        assert_eq!(base_power("e", &Rational::zero()), Ok(Rational::one()));
        assert_eq!(base_power("e", &Rational::one()), Err(Error::InexactPower));
        assert!(matches!(
            base_power("2", &Rational::one()),
            Err(Error::Conversion(_))
        ));
        assert_eq!(base_log("10", &integer(1000)), Ok(integer(3)));
        assert_eq!(
            base_log("10", &Rational::new(BigInt::from(1), BigInt::from(1000))),
            Ok(integer(-3))
        );
        assert_eq!(base_log("10", &integer(2)), Err(Error::InexactPower));
        assert_eq!(base_log("e", &Rational::one()), Ok(Rational::zero()));
        assert_eq!(base_log("e", &integer(2)), Err(Error::InexactPower));
        assert!(matches!(
            base_log("10", &integer(-1)),
            Err(Error::Conversion(_))
        ));
        assert!(matches!(
            base_log("2", &integer(2)),
            Err(Error::Conversion(_))
        ));
    }

    #[test]
    fn data_refusals_name_the_unknown_base_and_undefined_logarithm() {
        let record = leak(json!({
            "logarithmic_conversion": {
                "base": "2",
                "coefficient": "1",
                "reference_value": "1"
            }
        }));
        let error = linear_from_level(record, &Rational::one()).unwrap_err();
        assert_eq!(error.to_string(), "unknown logarithmic base \"2\"");
        assert_eq!(error.result_class(), "error");
        let record = leak(json!({
            "logarithmic_conversion": {
                "base": "10",
                "coefficient": "10",
                "reference_value": "1"
            }
        }));
        let error =
            level_from_linear(record, &Rational::from_integer(BigInt::from(-1))).unwrap_err();
        assert_eq!(error.to_string(), "the logarithm of -1 is not defined");
    }
}
