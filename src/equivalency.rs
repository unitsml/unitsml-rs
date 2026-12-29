//! Cross-dimension conversions through named physical relations.
//!
//! Ported from unitsml-ruby `lib/unitsml/equivalency.rb` and unitsml-ts
//! `src/equivalency.ts`: wavelength <-> frequency <-> photon energy <->
//! wavenumber (`spectral`), mass <-> energy (`mass_energy`), and
//! thermodynamic temperature <-> energy (`temperature_energy`). The
//! constants are the exact 2019 SI defining constants, so the relations stay
//! exact in rational arithmetic.
use crate::{Dimensions, Error, Rational};
use num_bigint::BigInt;
use num_traits::{One, Zero};

/// The named equivalences, in diagnostic order.
pub const NAMES: [&str; 3] = ["spectral", "mass_energy", "temperature_energy"];

/// A named physical equivalence.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Equivalence {
    Spectral,
    MassEnergy,
    TemperatureEnergy,
}

impl Equivalence {
    pub fn name(self) -> &'static str {
        match self {
            Self::Spectral => "spectral",
            Self::MassEnergy => "mass_energy",
            Self::TemperatureEnergy => "temperature_energy",
        }
    }
}

/// Resolve an equivalence name; unknown names refuse.
pub fn resolve(name: &str) -> Result<Equivalence, Error> {
    match name {
        "spectral" => Ok(Equivalence::Spectral),
        "mass_energy" => Ok(Equivalence::MassEnergy),
        "temperature_energy" => Ok(Equivalence::TemperatureEnergy),
        other => Err(Error::UnknownEquivalence(other.to_owned())),
    }
}

/// The exact speed of light, c = 299792458 m s^-1.
pub fn speed_of_light() -> Rational {
    Rational::from_integer(BigInt::from(299_792_458u64))
}

/// The exact Planck constant, h = 662607015 / 10^42 J s.
pub fn planck_constant() -> Rational {
    Rational::new(BigInt::from(662_607_015u64), BigInt::from(10u32).pow(42))
}

/// The exact Boltzmann constant, k_B = 1380649 / 10^29 J K^-1.
pub fn boltzmann_constant() -> Rational {
    Rational::new(BigInt::from(1_380_649u64), BigInt::from(10u32).pow(29))
}

/// A dimension class the equivalences relate.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum DimensionClass {
    Length,
    Frequency,
    Energy,
    Wavenumber,
    Mass,
    Temperature,
}

impl DimensionClass {
    pub const ALL: [Self; 6] = [
        Self::Length,
        Self::Frequency,
        Self::Energy,
        Self::Wavenumber,
        Self::Mass,
        Self::Temperature,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Length => "length",
            Self::Frequency => "frequency",
            Self::Energy => "energy",
            Self::Wavenumber => "wavenumber",
            Self::Mass => "mass",
            Self::Temperature => "temperature",
        }
    }

    /// The exact dimension vector naming this class.
    pub fn vector(self) -> Dimensions {
        let entries: &[(&str, i32)] = match self {
            Self::Length => &[("Length", 1)],
            Self::Frequency => &[("Time", -1)],
            Self::Energy => &[("Length", 2), ("Mass", 1), ("Time", -2)],
            Self::Wavenumber => &[("Length", -1)],
            Self::Mass => &[("Mass", 1)],
            Self::Temperature => &[("ThermodynamicTemperature", 1)],
        };
        entries
            .iter()
            .map(|(name, power)| {
                (
                    (*name).to_owned(),
                    Rational::from_integer(BigInt::from(*power)),
                )
            })
            .collect()
    }
}

/// The class an exact dimension vector names, or `None` when no class does.
pub fn classify(dimensions: &Dimensions) -> Option<DimensionClass> {
    DimensionClass::ALL
        .into_iter()
        .find(|class| &class.vector() == dimensions)
}

/// A relation between two dimension classes under one equivalence.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct Relation {
    equivalence: Equivalence,
    source: DimensionClass,
    target: DimensionClass,
}

/// The relation relating `source` and `target` under `equivalence`; a pair the
/// equivalence does not relate refuses.
pub fn relation(
    equivalence: Equivalence,
    source: DimensionClass,
    target: DimensionClass,
) -> Result<Relation, Error> {
    use DimensionClass::*;
    let related = match equivalence {
        Equivalence::Spectral => matches!(
            (source, target),
            (Length, Frequency | Energy | Wavenumber)
                | (Frequency, Length | Energy | Wavenumber)
                | (Energy, Length | Frequency | Wavenumber)
                | (Wavenumber, Length | Frequency | Energy)
        ),
        Equivalence::MassEnergy => matches!((source, target), (Mass, Energy) | (Energy, Mass)),
        Equivalence::TemperatureEnergy => {
            matches!(
                (source, target),
                (Temperature, Energy) | (Energy, Temperature)
            )
        }
    };
    if related {
        Ok(Relation {
            equivalence,
            source,
            target,
        })
    } else {
        Err(Error::EquivalenceMismatch {
            equivalence: equivalence.name().to_owned(),
            source: source.name().to_owned(),
            target: target.name().to_owned(),
        })
    }
}

impl Relation {
    /// Map a source value in its canonical SI unit to the target's canonical
    /// SI unit.
    pub fn apply(&self, value: &Rational) -> Result<Rational, Error> {
        use DimensionClass::*;
        use Equivalence::*;
        let c = speed_of_light();
        let h = planck_constant();
        let kb = boltzmann_constant();
        let c_squared = &c * &c;
        let over_value = |numerator: &Rational| -> Result<Rational, Error> {
            if value.is_zero() {
                Err(Error::DivisionByZero)
            } else {
                Ok(numerator / value)
            }
        };
        match (self.equivalence, self.source, self.target) {
            (Spectral, Length, Frequency) => over_value(&c),
            (Spectral, Length, Energy) => over_value(&(&h * &c)),
            (Spectral, Length, Wavenumber) => over_value(&Rational::one()),
            (Spectral, Frequency, Length) => over_value(&c),
            (Spectral, Frequency, Energy) => Ok(&h * value),
            (Spectral, Frequency, Wavenumber) => Ok(value / &c),
            (Spectral, Energy, Length) => over_value(&(&h * &c)),
            (Spectral, Energy, Frequency) => Ok(value / &h),
            (Spectral, Energy, Wavenumber) => Ok(value / &(&h * &c)),
            (Spectral, Wavenumber, Length) => over_value(&Rational::one()),
            (Spectral, Wavenumber, Frequency) => Ok(&c * value),
            (Spectral, Wavenumber, Energy) => Ok(&(&h * &c) * value),
            (MassEnergy, Mass, Energy) => Ok(value * &c_squared),
            (MassEnergy, Energy, Mass) => Ok(value / &c_squared),
            (TemperatureEnergy, Temperature, Energy) => Ok(&kb * value),
            (TemperatureEnergy, Energy, Temperature) => Ok(value / &kb),
            _ => Err(Error::EquivalenceMismatch {
                equivalence: self.equivalence.name().to_owned(),
                source: self.source.name().to_owned(),
                target: self.target.name().to_owned(),
            }),
        }
    }
}
