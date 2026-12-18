//! Localized rendering through the [unitsdb-locale](https://github.com/unitsml/unitsdb-locale)
//! model: UnitsDB identities only, never CLDR or other source-specific ids.
use std::collections::HashMap;

use serde_json::Value;
use unitsdb_locale::{
    Corpus, Expression, Formatter, Identity, MissingForm, PluralSource, Provider,
};
use unitsdb_rs::{find, Lookup};

use num_traits::Signed;

use crate::{Rational, UnitTerm};

pub use unitsdb_locale::{
    Corpus as LocaleCorpus, Expression as LocaleExpression, Formatter as LocaleFormatter,
    Identity as LocaleIdentity, MissingForm as LocaleMissingForm,
    PluralSource as LocalePluralSource, Provider as LocaleProvider,
};

fn unitsml_identifier(record: &Value) -> Option<String> {
    record
        .get("identifiers")?
        .as_array()?
        .iter()
        .find(|identifier| identifier.get("type").and_then(Value::as_str) == Some("unitsml"))?
        .get("id")?
        .as_str()
        .map(str::to_owned)
}

fn unit_record(key: &str) -> Option<&'static Value> {
    find(Lookup::UnitId, key)
        .or_else(|| find(Lookup::UnitSymbol, key))
        .or_else(|| find(Lookup::UnitUri, key))
}

fn prefix_record(key: &str) -> Option<&'static Value> {
    find(Lookup::PrefixId, key).or_else(|| find(Lookup::PrefixSymbol, key))
}

fn power_text(power: &Rational) -> String {
    use num_traits::One;
    if power.denom().is_one() {
        power.numer().to_string()
    } else {
        format!("{}/{}", power.numer(), power.denom())
    }
}

/// Adapt a resolved UnitsML term to the localization model identity.
pub fn identity(term: &UnitTerm) -> Result<Identity, MissingForm> {
    let record = unit_record(&term.unit).ok_or_else(|| {
        MissingForm(format!(
            "unknown UnitsML unit identifier for {:?}",
            term.unit
        ))
    })?;
    let unit = unitsml_identifier(record)
        .ok_or_else(|| MissingForm(format!("unit {:?} has no UnitsML identifier", term.unit)))?;
    let prefix =
        match term.prefix.as_deref() {
            None => None,
            Some(key) => {
                let record = prefix_record(key).ok_or_else(|| {
                    MissingForm(format!("unknown UnitsML prefix identifier for {key:?}"))
                })?;
                Some(unitsml_identifier(record).ok_or_else(|| {
                    MissingForm(format!("prefix {key:?} has no UnitsML identifier"))
                })?)
            }
        };
    Ok(Identity {
        unit,
        prefix,
        power: power_text(&term.power),
    })
}

/// Adapt resolved UnitsML terms to a quotient of localizable identities.
pub fn expression(terms: &[UnitTerm]) -> Result<Expression, MissingForm> {
    let mut numerator = Vec::new();
    let mut denominator = Vec::new();
    for term in terms {
        let item = identity(term)?;
        if term.power.is_negative() {
            denominator.push(Identity {
                power: item.power.trim_start_matches('-').to_owned(),
                ..item
            });
        } else {
            numerator.push(item);
        }
    }
    Ok(Expression {
        numerator,
        denominator,
    })
}

/// Build the locale-data provider contract over a loaded corpus.
pub fn provider<'a>(corpus: &'a Corpus, plural: Option<&'a dyn PluralSource>) -> Provider<'a> {
    Provider::new(corpus, plural)
}

/// Localized rendering helpers bound to one loaded conformance corpus.
pub struct Localization {
    formatter: Formatter,
}

impl Default for Localization {
    fn default() -> Self {
        Self::new()
    }
}

impl Localization {
    /// Load the bundled unitsdb-locale conformance corpus.
    pub fn new() -> Self {
        Self {
            formatter: Formatter::new(Corpus::bundled()),
        }
    }

    pub fn from_corpus(corpus: Corpus) -> Self {
        Self {
            formatter: Formatter::new(corpus),
        }
    }

    pub fn display_name(
        &self,
        term: &UnitTerm,
        locale: &str,
        width: &str,
        features: &[(&str, &str)],
        symbol: Option<&str>,
    ) -> Result<String, MissingForm> {
        self.formatter
            .display_name(&identity(term)?, locale, width, features, symbol)
    }

    pub fn format(
        &self,
        term: &UnitTerm,
        number: &str,
        plural_category: &str,
        locale: &str,
        width: &str,
        features: &[(&str, &str)],
        symbol: Option<&str>,
    ) -> Result<String, MissingForm> {
        self.formatter.format(
            &identity(term)?,
            number,
            plural_category,
            locale,
            width,
            features,
            symbol,
        )
    }

    pub fn format_expression(
        &self,
        terms: &[UnitTerm],
        number: Option<&str>,
        locale: &str,
        width: &str,
        symbols: &HashMap<String, String>,
    ) -> Result<String, MissingForm> {
        self.formatter
            .format_expression(&expression(terms)?, number, locale, width, symbols)
    }
}
