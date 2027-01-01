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
discrete operations, uncertainty, or GUM evaluator are provided. Unknown units
and conversions without a usable structural path are refused. If decomposition
disagrees with the register's primary quantity dimension, resolution returns
`Error::InconsistentDimensions` naming the conflicting record. Affine
composition and irrational factor powers are refused. A product whose
individually irrational factors would cancel is outside this resolved-leaf
profile.

Conversion definitions follow the UnitsML 1.0 conversion elements with the
semantics of unitsml-ruby `Unitsml::Conversion::Definition`.
`Definition::from_xml` reads the first `Float64ConversionFrom`,
`SpecialConversionFrom`, or `WSDLConversionFrom` element from XML (a bare
element or one nested in a `Unit`/`Conversions` document) and preserves the
lexical decimal attributes (`initialAddend`, `multiplicand`, `divisor`,
`finalAddend`; XSD defaults 0, 1, 1, 0) verbatim. `forward` evaluates
`d + (b / c)(x + a)` and `inverse` evaluates `(c / b)(y - d) - a` in exact
rationals; `exact` reports the reference truthy spellings (`true`, `t`, `1`,
`y`, `yes`, in any case; anything else is not exact). `SpecialConversionFrom` and
`WSDLConversionFrom` refuse as not executable, never approximated.
`Definition::resolve_initial_unit` resolves a `#fragment` initialUnit against
caller `document_units` first, then the register (`#fragment` and IRDI forms
through unit identifiers, `http…` URIs through reference URIs); an unresolvable
URI refuses with `Error::Conversion` naming it. `Definitions` (keyed by unit
identifier or symbol) attach to a `Register` with `Register::set_definitions`:
a definition replaces its unit's canonical factor and offset (never applied in
sequence), must agree with canonical data within the 1e-9 relative tolerance,
takes precedence over a register entry, and an affine definition (non-zero
addends) is legal only at power 1. Fractional unit powers use the same
exact-root path as canonical data.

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

## Renderers

`render_model(model, text, extras, options, format)` renders a parsed
AsciiUnits structural model in one of seven formats:

- `RenderFormat::NormText` (`norm_text`) — the normalized expression text.
- `RenderFormat::Xml` (`xml`) — the UnitsML XML document (the `Unit` element
  with its `UnitSystem`, `UnitName`, `UnitSymbol` HTML and MathML symbols and
  `RootUnits`, followed by any `Prefix`, `Dimension`, and `Quantity`
  elements).
- `RenderFormat::Latex` (`latex`), `RenderFormat::AsciiMath` (`asciimath`),
  `RenderFormat::Html` (`html`), and `RenderFormat::Unicode` (`unicode`) — the
  formula symbol formats.
- `RenderFormat::Mathml` (`mathml`) — the MathML document. The semantic node
  tree is built like unitsml-ruby's `Formula#to_mathml` and serialized through
  the plurimath `mml-rs` v4 model stack; no MathML text is assembled by hand.

The renderers port the unitsml-ts implementation, itself a port of
unitsml-ruby. `split_input(input)` strips a leading `unitsml(` and trailing
`)` and splits trailing comma-separated `key: value` extras (`name`, `symbol`,
`multiplier`, `value`, `quantity`) as the unitsml-ruby parser does;
`normalize_expression` maps U+2212 MINUS SIGN to `-` for the AsciiUnits
parser. `RenderExtras` carries the parsed extras: `name` sets the XML
`UnitName`, `quantity` selects a `Quantity` record, `multiplier` replaces the
product glyph, `value` prefixes the numerical value beside the unit per the
SI spacing law (a space, except the plane-angle units whose symbols attach
directly), and `symbol` is accepted but unused. `RenderOptions` carries caller
overrides: `multiplier`, `explicit_parenthesis` (default true), and `value`.

UnitsDB lookups reuse the pinned `unitsdb-rs` records: unit and prefix
symbols, English names, NIST identifiers, `si_derived_bases` decomposition,
dimension references and primary quantity references, dimension component
order, and dimension vectors. Rendering failures return `RenderError`:
`InvalidModel` (malformed structural model), `Data` (missing or ambiguous
UnitsDB data), or `Mathml` (mml-rs serialization refusal). The MathML stack
enables serde_json's `preserve_order` and `arbitrary_precision` features; wire
response fields are written in sorted-key order so the byte-exact ABI is
unchanged.

Local package installation requires the separately packaged `unitsdb-rs 0.1.3`
artifact. Neither crate needs a runtime network lookup.

The `localization` module (Cargo feature `localization`, enabled by default)
renders localized display names and expressions through the `unitsdb-locale`
crate, which embeds a large conformance corpus. Builds that only need the
quantity algebra and the JSON ABI can disable default features
(`unitsml-rs = { ..., default-features = false }`) to leave `unitsdb-locale`
out of the dependency graph.

The renderers (Cargo feature `render`, enabled by default) pull the plurimath
`mml-rs` v4 stack for MathML. `mml-rs 0.1.1` does not compile for
`wasm32-unknown-unknown`, so the wasm target builds
`--no-default-features --features localization` (the quantity algebra, the
JSON ABI and the localization module without the renderers).

The optional `cli` feature (off by default) builds the `unitsml` command line
binary. It adds the AsciiUnits Rust parser, whose dependency enables
`serde_json`'s `preserve_order` feature, and serde's derive macros to that
build only; the default library build keeps its dependency graph unchanged.

## Command line

The `cli` feature builds the `unitsml` binary, mirroring the unitsml-ruby and
unitsml-ts CLIs. The release binaries workflow attaches it beside the native
library for every supported target.

```sh
cargo build --release --features cli --bin unitsml
unitsml parse m/s
unitsml parse unitsml(degK) --json
unitsml parse m/s --format ucum
unitsml parse m/s --format latex
unitsml parse "unitsml(m, value: 10.5)" --format unicode
unitsml convert 100 km/h --to m/s
unitsml convert 100 km/h --to m/s --decimal
unitsml convert 500 nm --to THz --equivalence spectral
unitsml convert 30 dBm --to W
unitsml lookup degK
unitsml lookup k --prefixes
unitsml lookup work --quantities
unitsml lookup NISTd15 --dimensions
```

- `parse EXPRESSION [--format FORMAT] [--json]` parses an AsciiUnits
  `unitsml(...)` expression (the wrapper and comma-separated extras are
  split off), evaluates it through the wire ABI, and prints the normalised
  text, dimension and primary quantity kind. `--format` renders the
  expression in one format: `ucum` (through `to_ucum_model`) or one of the
  six formula renderers `xml`, `mathml`, `latex`, `asciimath`, `html` and
  `unicode`. Inline `key: value` extras (`name`, `symbol`, `multiplier`,
  `value`, `quantity`) are passed to the renderers. `--json` prints
  `expression`, `norm_text`, `dimension_id`, `dimension_vector` and
  `quantity_kind`, plus `format` and `render` when `--format` is given.
- `convert VALUE UNIT --to TARGET [--equivalence NAME] [--definitions FILE] [--decimal] [--json]`
  converts VALUE (an integer, decimal or rational such as `3/2`) into TARGET.
  `--equivalence` accepts `spectral`, `mass_energy` and `temperature_energy`;
  `--definitions` takes a UnitsML `Unit` document with `xml:id` and a
  `Float64ConversionFrom` conversion; `--decimal` prints the float; `--json`
  prints `value`, `decimal` and `unit`. Logarithmic level units (`dBm`, ...)
  convert through the crate's exact level arithmetic.
- `lookup QUERY [--quantities | --prefixes | --dimensions] [--json]` finds a
  UnitsDB unit (symbol, identifier, then name), quantity, prefix or dimension
  record. `--json` prints the collection, short name, names and identifiers;
  units add symbols, quantity kind, scale, system and root. The bundled
  UnitsDB projection carries dimension records by identifier only, so
  `lookup --dimensions` resolves identifiers (`NISTd15`) and prints the
  `short` and `names` fields when the data carries them.
- `version` prints the crate version; `help [COMMAND]` prints usage.

Exit status is `0` on success, `1` for a UnitsML error (dimension mismatch,
unknown unit, inexact power, ...) or a lookup miss, and `2` for a usage error.
Exact rationals print as the wire ABI spells them (`250/9`, `150`), matching
unitsml-ts; unitsml-ruby prints `150/1`.

`--format` accepts `ucum` and the six unitsml-ruby render formats `xml`,
`mathml`, `latex`, `asciimath`, `html` and `unicode`; any other name is a
usage error (exit status 2). A renderer refusal (missing render data or a
MathML serialization refusal) exits 1.

## C and JSON entry points

The native library exports ABI version 1 through `include/unitsml.h`. Pass a
length-delimited UTF-8 JSON request to `unitsml_evaluate_json_v1` and free its
returned buffer with `unitsml_free_json_v1`. Rust callers can also use
`evaluate_json`.

```json
{"op":"convert","left":{"value":"20","model":{"unitName":"degC"}},"right":{"terms":[{"unit":"K"}]}}
```

Operations are `identify`, `resolve`, `convert`, `add`, `subtract`, `multiply`, `divide`,
`compare`, `ratio`, `scale`, `divide_by`, `to_ucum`, `from_ucum`, `canonical`,
`definition`, `resolve_initial_unit`, and `render`. An operand has a string `value`,
optional boolean `difference`, and either `model` or `terms`. A term has a
string `unit` and optional string `prefix` and `power`. Omitting both unit forms
makes a scalar. `convert` needs only the target unit on the right, and accepts
an optional `equivalence` string (`spectral`, `mass_energy`, or
`temperature_energy`). `scale` and `divide_by` take a string `scalar`. `to_ucum`
takes an operand (`model` or `terms`; `value` is ignored) and returns the UCUM
code string; `from_ucum` takes a string `code` and returns the identified
`terms`. `canonical` takes an operand (`model` or `terms`; `value` is ignored)
and returns the canonical `factor` and `offset` strings of the expression,
including any supplied definitions. Optional `register` entries supply `unit`,
`dimensions`, `factor`, and `offset` (default zero). Optional `definitions`
entries supply `key` and `xml`: a `Float64ConversionFrom` element replacing the
canonical data of the named unit (identifier or symbol) for this request, as
`Register::set_definitions` does. `definition` takes a conversion element `xml`
and optional `document_units` (an object mapping a `#fragment` id to a caller
value); it returns `kind`, `id`, `exact`, `initial_unit`, and the `lexical`
decimals (`initial_addend`, `multiplicand`, `divisor`, `final_addend`). Adding
`direction` (`forward` or `inverse`) and exact string `input` also returns the
evaluated `value`. `resolve_initial_unit` takes `xml` and optional
`document_units` and returns `source: "document"` with the caller's
`document_unit` value, or `source: "register"` with the record `id`,
`identifiers`, and first `symbol`. `render` takes a string `format`
(`norm_text`, `xml`, `latex`, `asciimath`, `html`, `unicode`, or `mathml`) and
a `left` operand with the parsed structural `model`, optional string `text`
(the post-extras expression text), optional `extras` (string fields `name`,
`symbol`, `multiplier`, `value`, `quantity`), and optional `options`
(`multiplier` and `value` strings, boolean `explicit_parenthesis`); it returns
the rendered string. Numeric fields and register dimension exponents are exact
strings.

Replies carry `abi_version` and `class`. An `identify` value contains exact `magnitude` and resolved `terms`. A conversion-ready quantity value contains `magnitude`,
`canonical_magnitude`, `dimension_id`, `dimensions`, `scale`, and resolved
`terms`. `compare` returns −1, 0, or 1, `ratio` returns a rational string, and
`to_ucum` returns a UCUM code string; `from_ucum` returns an object with its
`terms`. Refusals carry an `error` object with a stable `code` and a diagnostic
`detail`. Beyond the base conversion and register codes, `convert` refusals use
`unknown_equivalence`, `unclassifiable_dimension`, `equivalence_mismatch`,
`equivalence_difference`, `conversion_error`, and `inexact_power`; UCUM
refusals use `ucum_error`. `render` refusals use `invalid_request` for an
unknown format or malformed model and `render_error` for missing render data
or a MathML serialization refusal. Conversion-definition refusals —
non-executable `SpecialConversionFrom`/`WSDLConversionFrom`, an affine
definition at a power, a definition disagreeing with canonical data, and an
unresolvable `initialUnit` — use `conversion_error` with the reference
diagnostic text.

The same caller register decoder is available to Rust callers through
`decode_register(Option<&serde_json::Value>) -> Result<Register, WireError>`.
Pass `None` for an independent default register or a reference to the existing
array of `{unit, dimensions, factor, offset?}` entries. Failures retain their
typed algebra error or malformed-field detail. A failed decode returns no
partially populated register. Duplicate unit definitions keep the existing
last-entry behavior. `decode_definitions(Option<&serde_json::Value>) ->
Result<Definitions, WireError>` decodes the `definitions` array (`{key, xml}`
entries) the same way; attach the result with `Register::set_definitions`.

## Testsuite replay

`testsuite-replay/` is a separate, unpublished package. It replays the
unitsml-testsuite F40 quantity rows, the newest conversion corpus generation
(`corpora/conversions/v2/...` when present, falling back to the root file),
the UCUM corpus, and the newest render corpus generation
(`corpora/renders/v9/expected-renders.json` when present) at the commit
unitsml-ruby pins. Unit text goes through the AsciiUnits Rust parser, which is
a dependency of that package only. Every conversion corpus row replays,
including caller conversion definitions, definition evaluation, `initialUnit`
resolution, and their refusals. The render replay skips the two frozen
`ruby_error` rows and compares XML and MathML semantically (entities decoded,
whitespace between tags collapsed, attribute quoting unified) and the other
formats exactly, reporting per-format pass counts. CI checks out the pinned
testsuite and runs:

```sh
UNITSML_TESTSUITE_DIR=path/to/unitsml-testsuite \
  cargo test --locked --manifest-path testsuite-replay/Cargo.toml
```

## Benchmarks

`testsuite-replay/examples/benchmark.rs` is the reproducible benchmark: cold
start, then throughput and memory over fixed 10-expression corpora — AsciiUnits
parse, `terms_from_asciiunits`, identify and resolve; canonical, equivalence
and logarithmic conversion; add, multiply, divide, compare and ratio;
`to_ucum` and `from_ucum`; and conversion-definition parse, forward, inverse
and resolve. The benchmark covers the quantity-algebra surface and does not
measure the formula renderers. One round is one pass over the corpus, so the default 1000
rounds is 10_000 operations per throughput row (8_000 on the 8-pair
logarithmic row). Each row warms up for one round before it is timed, so the
throughput rows describe the warm path; the cold path is measured separately
as the median of 5 fresh processes: process start, the UnitsDB dataset load on
the first resolve, the AsciiUnits artifact load, and artifact load plus first
parse, with resident memory after load. Every run prints the versions and the
hardware it measured with — compare numbers within one environment only. The
benchmark lives in the unpublished `testsuite-replay` package because the
AsciiUnits parser is a dev-dependency there and stays out of the published
crate's dependency graph.

```sh
cargo run --release --locked --manifest-path testsuite-replay/Cargo.toml --example benchmark
cargo run --release --locked --manifest-path testsuite-replay/Cargo.toml --example benchmark -- 100 3
cargo run --release --locked --manifest-path testsuite-replay/Cargo.toml --example benchmark -- --quick
```

The `benchmarks` workflow runs it nightly, on dispatch, and on pull requests
that touch the workflow or the benchmark (informational, never a gate).

### Results

One run on a GitHub-hosted `ubuntu-latest` runner (AMD EPYC 7763, 4 cores;
[run 52692307805](https://github.com/unitsml/unitsml-rs/actions/runs/52692307805))
with unitsml-rs 0.1.0, unitsdb data v2.2.10, asciiunits artifact
`139d91337a09` and rustc 1.101.0:

| Row | ops/s | µs/op | allocs/op | RSS |
|---|---:|---:|---:|---:|
| parse | 1051 | 951.0 | 7950 | 20.5 MB |
| terms_from_asciiunits | 1421547 | 0.7 | 4 | 20.5 MB |
| identify | 1185156 | 0.8 | 14 | 20.5 MB |
| resolve | 130603 | 7.7 | 78 | 20.5 MB |
| convert (canonical) | 376981 | 2.7 | 5 | 20.5 MB |
| convert (equivalence) | 75542 | 13.2 | 41 | 20.5 MB |
| convert (logarithmic) | 227818 | 4.4 | 16 | 20.5 MB |
| add | 391567 | 2.6 | 10 | 20.5 MB |
| multiply | 667558 | 1.5 | 9 | 20.5 MB |
| divide | 641770 | 1.6 | 8 | 20.5 MB |
| compare | 449451 | 2.2 | 1 | 20.5 MB |
| ratio | 392893 | 2.5 | 9 | 20.5 MB |
| to_ucum | 1665299 | 0.6 | 6 | 20.5 MB |
| from_ucum | 4856 | 205.9 | 375 | 20.5 MB |
| definition parse | 1024229 | 1.0 | 18 | 20.5 MB |
| definition forward | 308288 | 3.2 | 12 | 20.5 MB |
| definition inverse | 309768 | 3.2 | 12 | 20.5 MB |
| resolve (definitions) | 87347 | 11.4 | 86 | 20.5 MB |

Cold start on the same runner: 0.001 s for process start, 0.015 s for the
UnitsDB dataset load (first resolve), 0.003 s for the AsciiUnits artifact
load, 0.005 s for artifact load + first parse, 16.1 MB resident after the
UnitsDB load and 20.7 MB after the parser load + first parse; peak RSS
(VmHWM) after the run was 20.8 MB. The AsciiUnits `parse` row (which
constructs the parser from the artifact on each operation) dominates;
`from_ucum` builds its symbol tables once per process and the pure algebra
rows are microsecond-scale. RSS is read after each row, so it is the process
high-water mark under that row's churn, not a leak measurement.

GitHub-hosted `ubuntu-latest` runners are not homogeneous: a local Apple M1
Max run of the same code differed by up to about 2x on some rows (parse 688
ops/s, `to_ucum` 824k ops/s), so read the table as one runner's order of
magnitude, not a fixed baseline.
