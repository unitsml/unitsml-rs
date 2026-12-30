# UnitsML Rust

Exact quantity algebra over the pinned UnitsDB v2.2.10 register. Construct operands
from resolved unit leaves with signed rational powers or pass the structural model
from the AsciiUnits Rust parser to `terms_from_asciiunits`. The crate has no
independent text parser.

```rust
use unitsml_rs::{rational, Quantity, Register, UnitTerm};

let db = Register::default();
let celsius = db.resolve(&[UnitTerm::new("degC")])?;
let kelvin = db.resolve(&[UnitTerm::new("K")])?;
let room = Quantity::new(rational("20")?, celsius);
let converted = room.convert(&kelvin)?;
assert_eq!(converted.magnitude(), &rational("293.15")?);
# Ok::<(), unitsml_rs::Error>(())
```

Use `Register::identify` and `IdentifiedQuantity::new` to construct a quantity
from known UnitsDB identities even when conversion or scale data is unavailable
or inconsistent. `IdentifiedQuantity::with_conversions` checks those data
before producing a quantity suitable for arithmetic.

Magnitudes and dimension exponents are arbitrary-precision rationals. Composite
units retain the exact canonical factor and cancel zero dimension exponents.
`dimension_id` returns a UnitsDB ID when the nonempty integer dimension vector is
registered. Compare quantities with `compare`, which aligns canonical values and
checks dimensions. Structural Rust equality compares the represented quantity.

Absolute intervals cannot multiply, divide, or scale. Subtraction of absolute
values gives a difference. A difference converts without either endpoint offset.
Adding a difference to an absolute value preserves the absolute endpoint. For
two absolute values, addition uses the left operand's coordinates after aligning
the right, matching the admitted reference convention. Divide-by-zero has result
class `indeterminate`; other typed refusals have class `error`; `Ok` is a value.

`Register::insert` accepts caller affine coefficients and an exact dimension
vector. The vector must match the pinned structure and any coefficients already
published by UnitsDB must agree within the reference relative tolerance of
10⁻⁹ (exact at zero). Register instances are independent. No exchange-rate or
discrete operations, XML conversion-definition interpreter, uncertainty, or GUM
evaluator are provided. Unknown units and conversions without a usable
structural path are refused. If decomposition disagrees with the register's
primary quantity dimension, resolution returns
`Error::InconsistentDimensions` naming the conflicting record. Affine composition and irrational factor
powers are refused. A product whose individually irrational factors would cancel
is outside this resolved-leaf profile.

A logarithmic level unit is a single unit at power 1 whose UnitsDB record
carries `logarithmic_conversion` (`L = coefficient * log_base(x / x0)`,
`x = x0 * base^(L / coefficient)` with `x0 = reference_value * reference_unit`;
a prefix factor scales the level value). `Quantity::convert` detects a level on
either side and converts level→linear, linear→level, and level→level in exact
rational arithmetic: base-10 powers are exact only for integer exponents
(including ratio 1), and base-e powers only for ratio 1; any other power or
logarithm refuse with `Error::InexactPower`. An unknown base or a non-positive
logarithm refuses with `Error::Conversion`. A level unit's dimension is its
reference unit's (dimensionless without one); resolution refuses a level unit
at a power other than 1 or inside a product, which has no linear conversion
path.

`Quantity::convert_with_equivalence` converts across dimensions through a named
physical equivalence from the `equivalency` module: `spectral` (wavelength,
frequency, photon energy, wavenumber), `mass_energy` (mass, energy), and
`temperature_energy` (thermodynamic temperature, energy), using the exact 2019
SI defining constants. A target with the same dimension ignores the equivalence
and converts plainly. A difference operand refuses with
`Error::EquivalenceDifference`; an unknown name, an unclassifiable dimension, and
an unrelated pair refuse with `Error::UnknownEquivalence`,
`Error::UnclassifiableDimension`, and `Error::EquivalenceMismatch`.

`to_ucum` composes the UCUM code of a formula's terms from the `ucum`
identifiers on their UnitsDB unit and prefix records (`kg.m.s-2`, `Cel`, `MHz`);
`to_ucum_model` does the same for an AsciiUnits structural model. Roots,
fractional powers, dimensions, units without a code, and numeric factors refuse
with `Error::Ucum`. `from_ucum` reads a UCUM code back into terms through the
same codes, refusing empty codes, broken atoms, and unknown atoms with
`Error::Ucum`.

Local package installation requires the separately packaged `unitsdb-rs 0.1.0`
artifact. Neither crate needs a runtime network lookup.

The `localization` module (Cargo feature `localization`, enabled by default)
renders localized display names and expressions through the `unitsdb-locale`
crate, which embeds a large conformance corpus. Builds that only need the
quantity algebra and the JSON ABI can disable default features
(`unitsml-rs = { ..., default-features = false }`) to leave `unitsdb-locale`
out of the dependency graph.

## C and JSON entry points

The native library exports ABI version 1 through `include/unitsml.h`. Pass a
length-delimited UTF-8 JSON request to `unitsml_evaluate_json_v1` and free its
returned buffer with `unitsml_free_json_v1`. Rust callers can also use
`evaluate_json`.

```json
{"op":"convert","left":{"value":"20","model":{"unitName":"degC"}},"right":{"terms":[{"unit":"K"}]}}
```

Operations are `identify`, `resolve`, `convert`, `add`, `subtract`, `multiply`, `divide`,
`compare`, `ratio`, `scale`, `divide_by`, `to_ucum`, and `from_ucum`. An operand has a string `value`,
optional boolean `difference`, and either `model` or `terms`. A term has a
string `unit` and optional string `prefix` and `power`. Omitting both unit forms
makes a scalar. `convert` needs only the target unit on the right, and accepts
an optional `equivalence` string (`spectral`, `mass_energy`, or
`temperature_energy`). `scale` and `divide_by` take a string `scalar`. `to_ucum`
takes an operand (`model` or `terms`; `value` is ignored) and returns the UCUM
code string; `from_ucum` takes a string `code` and returns the identified
`terms`. Optional `register` entries supply `unit`, `dimensions`, `factor`, and
`offset` (default zero). Numeric fields and register dimension exponents are
exact strings.

Replies carry `abi_version` and `class`. An `identify` value contains exact `magnitude` and resolved `terms`. A conversion-ready quantity value contains `magnitude`,
`canonical_magnitude`, `dimension_id`, `dimensions`, `scale`, and resolved
`terms`. `compare` returns −1, 0, or 1, `ratio` returns a rational string, and
`to_ucum` returns a UCUM code string; `from_ucum` returns an object with its
`terms`. Refusals carry an `error` object with a stable `code` and a diagnostic
`detail`. Beyond the base conversion and register codes, `convert` refusals use
`unknown_equivalence`, `unclassifiable_dimension`, `equivalence_mismatch`,
`equivalence_difference`, `conversion_error`, and `inexact_power`; UCUM
refusals use `ucum_error`.

The same caller register decoder is available to Rust callers through
`decode_register(Option<&serde_json::Value>) -> Result<Register, WireError>`.
Pass `None` for an independent default register or a reference to the existing
array of `{unit, dimensions, factor, offset?}` entries. Failures retain their
typed algebra error or malformed-field detail. A failed decode returns no
partially populated register. Duplicate unit definitions keep the existing
last-entry behavior.

## Testsuite replay

`testsuite-replay/` is a separate, unpublished package. It replays the
unitsml-testsuite F40 quantity rows, the newest conversion corpus generation
(`corpora/conversions/v2/...` when present, falling back to the root file), and
the UCUM corpus at the commit unitsml-ruby pins. Unit text goes through the
AsciiUnits Rust parser, which is a dependency of that package only. Rows that
need an XML conversion-definition interpreter are listed as refusals with a
reason. CI checks out the pinned testsuite and runs:

```sh
UNITSML_TESTSUITE_DIR=path/to/unitsml-testsuite \
  cargo test --locked --manifest-path testsuite-replay/Cargo.toml
```
