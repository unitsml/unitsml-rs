use crate::definition::{Definition, Definitions, DocumentUnits, ResolvedInitialUnit};
#[cfg(feature = "render")]
use crate::render::{
    decode_extras, decode_render_options, render_model, RenderError, RenderFormat,
};
use crate::IdentifiedQuantity;
use crate::{
    from_ucum, rational, terms_from_asciiunits, to_ucum, to_ucum_model, Error, Quantity, Rational,
    Register, Registration, Scale, Unit, UnitTerm,
};
use serde_json::{json, Map, Value};
use std::cmp::Ordering;

/// Evaluate the version-1 structural JSON request. All numeric fields use
/// exact strings. The result class is value, indeterminate, or error.
pub fn evaluate_json(input: &[u8]) -> Value {
    if input.len() > 1024 * 1024 {
        return refusal("error", "resource_limit", "request exceeds 1 MiB");
    }
    let result = serde_json::from_slice::<Value>(input)
        .map_err(|error| WireError::Invalid(error.to_string()))
        .and_then(|value| evaluate(&value));
    match result {
        Ok(value) => json!({"abi_version":1,"class":"value","value":value}),
        Err(WireError::Algebra(error)) => {
            refusal(error.result_class(), code(&error), &error.to_string())
        }
        Err(WireError::Invalid(detail)) => refusal("error", "invalid_request", &detail),
        #[cfg(feature = "render")]
        Err(WireError::Render(error)) => refusal("error", error.code(), &error.to_string()),
    }
}

pub(crate) fn refusal(class: &str, code: &str, detail: &str) -> Value {
    json!({"abi_version":1,"class":class,"error":{"code":code,"detail":detail}})
}

#[derive(Debug)]
pub enum WireError {
    Algebra(Error),
    Invalid(String),
    #[cfg(feature = "render")]
    Render(RenderError),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Algebra(error) => error.fmt(formatter),
            Self::Invalid(detail) => formatter.write_str(detail),
            #[cfg(feature = "render")]
            Self::Render(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for WireError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Algebra(error) => Some(error),
            Self::Invalid(_) => None,
            #[cfg(feature = "render")]
            Self::Render(error) => Some(error),
        }
    }
}

impl From<Error> for WireError {
    fn from(value: Error) -> Self {
        Self::Algebra(value)
    }
}

#[cfg(feature = "render")]
impl From<RenderError> for WireError {
    fn from(value: RenderError) -> Self {
        Self::Render(value)
    }
}

#[cfg(feature = "render")]
/// Decode the `render` operation: `format` plus an operand with a parsed
/// AsciiUnits `model`, the expression `text`, optional `extras`, and optional
/// `options`.
fn evaluate_render(request: &Value) -> Result<Value, WireError> {
    let format = text(&request["format"], "format")?;
    let format = RenderFormat::from_name(format).ok_or_else(|| invalid("format"))?;
    let operand = request.get("left").ok_or_else(|| invalid("left"))?;
    fields(
        operand,
        &["model", "text", "extras", "options"],
        "operand fields",
    )?;
    let model = operand
        .get("model")
        .ok_or_else(|| invalid("operand.model"))?;
    if !model.is_object() {
        return Err(invalid("operand.model"));
    }
    let expression = match operand.get("text") {
        None | Some(Value::Null) => "",
        Some(value) => text(value, "operand.text")?,
    };
    let extras = decode_extras(operand.get("extras")).map_err(WireError::Invalid)?;
    let options = decode_render_options(operand.get("options")).map_err(WireError::Invalid)?;
    let rendered = render_model(model, expression, &extras, &options, format)?;
    Ok(Value::String(rendered))
}

fn invalid(field: &str) -> WireError {
    WireError::Invalid(format!("invalid or missing {field}"))
}

fn fields(value: &Value, allowed: &[&str], field: &str) -> Result<(), WireError> {
    let object = value.as_object().ok_or_else(|| invalid(field))?;
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid(field));
    }
    Ok(())
}

fn text<'a>(value: &'a Value, field: &str) -> Result<&'a str, WireError> {
    value.as_str().ok_or_else(|| invalid(field))
}

fn number(value: &Value, field: &str) -> Result<Rational, WireError> {
    Ok(rational(text(value, field)?)?)
}

/// Decode caller-owned conversion overrides using the structural ABI-v1
/// array format. Missing entries select an independent default register.
/// No partially populated register escapes when a field or definition fails.
pub fn decode_register(entries: Option<&Value>) -> Result<Register, WireError> {
    let mut db = Register::default();
    if let Some(entries) = entries {
        let entries = entries.as_array().ok_or_else(|| invalid("register"))?;
        if entries.len() > 256 {
            return Err(Error::ResourceLimit.into());
        }
        for entry in entries {
            fields(
                entry,
                &["unit", "dimensions", "factor", "offset"],
                "register entry fields",
            )?;
            let id = text(&entry["unit"], "register.unit")?;
            let dimensions = entry["dimensions"]
                .as_object()
                .ok_or_else(|| invalid("register.dimensions"))?;
            let dimensions = dimensions
                .iter()
                .map(|(name, value)| {
                    Ok((name.clone(), number(value, "register.dimensions exponent")?))
                })
                .collect::<Result<_, WireError>>()?;
            let factor = number(&entry["factor"], "register.factor")?;
            let offset = entry
                .get("offset")
                .map(|value| number(value, "register.offset"))
                .transpose()?
                .unwrap_or_default();
            db.insert(
                id,
                Registration {
                    dimensions,
                    factor,
                    offset,
                },
            )?;
        }
    }
    Ok(db)
}

/// Decode caller conversion definitions using the structural ABI-v1 array
/// format: `{"key", "xml"}` entries mapping a unit identifier or symbol to a
/// UnitsML conversion element. Missing entries select no definitions.
/// Non-executable kinds (`SpecialConversionFrom`, `WSDLConversionFrom`) and
/// malformed XML refuse with their conversion error.
pub fn decode_definitions(entries: Option<&Value>) -> Result<Definitions, WireError> {
    let mut definitions = Definitions::new();
    if let Some(entries) = entries {
        let entries = entries.as_array().ok_or_else(|| invalid("definitions"))?;
        if entries.len() > 256 {
            return Err(Error::ResourceLimit.into());
        }
        for entry in entries {
            fields(entry, &["key", "xml"], "definition fields")?;
            let key = text(&entry["key"], "definition.key")?;
            let xml = text(&entry["xml"], "definition.xml")?;
            definitions.insert(key, Definition::from_xml(xml, DocumentUnits::new())?);
        }
    }
    Ok(definitions)
}

fn document_units(value: Option<&Value>) -> Result<DocumentUnits, WireError> {
    match value {
        None => Ok(DocumentUnits::new()),
        Some(Value::Object(entries)) => Ok(entries
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()),
        Some(_) => Err(invalid("document_units")),
    }
}

fn evaluate_definition(request: &Value) -> Result<Value, WireError> {
    let xml = text(&request["xml"], "xml")?;
    let definition = Definition::from_xml(xml, document_units(request.get("document_units"))?)?;
    let model = definition.model();
    // Keys are inserted in sorted order: the reply bytes are identical
    // whether serde_json's map is a BTreeMap (default) or an IndexMap
    // (`preserve_order`, enabled when the optional CLI parser or the MathML
    // mml stack joins a build).
    let mut output = json!({
        "exact": definition.exact(),
        "id": &model.id,
        "initial_unit": &model.initial_unit,
        "kind": model.kind.element_name(),
        "lexical": {
            "divisor": model.lexical_decimal("divisor"),
            "final_addend": model.lexical_decimal("final_addend"),
            "initial_addend": model.lexical_decimal("initial_addend"),
            "multiplicand": model.lexical_decimal("multiplicand"),
        },
    });
    match (request.get("direction"), request.get("input")) {
        (None, None) => {}
        (Some(direction), Some(input)) => {
            let direction = text(direction, "direction")?;
            let apply = match direction {
                "forward" => Definition::forward,
                "inverse" => Definition::inverse,
                _ => return Err(invalid("direction")),
            };
            let input = number(input, "input")?;
            output["value"] = json!(apply(&definition, &input)?.to_string());
        }
        (Some(_), None) => return Err(invalid("input")),
        (None, Some(_)) => return Err(invalid("direction")),
    }
    Ok(output)
}

fn resolve_initial_unit(request: &Value) -> Result<Value, WireError> {
    let xml = text(&request["xml"], "xml")?;
    let definition = Definition::from_xml(xml, document_units(request.get("document_units"))?)?;
    Ok(match definition.resolve_initial_unit()? {
        ResolvedInitialUnit::Document(value) => json!({
            "document_unit": value,
            "source": "document",
        }),
        ResolvedInitialUnit::Register(record) => {
            let identifiers: Vec<&str> = record
                .get("identifiers")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|identifier| identifier.get("id").and_then(Value::as_str))
                .collect();
            let symbol = record
                .get("symbols")
                .and_then(Value::as_array)
                .and_then(|symbols| symbols.first())
                .and_then(|symbol| symbol.get("id"))
                .cloned()
                .unwrap_or(Value::Null);
            json!({
                "id": identifiers.first().copied(),
                "identifiers": identifiers,
                "source": "register",
                "symbol": symbol,
            })
        }
    })
}

fn evaluate(request: &Value) -> Result<Value, WireError> {
    fields(
        request,
        &[
            "op",
            "left",
            "right",
            "scalar",
            "register",
            "equivalence",
            "code",
            "definitions",
            "document_units",
            "xml",
            "direction",
            "input",
            "format",
        ],
        "request fields",
    )?;
    let op = text(&request["op"], "op")?;
    let mut db = decode_register(request.get("register"))?;
    db.set_definitions(decode_definitions(request.get("definitions"))?);
    #[cfg(feature = "render")]
    if op == "render" {
        return evaluate_render(request);
    }
    if op == "definition" {
        return evaluate_definition(request);
    }
    if op == "resolve_initial_unit" {
        return resolve_initial_unit(request);
    }
    if op == "identify" {
        let left = &request["left"];
        let unit = db.identify(&unit_terms(left)?)?;
        let quantity = IdentifiedQuantity::new(number(&left["value"], "operand.value")?, unit);
        return Ok(json!({
            "magnitude": quantity.magnitude().to_string(),
            "terms": terms_json(quantity.unit().terms()),
        }));
    }
    if op == "to_ucum" {
        return Ok(json!(to_ucum_operand(&request["left"])?));
    }
    if op == "from_ucum" {
        let code = text(&request["code"], "code")?;
        let terms = db.identify(&from_ucum(code)?)?;
        return Ok(json!({"terms": terms_json(terms.terms())}));
    }
    if op == "canonical" {
        let resolved = db.resolve(&unit_terms(&request["left"])?)?;
        return Ok(json!({
            "factor": resolved.factor().to_string(),
            "offset": resolved.offset().to_string(),
        }));
    }
    let left = quantity(&db, &request["left"])?;
    let right = || quantity(&db, &request["right"]);
    let scalar = || number(&request["scalar"], "scalar");
    let output = match op {
        "resolve" => left,
        "convert" => {
            let target = unit(&db, &request["right"])?;
            match request.get("equivalence") {
                Some(equivalence) => {
                    left.convert_with_equivalence(&target, text(equivalence, "equivalence")?)?
                }
                None => left.convert(&target)?,
            }
        }
        "add" => left.add(&right()?)?,
        "subtract" => left.subtract(&right()?)?,
        "multiply" => left.multiply(&right()?)?,
        "divide" => left.divide(&right()?)?,
        "scale" => left.scale_by(&scalar()?)?,
        "divide_by" => left.divide_by(&scalar()?)?,
        "compare" => {
            let order = match left.compare(&right()?)? {
                Ordering::Less => -1,
                Ordering::Equal => 0,
                Ordering::Greater => 1,
            };
            return Ok(json!(order));
        }
        "ratio" => return Ok(json!(left.ratio(&right()?)?.to_string())),
        _ => return Err(invalid("op")),
    };
    let dimensions: Map<_, _> = output
        .unit()
        .dimensions()
        .iter()
        .map(|(name, power)| (name.clone(), json!(power.to_string())))
        .collect();
    let scale = match output.scale() {
        Scale::Ratio => "ratio",
        Scale::Interval => "interval",
        Scale::Difference => "difference",
    };
    Ok(json!({
        "canonical_magnitude": output.canonical_magnitude().to_string(),
        "dimension_id": output.unit().dimension_id(),
        "dimensions": dimensions,
        "magnitude": output.magnitude().to_string(),
        "scale": scale,
        "terms": terms_json(output.unit().terms()),
    }))
}

fn quantity(db: &Register, value: &Value) -> Result<Quantity, WireError> {
    let unit = unit(db, value)?;
    let magnitude = number(&value["value"], "operand.value")?;
    let difference = value
        .get("difference")
        .map(|value| value.as_bool().ok_or_else(|| invalid("operand.difference")))
        .transpose()?
        .unwrap_or(false);
    Ok(if difference {
        Quantity::difference(magnitude, unit)
    } else {
        Quantity::new(magnitude, unit)
    })
}

/// `to_ucum` takes an operand with `model` or `terms`; the value is ignored.
fn to_ucum_operand(value: &Value) -> Result<String, WireError> {
    fields(
        value,
        &["value", "terms", "model", "difference"],
        "operand fields",
    )?;
    match (value.get("model"), value.get("terms")) {
        (Some(_), Some(_)) => Err(invalid("operand has both model and terms")),
        (Some(model), None) => Ok(to_ucum_model(model)?),
        (None, Some(_)) => Ok(to_ucum(&unit_terms(value)?)?),
        (None, None) => Ok(to_ucum(&[])?),
    }
}

fn terms_json(terms: &[UnitTerm]) -> Vec<Value> {
    terms
        .iter()
        .map(|term| {
            json!({
                "power": term.power.to_string(),
                "prefix": term.prefix,
                "unit": term.unit,
            })
        })
        .collect()
}

fn unit(db: &Register, value: &Value) -> Result<Unit, WireError> {
    Ok(db.resolve(&unit_terms(value)?)?)
}

fn unit_terms(value: &Value) -> Result<Vec<UnitTerm>, WireError> {
    fields(
        value,
        &["value", "terms", "model", "difference"],
        "operand fields",
    )?;
    Ok(match (value.get("model"), value.get("terms")) {
        (Some(_), Some(_)) => return Err(invalid("operand has both model and terms")),
        (Some(model), None) => terms_from_asciiunits(model)?,
        (None, Some(terms)) => {
            let terms = terms.as_array().ok_or_else(|| invalid("operand.terms"))?;
            if terms.len() > 256 {
                return Err(Error::ResourceLimit.into());
            }
            terms
                .iter()
                .map(|term| {
                    fields(term, &["unit", "prefix", "power"], "unit term fields")?;
                    let mut output = UnitTerm::new(text(&term["unit"], "term.unit")?);
                    if let Some(prefix) = term.get("prefix").filter(|value| !value.is_null()) {
                        output.prefix = Some(text(prefix, "term.prefix")?.to_owned());
                    }
                    if let Some(power) = term.get("power") {
                        output.power = number(power, "term.power")?;
                    }
                    Ok(output)
                })
                .collect::<Result<_, WireError>>()?
        }
        (None, None) => Vec::new(),
    })
}

fn code(error: &Error) -> &'static str {
    match error {
        Error::UnsupportedOperand => "unsupported_operand",
        Error::UnknownUnit(_) => "unknown_unit",
        Error::UnknownPrefix(_) => "unknown_prefix",
        Error::MissingConversion(_) => "missing_conversion",
        Error::InvalidRegister(_) => "invalid_register",
        Error::InconsistentDimensions(_) => "inconsistent_dimensions",
        Error::UnsupportedScale(_) => "unsupported_scale",
        Error::ScaleOperation { .. } => "scale_operation",
        Error::DimensionMismatch => "dimension_mismatch",
        Error::AffineComposition => "affine_composition",
        Error::InexactPower => "inexact_power",
        Error::UnknownEquivalence(_) => "unknown_equivalence",
        Error::UnclassifiableDimension { .. } => "unclassifiable_dimension",
        Error::EquivalenceMismatch { .. } => "equivalence_mismatch",
        Error::EquivalenceDifference(_) => "equivalence_difference",
        Error::Conversion(_) => "conversion_error",
        Error::Ucum(_) => "ucum_error",
        Error::InvalidNumber(_) => "invalid_number",
        Error::ResourceLimit => "resource_limit",
        Error::DivisionByZero => "division_by_zero",
    }
}
