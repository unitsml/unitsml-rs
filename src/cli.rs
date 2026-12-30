//! The `unitsml` command line: parse AsciiUnits expressions, convert
//! quantities (with equivalences and conversion definitions), and look up
//! UnitsDB records. Mirrors the unitsml-ruby and unitsml-ts CLIs.
//!
//! Exit status is 0 on success, 1 for a UnitsML error or a lookup miss, and
//! 2 for a usage error.
use crate::{evaluate_json, rational, to_ucum_model, QuantityKind};
use num_traits::ToPrimitive;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use unitsdb_rs::{find, records, Collection, Lookup};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Render formats this crate implements (`to_ucum_model`).
const FORMATS: [&str; 1] = ["ucum"];

/// Formats the unitsml-ruby and unitsml-ts CLIs render. unitsml-rs carries no
/// XML, MathML, LaTeX, AsciiMath, HTML or Unicode renderer, so these refuse.
const REFERENCE_FORMATS: [&str; 6] = ["xml", "mathml", "latex", "asciimath", "html", "unicode"];

const EQUIVALENCES: [&str; 3] = crate::equivalency::NAMES;

const COLLECTION_FLAGS: [&str; 3] = ["--quantities", "--prefixes", "--dimensions"];

const USAGE: &str = "\
Usage: unitsml COMMAND [options]

Commands:
  parse EXPRESSION     parse a unitsml(...) expression and summarise it
  convert VALUE UNIT   convert a quantity: unitsml convert 100 km/h --to m/s
  lookup QUERY         find UnitsDB units, quantities, prefixes or dimensions
  version              print the crate version
  help [COMMAND]       show this help

Run unitsml help COMMAND for a command's options.
";

fn parse_help() -> String {
    format!(
        r#"Usage: unitsml parse EXPRESSION [--format FORMAT] [--json]

Parses a unitsml(EXPRESSION) string. Without --format it prints the
normalised text, the dimension and the primary quantity kind.
--format renders one format: {} (unitsml-ruby's xml, mathml, latex,
asciimath, html and unicode renderers are not available in unitsml-rs
and exit 2).
--json prints a JSON object (expression, norm_text, dimension_id,
dimension_vector, quantity_kind and, with --format, format and render).
"#,
        FORMATS.join(", ")
    )
}

fn convert_help() -> String {
    format!(
        r#"Usage: unitsml convert VALUE UNIT --to TARGET [options]

Converts VALUE in UNIT to TARGET. VALUE is an integer, a decimal or a
rational ("100", "1.5", "3/2"). Without --decimal the exact rational
is printed; --decimal prints the float.

Options:
  --to TARGET          target unit expression (required)
  --equivalence NAME   convert across dimensions: {}
  --definitions FILE   XML with a <Unit xml:id="..."><Conversions>
                       Float64ConversionFrom definition; xml:id must be
                       the unit's identifier or symbol id
  --decimal            print the result as a decimal
  --json               print a JSON object
"#,
        EQUIVALENCES.join(", ")
    )
}

const LOOKUP_HELP: &str = "\
Usage: unitsml lookup QUERY [--quantities | --prefixes | --dimensions] [--json]

Finds a UnitsDB record by symbol, name or identifier. The default
collection is units; --quantities, --prefixes and --dimensions
select the others.
";

fn help_text(command: Option<&str>) -> String {
    match command {
        Some("parse") => parse_help(),
        Some("convert") => convert_help(),
        Some("lookup") => LOOKUP_HELP.to_owned(),
        _ => USAGE.to_owned(),
    }
}

/// A command line failure: usage errors exit 2, UnitsML errors exit 1.
enum CliError {
    Usage(String),
    Unitsml(String),
}

impl CliError {
    fn usage(message: impl Into<String>) -> Self {
        Self::Usage(message.into())
    }

    fn unitsml(message: impl Into<String>) -> Self {
        Self::Unitsml(message.into())
    }
}

/// Ruby's `IO#puts`: add a trailing newline unless the text already has one.
fn puts(out: &mut dyn Write, text: &str) {
    let _ = out.write_all(text.as_bytes());
    if !text.ends_with('\n') {
        let _ = out.write_all(b"\n");
    }
}

/// Run the CLI with the arguments after the program name and the output
/// streams. Returns the process exit status.
pub fn run(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    match dispatch(args, out, err) {
        Ok(status) => status,
        Err(CliError::Usage(message)) => {
            let _ = writeln!(err, "unitsml: {message}");
            2
        }
        Err(CliError::Unitsml(message)) => {
            let _ = writeln!(err, "unitsml: {message}");
            1
        }
    }
}

fn dispatch(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> Result<i32, CliError> {
    match args.first().map(String::as_str) {
        None | Some("help") | Some("-h") | Some("--help") => {
            puts(out, &help_text(args.get(1).map(String::as_str)));
            Ok(0)
        }
        Some("version") | Some("--version") | Some("-v") => {
            puts(out, VERSION);
            Ok(0)
        }
        Some("parse") => parse_command(&args[1..], out),
        Some("convert") => convert_command(&args[1..], out),
        Some("lookup") => lookup_command(&args[1..], out),
        Some(other) => {
            let _ = writeln!(err, "unitsml: unknown command {other:?}");
            let _ = err.write_all(USAGE.as_bytes());
            Ok(2)
        }
    }
}

#[derive(Default)]
struct Options {
    flags: Vec<&'static str>,
    values: Vec<(&'static str, String)>,
    positionals: Vec<String>,
    help: bool,
}

impl Options {
    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| *flag == name)
    }

    fn last_flag(&self, names: &[&str]) -> Option<&'static str> {
        self.flags
            .iter()
            .rev()
            .copied()
            .find(|flag| names.contains(flag))
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.as_str())
    }

    fn set_value(&mut self, name: &'static str, value: String) {
        if let Some((_, existing)) = self.values.iter_mut().find(|(key, _)| *key == name) {
            *existing = value;
        } else {
            self.values.push((name, value));
        }
    }
}

struct Spec {
    flags: &'static [&'static str],
    values: &'static [&'static str],
}

const PARSE_SPEC: Spec = Spec {
    flags: &["--json"],
    values: &["--format"],
};

const CONVERT_SPEC: Spec = Spec {
    flags: &["--decimal", "--json"],
    values: &["--to", "--equivalence", "--definitions"],
};

const LOOKUP_SPEC: Spec = Spec {
    flags: &["--quantities", "--prefixes", "--dimensions", "--json"],
    values: &[],
};

type Validator = fn(&str, &str, bool, &str) -> Result<(), CliError>;

fn no_validation(_: &str, _: &str, _: bool, _: &str) -> Result<(), CliError> {
    Ok(())
}

fn shown_argument(name: &str, value: &str, inline: bool, argument: &str) -> String {
    if inline {
        argument.to_owned()
    } else {
        format!("{name} {value}")
    }
}

fn validate_parse_option(
    name: &str,
    value: &str,
    inline: bool,
    argument: &str,
) -> Result<(), CliError> {
    if name != "--format" || FORMATS.contains(&value) {
        return Ok(());
    }
    let shown = shown_argument(name, value, inline, argument);
    if REFERENCE_FORMATS.contains(&value) {
        return Err(CliError::usage(format!(
            "invalid argument: {shown} (unitsml-rs has no {value} renderer; supported: {})",
            FORMATS.join(", ")
        )));
    }
    Err(CliError::usage(format!(
        "invalid argument: {shown} (supported: {})",
        FORMATS.join(", ")
    )))
}

fn validate_convert_option(
    name: &str,
    value: &str,
    inline: bool,
    argument: &str,
) -> Result<(), CliError> {
    if name == "--equivalence" && !EQUIVALENCES.contains(&value) {
        let shown = shown_argument(name, value, inline, argument);
        return Err(CliError::usage(format!("invalid argument: {shown}")));
    }
    Ok(())
}

/// Long options (`--name value` or `--name=value`), `-h`/`--help`, `--` ends
/// options, and options and positionals may be interleaved, as the Ruby
/// OptionParser and TS CLIs do.
fn parse_options(argv: &[String], spec: &Spec, validate: Validator) -> Result<Options, CliError> {
    let mut options = Options::default();
    let mut index = 0;
    while index < argv.len() {
        let argument = &argv[index];
        if argument == "--" {
            options
                .positionals
                .extend(argv[index + 1..].iter().cloned());
            break;
        }
        if argument == "-h" || argument == "--help" {
            options.help = true;
            return Ok(options);
        }
        if !argument.starts_with('-') || argument == "-" {
            options.positionals.push(argument.clone());
            index += 1;
            continue;
        }
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (argument.as_str(), None),
        };
        if !name.starts_with("--") {
            return Err(CliError::usage(format!("invalid option: {argument}")));
        }
        if let Some(flag) = spec.flags.iter().find(|flag| **flag == name) {
            if inline.is_some() {
                return Err(CliError::usage(format!("needless argument: {argument}")));
            }
            options.flags.push(*flag);
            index += 1;
            continue;
        }
        if let Some(key) = spec.values.iter().copied().find(|key| *key == name) {
            let value = match inline {
                Some(value) => value.to_owned(),
                None => {
                    index += 1;
                    let Some(value) = argv.get(index) else {
                        return Err(CliError::usage(format!("missing argument: {name}")));
                    };
                    value.clone()
                }
            };
            validate(name, &value, inline.is_some(), argument)?;
            options.set_value(key, value);
            index += 1;
            continue;
        }
        return Err(CliError::usage(format!("invalid option: {name}")));
    }
    Ok(options)
}

fn asciiunits_parser() -> Result<asciiunits::Parser, CliError> {
    asciiunits::Parser::new().map_err(|error| {
        CliError::unitsml(format!(
            "the AsciiUnits parser artifact failed to load: {error}"
        ))
    })
}

struct Expression {
    /// The normalised expression text: the unitsml(...) wrapper, extras and
    /// the Unicode minus sign are handled as unitsml-ruby does.
    text: String,
    /// The AsciiUnits structural model.
    model: Value,
}

fn expression_text(input: &str) -> String {
    let stripped = match input.strip_prefix("unitsml(") {
        Some(rest) => rest.strip_suffix(')').unwrap_or(rest),
        None => input,
    };
    let normalized = stripped.replace('−', "-");
    let has_extras = ["quantity:", "name:", "symbol:", "multiplier:", "value:"]
        .iter()
        .any(|key| normalized.contains(key));
    if has_extras {
        normalized.split(',').next().unwrap_or("").trim().to_owned()
    } else {
        normalized
    }
}

fn parse_expression(parser: &asciiunits::Parser, input: &str) -> Result<Expression, CliError> {
    let text = expression_text(input);
    let model = parser.parse(&text).map_err(|error| {
        let detail = match error {
            asciiunits::Error::Syntax { line, column, .. } => {
                format!("syntax error at line {line}, column {column}")
            }
            other => other.to_string(),
        };
        CliError::unitsml(format!("failed to parse {text:?}: {detail}"))
    })?;
    Ok(Expression { text, model })
}

/// Evaluate a wire ABI request and return its value; refusals become UnitsML
/// errors (exit 1).
fn evaluate(request: Value) -> Result<Value, CliError> {
    let reply = evaluate_json(request.to_string().as_bytes());
    if reply["class"] == "value" {
        return Ok(reply["value"].clone());
    }
    let code = reply["error"]["code"].as_str().unwrap_or("error");
    let detail = reply["error"]["detail"].as_str().unwrap_or("");
    Err(CliError::unitsml(describe_wire_error(code, detail)))
}

/// Turn a wire refusal code and diagnostic into the CLI's error text.
fn describe_wire_error(code: &str, detail: &str) -> String {
    match code {
        "dimension_mismatch" => "dimension mismatch".to_owned(),
        "affine_composition" => "affine composition is not allowed".to_owned(),
        "inexact_power" => "inexact power".to_owned(),
        "resource_limit" => "resource limit".to_owned(),
        "unsupported_operand" => "unsupported operand".to_owned(),
        "scale_operation" => "scale operation not allowed".to_owned(),
        "division_by_zero" => "division by zero".to_owned(),
        "unknown_unit" => argument_message(detail, "UnknownUnit", "unknown unit"),
        "unknown_prefix" => argument_message(detail, "UnknownPrefix", "unknown prefix"),
        "missing_conversion" => {
            argument_message(detail, "MissingConversion", "missing conversion for unit")
        }
        "invalid_register" => argument_message(detail, "InvalidRegister", "invalid register entry"),
        "unsupported_scale" => argument_message(detail, "UnsupportedScale", "unsupported scale"),
        "inconsistent_dimensions" => argument_message(
            detail,
            "InconsistentDimensions",
            "inconsistent dimensions for unit",
        ),
        "invalid_number" => argument_message(detail, "InvalidNumber", "invalid number"),
        _ => detail.to_owned(),
    }
}

/// `UnknownUnit("x")` -> `phrase "x"`; any other detail is returned verbatim.
fn argument_message(detail: &str, variant: &str, phrase: &str) -> String {
    detail
        .strip_prefix(variant)
        .and_then(|rest| rest.strip_prefix('('))
        .and_then(|rest| rest.strip_suffix(')'))
        .map_or_else(
            || detail.to_owned(),
            |argument| format!("{phrase} {argument}"),
        )
}

fn parse_command(argv: &[String], out: &mut dyn Write) -> Result<i32, CliError> {
    let options = parse_options(argv, &PARSE_SPEC, validate_parse_option)?;
    if options.help {
        puts(out, &parse_help());
        return Ok(0);
    }
    let Some(expression) = options.positionals.first() else {
        return Err(CliError::usage("missing argument: EXPRESSION"));
    };
    let parser = asciiunits_parser()?;
    let expression = parse_expression(&parser, expression)?;
    let resolved = evaluate(json!({
        "op": "resolve",
        "left": {"value": "1", "model": expression.model},
    }))?;
    let dimension_id = resolved["dimension_id"].as_str().map(str::to_owned);
    let dimension_vector = if has_sqrt(&expression.model) {
        None
    } else {
        Some(dimension_vector(&resolved["dimensions"])?)
    };
    let kind = primary_kind(&expression.model, &resolved)?;
    let format = options.value("--format");
    let render = match format {
        Some(format) => Some(render_format(&expression.model, format)?),
        None => None,
    };
    if options.flag("--json") {
        let payload = ParsePayload {
            expression: &expression.text,
            norm_text: &expression.text,
            dimension_id: dimension_id.as_deref(),
            dimension_vector,
            quantity_kind: kind.as_deref(),
            format,
            render: render.as_deref(),
        };
        let text = serialize(&payload)?;
        puts(out, &text);
        return Ok(0);
    }
    if let Some(render) = render {
        puts(out, &render);
        return Ok(0);
    }
    let text = [
        format!("norm_text: {}", expression.text),
        format!("dimension:  {}", dimension_id.as_deref().unwrap_or("-")),
        format!("kind:       {}", kind.as_deref().unwrap_or("-")),
    ]
    .join("\n");
    puts(out, &text);
    Ok(0)
}

fn serialize<T: Serialize>(value: &T) -> Result<String, CliError> {
    serde_json::to_string(value)
        .map_err(|error| CliError::unitsml(format!("cannot serialize JSON: {error}")))
}

#[derive(Serialize)]
struct ParsePayload<'a> {
    expression: &'a str,
    norm_text: &'a str,
    dimension_id: Option<&'a str>,
    dimension_vector: Option<BTreeMap<String, Value>>,
    quantity_kind: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    render: Option<&'a str>,
}

/// The AsciiUnits parser represents `sqrt(...)` as a single-field object whose
/// `value` is another model object; the reference CLIs report no dimension
/// vector for sqrt trees.
fn has_sqrt(model: &Value) -> bool {
    match model {
        Value::Array(items) => items.iter().any(has_sqrt),
        Value::Object(map) => {
            if map.len() == 1 && map.get("value").is_some_and(Value::is_object) {
                return true;
            }
            map.values().any(has_sqrt)
        }
        _ => false,
    }
}

/// The wire `dimensions` object as JSON: integer powers as numbers, other
/// exact powers as rational strings ("1/2"), as JSON.generate spells Rational.
fn dimension_vector(dimensions: &Value) -> Result<BTreeMap<String, Value>, CliError> {
    let mut vector = BTreeMap::new();
    let Some(object) = dimensions.as_object() else {
        return Ok(vector);
    };
    for (name, power) in object {
        let text = power.as_str().unwrap_or("0");
        let value = rational(text).map_err(|error| {
            CliError::unitsml(format!("invalid dimension power {text:?}: {error}"))
        })?;
        let entry = if value.is_integer() {
            match value.numer().to_i64() {
                Some(integer) => Value::from(integer),
                None => Value::String(text.to_owned()),
            }
        } else {
            Value::String(text.to_owned())
        };
        vector.insert(name.clone(), entry);
    }
    Ok(vector)
}

/// Whether the structural model is one unit at power 1 (a prefix is allowed:
/// km is still a length unit), as unitsml-ruby's single_unit_record.
fn is_single_unit(model: &Value) -> bool {
    let Some(object) = model.as_object() else {
        return false;
    };
    if object.get("unitName").and_then(Value::as_str).is_none()
        || object
            .keys()
            .any(|key| !matches!(key.as_str(), "unitName" | "prefix" | "powerNumerator"))
    {
        return false;
    }
    match object.get("powerNumerator") {
        None => true,
        Some(power) => power["value"].as_str() == Some("1"),
    }
}

fn primary_kind(model: &Value, resolved: &Value) -> Result<Option<String>, CliError> {
    if !is_single_unit(model) {
        return Ok(None);
    }
    let Some(terms) = resolved["terms"].as_array() else {
        return Ok(None);
    };
    if terms.len() != 1 {
        return Ok(None);
    }
    let Some(unit) = terms[0]["unit"].as_str() else {
        return Ok(None);
    };
    primary_kind_for_unit(unit)
}

fn primary_kind_for_unit(unit: &str) -> Result<Option<String>, CliError> {
    match QuantityKind::primary_for_unit(unit) {
        Ok(kind) => Ok(kind.and_then(|kind| kind.name().map(str::to_owned))),
        Err(error) => Err(CliError::unitsml(error.to_string())),
    }
}

fn render_format(model: &Value, format: &str) -> Result<String, CliError> {
    match format {
        "ucum" => to_ucum_model(model).map_err(|error| CliError::unitsml(error.to_string())),
        other => Err(CliError::usage(format!(
            "invalid argument: --format {other} (supported: {})",
            FORMATS.join(", ")
        ))),
    }
}

fn convert_command(argv: &[String], out: &mut dyn Write) -> Result<i32, CliError> {
    let options = parse_options(argv, &CONVERT_SPEC, validate_convert_option)?;
    if options.help {
        puts(out, &convert_help());
        return Ok(0);
    }
    if options.positionals.len() < 2 {
        return Err(CliError::usage("missing argument: VALUE UNIT"));
    }
    let Some(target) = options.value("--to") else {
        return Err(CliError::usage("missing argument: --to"));
    };
    let value_text = &options.positionals[0];
    if rational(value_text).is_err() {
        return Err(CliError::usage(format!(
            "invalid argument: value {value_text:?}"
        )));
    }
    let parser = asciiunits_parser()?;
    let unit = parse_expression(&parser, &options.positionals[1])?;
    let target = parse_expression(&parser, target)?;
    let definitions = match options.value("--definitions") {
        Some(path) => Some(load_definitions(Path::new(path))?),
        None => None,
    };
    let mut request = json!({
        "op": "convert",
        "left": {"value": value_text, "model": unit.model},
        "right": {"model": target.model},
    });
    if let Some(equivalence) = options.value("--equivalence") {
        request["equivalence"] = json!(equivalence);
    }
    if let Some((key, xml)) = definitions {
        request["definitions"] = json!([{"key": key, "xml": xml}]);
    }
    let result = evaluate(request)?;
    let magnitude = result["magnitude"]
        .as_str()
        .ok_or_else(|| CliError::unitsml("the conversion returned no magnitude"))?;
    let decimal = decimal_text(magnitude)?;
    if options.flag("--json") {
        let payload = ConvertPayload {
            value: magnitude,
            decimal: &decimal,
            unit: &target.text,
        };
        let text = serialize(&payload)?;
        puts(out, &text);
        return Ok(0);
    }
    let value = if options.flag("--decimal") {
        &decimal
    } else {
        magnitude
    };
    puts(out, &format!("{value} {}", target.text));
    Ok(0)
}

#[derive(Serialize)]
struct ConvertPayload<'a> {
    value: &'a str,
    decimal: &'a str,
    unit: &'a str,
}

fn decimal_text(magnitude: &str) -> Result<String, CliError> {
    let value = rational(magnitude).map_err(|error| {
        CliError::unitsml(format!("invalid result magnitude {magnitude:?}: {error}"))
    })?;
    let float = value
        .to_f64()
        .ok_or_else(|| CliError::unitsml(format!("cannot represent {magnitude} as a float")))?;
    Ok(format!("{float}"))
}

/// Read a UnitsML Unit document whose `xml:id` names the unit and whose
/// `Float64ConversionFrom` definition applies to it, as the unitsml-ruby
/// `--definitions` option.
fn load_definitions(path: &Path) -> Result<(String, String), CliError> {
    let xml = std::fs::read_to_string(path).map_err(|error| {
        CliError::usage(format!(
            "--definitions cannot read {}: {error}",
            path.display()
        ))
    })?;
    let needs = || CliError::usage("--definitions needs a Unit xml:id and a Float64ConversionFrom");
    let document = roxmltree::Document::parse(&xml).map_err(|_| needs())?;
    let unit_id = document
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "Unit")
        .and_then(|unit| unit.attribute("id").map(str::to_owned));
    let has_float64 = document
        .descendants()
        .any(|node| node.is_element() && node.tag_name().name() == "Float64ConversionFrom");
    match unit_id {
        Some(id) if has_float64 => Ok((id, xml)),
        _ => Err(needs()),
    }
}

fn lookup_command(argv: &[String], out: &mut dyn Write) -> Result<i32, CliError> {
    let options = parse_options(argv, &LOOKUP_SPEC, no_validation)?;
    if options.help {
        puts(out, LOOKUP_HELP);
        return Ok(0);
    }
    let Some(query) = options.positionals.first() else {
        return Err(CliError::usage("missing argument: QUERY"));
    };
    let collection = match options.last_flag(&COLLECTION_FLAGS) {
        Some("--quantities") => "quantities",
        Some("--prefixes") => "prefixes",
        Some("--dimensions") => "dimensions",
        _ => "units",
    };
    let record = match collection {
        "units" => find_unit(query),
        "quantities" => find_quantity(query),
        "prefixes" => find_prefix(query),
        "dimensions" => find_dimension(query),
        _ => None,
    };
    let Some(record) = record else {
        return Err(CliError::unitsml(format!(
            "no {collection} record matches {query:?}"
        )));
    };
    let text = if options.flag("--json") {
        lookup_json(record, collection)?
    } else {
        lookup_text(record, collection)?
    };
    puts(out, &text);
    Ok(0)
}

fn names_match(record: &Value, needle: &str) -> bool {
    record["names"].as_array().is_some_and(|names| {
        names.iter().any(|name| {
            name["value"]
                .as_str()
                .is_some_and(|value| value.to_lowercase() == needle)
        })
    })
}

/// A unit by symbol id, then identifier, then name (current units before
/// historic ones, so a historic symbol never shadows the unit in force).
fn find_unit(query: &str) -> Option<&'static Value> {
    if let Some(record) = find(Lookup::UnitSymbol, query) {
        return Some(record);
    }
    if let Some(record) = find(Lookup::UnitId, query) {
        return Some(record);
    }
    let needle = query.to_lowercase();
    let units = records(Collection::Units);
    units
        .iter()
        .filter(|unit| unit["status"] != "historic")
        .chain(units.iter().filter(|unit| unit["status"] == "historic"))
        .find(|unit| names_match(unit, &needle))
}

/// A quantity by identifier, then its short slug or English name.
fn find_quantity(query: &str) -> Option<&'static Value> {
    if let Some(record) = find(Lookup::QuantityId, query) {
        return Some(record);
    }
    let needle = query.to_lowercase();
    if needle.trim().is_empty() {
        return None;
    }
    records(Collection::Quantities).iter().find(|quantity| {
        quantity["short"]
            .as_str()
            .is_some_and(|short| short.to_lowercase() == needle)
            || quantity["names"].as_array().is_some_and(|names| {
                names.iter().any(|name| {
                    name["lang"] == "en"
                        && name["value"]
                            .as_str()
                            .is_some_and(|value| value.to_lowercase() == needle)
                })
            })
    })
}

/// A prefix by ASCII symbol, identifier, then name.
fn find_prefix(query: &str) -> Option<&'static Value> {
    if let Some(record) = find(Lookup::PrefixSymbol, query) {
        return Some(record);
    }
    if let Some(record) = find(Lookup::PrefixId, query) {
        return Some(record);
    }
    let needle = query.to_lowercase();
    records(Collection::Prefixes)
        .iter()
        .find(|prefix| names_match(prefix, &needle))
}

/// A dimension by identifier, then short slug or name.
fn find_dimension(query: &str) -> Option<&'static Value> {
    if let Some(record) = find(Lookup::DimensionId, query) {
        return Some(record);
    }
    let needle = query.to_lowercase();
    records(Collection::Dimensions).iter().find(|dimension| {
        dimension["short"]
            .as_str()
            .is_some_and(|short| short.to_lowercase() == needle)
            || names_match(dimension, &needle)
    })
}

fn lookup_text(record: &Value, collection: &str) -> Result<String, CliError> {
    let lines: Vec<(&str, String)> = match collection {
        "units" => vec![
            ("unit", record["short"].as_str().unwrap_or("").to_owned()),
            ("names", names_list(record).join(", ")),
            ("symbols", symbol_ids(record).join(", ")),
            ("ids", identifier_list(record).join(", ")),
            (
                "kind",
                unit_primary_kind(record)?.unwrap_or_else(|| "-".to_owned()),
            ),
            ("scale", reference_text(&record["scale_reference"])),
            ("system", reference_text(&record["unit_system_reference"])),
            ("root", inspect_root(&record["root"])),
        ],
        "quantities" => vec![
            (
                "quantity",
                record["short"].as_str().unwrap_or("-").to_owned(),
            ),
            ("names", names_list(record).join(", ")),
            ("ids", identifier_list(record).join(", ")),
            ("dimension", reference_id(&record["dimension_reference"])),
        ],
        "prefixes" => vec![
            ("prefix", record["short"].as_str().unwrap_or("").to_owned()),
            ("symbols", prefix_symbol_names(record).join(", ")),
            (
                "value",
                format!(
                    "{}^{}",
                    display_value(&record["base"]),
                    display_value(&record["power"])
                ),
            ),
            ("ids", identifier_list(record).join(", ")),
        ],
        "dimensions" => vec![
            ("dimension", record["id"].as_str().unwrap_or("-").to_owned()),
            ("short", record["short"].as_str().unwrap_or("-").to_owned()),
            ("names", names_list(record).join(", ")),
        ],
        _ => Vec::new(),
    };
    Ok(lines_to_text(&lines))
}

fn lookup_json(record: &Value, collection: &str) -> Result<String, CliError> {
    let names = names_list(record);
    let ids = identifier_list(record);
    let short = record["short"].as_str();
    if collection == "units" {
        let payload = UnitLookupJson {
            collection,
            short,
            names,
            ids,
            symbols: symbol_ids(record),
            quantity_kind: unit_primary_kind(record)?,
            scale: reference_text(&record["scale_reference"]),
            system: reference_text(&record["unit_system_reference"]),
            root: record.get("root").cloned().unwrap_or(Value::Null),
        };
        serialize(&payload)
    } else {
        let payload = LookupJson {
            collection,
            short,
            names,
            ids,
        };
        serialize(&payload)
    }
}

#[derive(Serialize)]
struct LookupJson<'a> {
    collection: &'a str,
    short: Option<&'a str>,
    names: Vec<String>,
    ids: Vec<String>,
}

#[derive(Serialize)]
struct UnitLookupJson<'a> {
    collection: &'a str,
    short: Option<&'a str>,
    names: Vec<String>,
    ids: Vec<String>,
    symbols: Vec<String>,
    quantity_kind: Option<String>,
    scale: String,
    system: String,
    root: Value,
}

fn unit_primary_kind(record: &Value) -> Result<Option<String>, CliError> {
    let Some(unit_id) = record.pointer("/identifiers/0/id").and_then(Value::as_str) else {
        return Ok(None);
    };
    primary_kind_for_unit(unit_id)
}

fn names_list(record: &Value) -> Vec<String> {
    let mut names = Vec::new();
    for name in record["names"].as_array().into_iter().flatten() {
        if let Some(value) = name["value"].as_str() {
            if !names.iter().any(|seen| seen == value) {
                names.push(value.to_owned());
            }
        }
    }
    names
}

fn symbol_ids(record: &Value) -> Vec<String> {
    record["symbols"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|symbol| symbol["id"].as_str().unwrap_or("").to_owned())
        .collect()
}

fn prefix_symbol_names(record: &Value) -> Vec<String> {
    record["symbols"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|symbol| symbol["ascii"].as_str().unwrap_or("").to_owned())
        .collect()
}

fn identifier_list(record: &Value) -> Vec<String> {
    record["identifiers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|identifier| {
            format!(
                "{}:{}",
                identifier["type"].as_str().unwrap_or(""),
                identifier["id"].as_str().unwrap_or("")
            )
        })
        .collect()
}

/// A nil, array or single reference's ids joined with ", ".
fn reference_text(reference: &Value) -> String {
    match reference {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| item["id"].as_str())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(_) => reference["id"].as_str().unwrap_or("").to_owned(),
        _ => String::new(),
    }
}

fn reference_id(reference: &Value) -> String {
    reference["id"].as_str().unwrap_or("-").to_owned()
}

fn display_value(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(true) => "true".to_owned(),
        Value::Bool(false) => "false".to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Ruby's `value.inspect` for the scalar `root` flag (nil prints "nil").
fn inspect_root(value: &Value) -> String {
    match value {
        Value::Null => "nil".to_owned(),
        Value::Bool(true) => "true".to_owned(),
        Value::Bool(false) => "false".to_owned(),
        Value::String(text) => format!("{text:?}"),
        other => other.to_string(),
    }
}

/// `label:` padded to 11 columns, one line per field, as the reference CLIs.
fn lines_to_text(lines: &[(&str, String)]) -> String {
    lines
        .iter()
        .map(|(label, value)| format!("{:<11}{value}", format!("{label}:")))
        .collect::<Vec<_>>()
        .join("\n")
}
