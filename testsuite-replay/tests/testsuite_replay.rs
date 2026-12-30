//! Replays the pinned unitsml-testsuite corpora that unitsml-ruby replays.
//!
//! Set `UNITSML_TESTSUITE_DIR` to a unitsml-testsuite checkout at the commit
//! in unitsml-ruby `spec/fixtures/testsuite-pin.yml`. CI checks it out at
//! that commit. Without the variable the tests skip locally and fail on CI.
//!
//! Textual unit expressions go through the AsciiUnits Rust parser, then the
//! JSON wire entry point, which is the path unitsml-python takes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use asciiunits::Parser;
use serde_json::{json, Value};
use unitsml_rs::{evaluate_json, rational, Rational};

fn testsuite_root(relative: &str) -> Option<PathBuf> {
    let Some(root) = std::env::var_os("UNITSML_TESTSUITE_DIR") else {
        assert!(
            std::env::var_os("CI").is_none(),
            "UNITSML_TESTSUITE_DIR must be set on CI"
        );
        eprintln!("UNITSML_TESTSUITE_DIR unset: skipping {relative}");
        return None;
    };
    Some(PathBuf::from(root))
}

fn read_corpus(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    serde_json::from_str(&text).unwrap()
}

fn corpus(relative: &str) -> Option<Value> {
    let root = testsuite_root(relative)?;
    Some(read_corpus(&root.join(relative)))
}

/// The newest `v<N>/<file>` generation present beside `<dir>/<file>`, or the
/// unversioned file at the root when no generation exists (append-only
/// generations, as unitsml-ruby replays them).
fn newest_generation(dir: &Path, file: &str) -> PathBuf {
    let mut newest: Option<(u64, PathBuf)> = None;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let Some(number) = name
                .strip_prefix('v')
                .and_then(|number| number.parse::<u64>().ok())
            else {
                continue;
            };
            let candidate = entry.path().join(file);
            if candidate.is_file() && newest.as_ref().map_or(true, |(seen, _)| number > *seen) {
                newest = Some((number, candidate));
            }
        }
    }
    newest
        .map(|(_, path)| path)
        .unwrap_or_else(|| dir.join(file))
}

fn corpus_generation(dir: &str, file: &str) -> Option<Value> {
    let root = testsuite_root(&format!("{dir}/{file}"))?;
    let path = newest_generation(&root.join(dir), file);
    assert!(path.is_file(), "missing corpus {path:?}");
    Some(read_corpus(&path))
}

struct Replay {
    parser: Parser,
}

impl Replay {
    fn new() -> Self {
        Self {
            parser: Parser::new().expect("AsciiUnits artifact"),
        }
    }

    fn operand(&self, value: Option<&str>, expression: Option<&str>) -> Value {
        let mut operand = json!({});
        if let Some(value) = value {
            operand["value"] = json!(value);
        }
        if let Some(expression) = expression {
            operand["model"] = self.parser.parse(expression).expect(expression);
        }
        operand
    }

    fn wire(&self, request: Value) -> Value {
        evaluate_json(request.to_string().as_bytes())
    }

    fn value(&self, request: Value) -> Value {
        let reply = self.wire(request.clone());
        assert_eq!(reply["class"], "value", "{request} -> {reply}");
        reply["value"].clone()
    }

    fn refusal(&self, request: Value) -> (String, String) {
        let reply = self.wire(request.clone());
        assert_ne!(reply["class"], "value", "{request} -> {reply}");
        (
            reply["class"].as_str().unwrap().to_owned(),
            reply["error"]["code"].as_str().unwrap().to_owned(),
        )
    }

    fn resolved_terms(&self, unit: &str) -> Value {
        self.value(json!({"op":"resolve","left":self.operand(Some("1"), Some(unit))}))["terms"]
            .clone()
    }
}

fn exact(text: &str) -> Rational {
    rational(text).unwrap_or_else(|_| panic!("not an exact number: {text}"))
}

fn result_operand(value: &Value) -> Value {
    json!({
        "value": value["magnitude"],
        "terms": value["terms"],
        "difference": value["scale"] == "difference",
    })
}

fn pair(given: &Value) -> (&str, &str) {
    (given[0].as_str().unwrap(), given[1].as_str().unwrap())
}

/// F40 result: exact rational, dimension id and vector, scale, target terms.
fn assert_quantity(
    replay: &Replay,
    id: &str,
    result: &Value,
    expected: &Value,
    unit: Option<&str>,
    scale: Option<&str>,
) {
    let want = expected["value"]["rational"].as_str().unwrap();
    assert_eq!(
        exact(result["magnitude"].as_str().unwrap()),
        exact(want),
        "{id}"
    );
    assert_eq!(result["dimension_id"], expected["dimension_id"], "{id}");
    let dimensions: serde_json::Map<String, Value> = expected["dimension_vector"]
        .as_object()
        .map(|vector| {
            vector
                .iter()
                .map(|(name, power)| (name.clone(), json!(power.to_string())))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(result["dimensions"], Value::Object(dimensions), "{id}");
    let want_scale = scale.unwrap_or_else(|| expected["scale"].as_str().unwrap());
    assert_eq!(result["scale"], want_scale, "{id}");
    match unit {
        None => assert_eq!(result["terms"], json!([]), "{id}"),
        Some(unit) => assert_eq!(result["terms"], replay.resolved_terms(unit), "{id}"),
    }
}

#[test]
fn f40_unitsml_quantities_match_ruby() {
    let Some(data) = corpus_generation("corpora/features", "unitsml-quantities.json") else {
        return;
    };
    let replay = Replay::new();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 39);
    for row in cases {
        let id = row["id"].as_str().unwrap();
        let given = &row["input"];
        let expected = &row["result"];
        let text = |key: &str| given[key].as_str();
        match row["kind"].as_str().unwrap() {
            "convert" => {
                let result = replay.value(json!({
                    "op": "convert",
                    "left": replay.operand(text("value"), text("unit")),
                    "right": replay.operand(None, text("target")),
                }));
                assert_quantity(&replay, id, &result, expected, text("target"), None);
            }
            "dimension" => {
                let value = text("value").or(Some("1"));
                let result = replay
                    .value(json!({"op":"resolve","left":replay.operand(value, text("unit"))}));
                if id == "dim-1" {
                    // The historical Ruby call crashed; the structural profile has a dimensionless unit.
                    assert_eq!(row["error_class"], "NoMethodError");
                    assert_eq!(
                        result,
                        json!({
                            "magnitude": "1", "canonical_magnitude": "1", "dimension_id": null,
                            "dimensions": {}, "scale": "ratio",
                            "terms": [{"unit": "NISTu61", "prefix": null, "power": "1"}],
                        })
                    );
                } else {
                    assert_quantity(&replay, id, &result, expected, text("unit"), None);
                }
            }
            "difference" => {
                let (high, high_unit) = pair(&given["high"]);
                let (low, low_unit) = pair(&given["low"]);
                let delta = replay.value(json!({
                    "op": "subtract",
                    "left": replay.operand(Some(high), Some(high_unit)),
                    "right": replay.operand(Some(low), Some(low_unit)),
                }));
                let converted = replay.value(json!({
                    "op": "convert",
                    "left": result_operand(&delta),
                    "right": replay.operand(None, text("target")),
                }));
                // The source records lost scale typing; the exact difference survives conversion.
                assert_eq!(expected["scale"], "ratio");
                assert_quantity(
                    &replay,
                    id,
                    &converted,
                    expected,
                    text("target"),
                    Some("difference"),
                );
            }
            "product" => {
                let (lv, lu) = pair(&given["left"]);
                let (rv, ru) = pair(&given["right"]);
                let product = replay.value(json!({
                    "op": "multiply",
                    "left": replay.operand(Some(lv), Some(lu)),
                    "right": replay.operand(Some(rv), Some(ru)),
                }));
                let unit = expected["product"]["unit"].as_str();
                assert_quantity(&replay, id, &product, &expected["product"], unit, None);
                for (field, unit) in [("to_W", "W"), ("to_kW", "kW")] {
                    let converted = replay.value(json!({
                        "op": "convert",
                        "left": result_operand(&product),
                        "right": replay.operand(None, Some(unit)),
                    }));
                    assert_quantity(&replay, id, &converted, &expected[field], Some(unit), None);
                }
                assert_eq!(expected["equals_50000_W"], false);
                assert_eq!(expected["equals_50_kW"], true);
                // Physical comparison uses the same exact canonical magnitude in both units.
                for (value, unit) in [("50000", "W"), ("50", "kW")] {
                    let order = replay.value(json!({
                        "op": "compare",
                        "left": result_operand(&product),
                        "right": replay.operand(Some(value), Some(unit)),
                    }));
                    assert_eq!(order, 0, "{id} vs {value} {unit}");
                }
            }
            "equality" => {
                assert_eq!(given, &json!({"left": "10 kV * 5 A", "right": "50 W"}));
                assert_eq!(expected["equal"], true);
                let product = replay.value(json!({
                    "op": "multiply",
                    "left": replay.operand(Some("10"), Some("kV")),
                    "right": replay.operand(Some("5"), Some("A")),
                }));
                let order = replay.value(json!({
                    "op": "compare",
                    "left": result_operand(&product),
                    "right": replay.operand(Some("50"), Some("W")),
                }));
                assert_eq!(order, 1, "{id}");
            }
            "refusal" => f40_refusal(&replay, id, row["error_class"].as_str().unwrap()),
            other => panic!("unsupported F40 case kind {other}"),
        }
    }
}

fn f40_refusal(replay: &Replay, id: &str, source_error: &str) {
    if id == "refuse-unknown-unit" {
        assert_eq!(source_error, "Unitsml::Errors::ParseError");
        assert!(replay.parser.parse("notaunit_xyz").is_err());
        return;
    }
    let o = |value: &str, unit: &str| replay.operand(Some(value), Some(unit));
    let target = |unit: &str| replay.operand(None, Some(unit));
    let (request, code, source_suffix) = match id {
        "refuse-degc2-to-k2" => (
            json!({"op":"convert","left":o("1","degC^2"),"right":target("K^2")}),
            "affine_composition",
            "ConversionError",
        ),
        "refuse-m-to-s" => (
            json!({"op":"convert","left":o("1","m"),"right":target("s")}),
            "dimension_mismatch",
            "DimensionMismatchError",
        ),
        "refuse-degc-to-k2" => (
            json!({"op":"convert","left":o("1","degC"),"right":target("K^2")}),
            "dimension_mismatch",
            "DimensionMismatchError",
        ),
        "refuse-v-plus-s" => (
            json!({"op":"add","left":o("1","V"),"right":o("1","s")}),
            "dimension_mismatch",
            "DimensionMismatchError",
        ),
        "refuse-degc-times-2" => (
            json!({"op":"scale","left":o("10","degC"),"scalar":"2"}),
            "scale_operation",
            "ScaleOperationError",
        ),
        "refuse-degc-times-degc" => (
            json!({"op":"multiply","left":o("10","degC"),"right":o("2","degC")}),
            "scale_operation",
            "ScaleOperationError",
        ),
        "refuse-div-zero-quantity" => (
            json!({"op":"divide","left":o("1","m"),"right":o("0","s")}),
            "division_by_zero",
            "IndeterminateResultError",
        ),
        "refuse-div-zero-scalar" => (
            json!({"op":"divide_by","left":o("1","m"),"scalar":"0"}),
            "division_by_zero",
            "IndeterminateResultError",
        ),
        "refuse-both-keywords" => (
            json!({"op":"resolve","left":{"value":"1","model":{"unitName":"m"},"terms":[]}}),
            "invalid_request",
            "ArgumentError",
        ),
        other => panic!("unlisted F40 refusal {other}"),
    };
    assert_eq!(source_error.rsplit("::").next().unwrap(), source_suffix);
    let class = if code == "division_by_zero" {
        "indeterminate"
    } else {
        "error"
    };
    assert_eq!(
        replay.refusal(request),
        (class.to_owned(), code.to_owned()),
        "{id}"
    );
}

/// The wire error code a conversion error row reports.
fn conversion_error_code(id: &str) -> &'static str {
    match id {
        "err-equivalence-unrelated-pair" => "equivalence_mismatch",
        "err-equivalence-unclassifiable-dimension" => "unclassifiable_dimension",
        "err-equivalence-unknown-name" => "unknown_equivalence",
        "err-equivalence-refuses-difference" => "equivalence_difference",
        "err-affine-definition-at-power"
        | "err-definition-disagrees-with-canonical"
        | "err-unresolvable-initial-unit"
        | "err-special-conversion-refused"
        | "err-wsdl-conversion-refused" => "conversion_error",
        other => panic!("unlisted conversion error row {other}"),
    }
}

/// Match a corpus `matches` pattern: literal parts separated by `.*`, with
/// the regex escape `\*` read as a literal asterisk.
fn matches_pattern(detail: &str, pattern: &str) -> bool {
    let pattern = pattern.replace("\\*", "*");
    let mut rest = detail;
    for part in pattern.split(".*") {
        if part.is_empty() {
            continue;
        }
        let Some(index) = rest.find(part) else {
            return false;
        };
        rest = &rest[index + part.len()..];
    }
    true
}

#[test]
fn conversion_corpus_matches_ruby() {
    let Some(data) = corpus_generation("corpora/conversions", "expected-conversions.json") else {
        return;
    };
    let replay = Replay::new();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 41);
    let mut replayed = BTreeSet::new();
    for row in cases {
        let id = row["id"].as_str().unwrap();
        let text = |key: &str| row[key].as_str();
        let target = replay.operand(None, text("target"));
        let definitions = row.get("definitions").cloned();
        let convert = |left: Value| {
            let mut request = json!({"op": "convert", "left": left, "right": target});
            if let Some(equivalence) = text("equivalence") {
                request["equivalence"] = json!(equivalence);
            }
            if let Some(definitions) = &definitions {
                request["definitions"] = definitions.clone();
            }
            replay.wire(request)
        };
        match row["kind"].as_str().unwrap() {
            "convert" => {
                let reply = convert(replay.operand(text("value"), text("unit_expression")));
                assert_eq!(reply["class"], "value", "{id}: {reply}");
                let result = &reply["value"];
                assert_eq!(
                    exact(result["magnitude"].as_str().unwrap()),
                    exact(text("expected").unwrap()),
                    "{id}"
                );
                assert_eq!(
                    result["terms"],
                    replay.resolved_terms(text("target").unwrap()),
                    "{id}"
                );
            }
            "difference" => {
                assert!(text("equivalence").is_none(), "{id}");
                let delta = replay.value(json!({
                    "op": "subtract",
                    "left": replay.operand(text("value"), text("unit_expression")),
                    "right": replay.operand(text("other_value"), text("other_unit_expression")),
                }));
                let reply = convert(result_operand(&delta));
                assert_eq!(reply["class"], "value", "{id}: {reply}");
                let converted = &reply["value"];
                assert_eq!(converted["scale"], "difference", "{id}");
                assert_eq!(
                    exact(converted["magnitude"].as_str().unwrap()),
                    exact(text("expected").unwrap()),
                    "{id}"
                );
                assert_eq!(
                    converted["terms"],
                    replay.resolved_terms(text("target").unwrap()),
                    "{id}"
                );
            }
            "definition" => {
                let mut request = json!({"op": "definition", "xml": row["xml"]});
                if let Some(document_units) = row.get("document_units") {
                    request["document_units"] = document_units.clone();
                }
                let metadata = replay.value(request.clone());
                assert_eq!(metadata["exact"], row["exact"], "{id}: exactness");
                for (name, expected) in row
                    .get("lexical")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                {
                    assert_eq!(metadata["lexical"][name], *expected, "{id}: lexical {name}");
                }
                for operation in row["operations"].as_array().unwrap() {
                    let mut apply = request.clone();
                    apply["direction"] = operation["op"].clone();
                    apply["input"] = operation["input"].clone();
                    let reply = replay.value(apply);
                    assert_eq!(
                        exact(reply["value"].as_str().unwrap()),
                        exact(operation["expected"].as_str().unwrap()),
                        "{id}: {} {}",
                        operation["op"],
                        operation["input"]
                    );
                }
            }
            "resolve" => {
                let mut request = json!({"op": "resolve_initial_unit", "xml": row["xml"]});
                if let Some(document_units) = row.get("document_units") {
                    request["document_units"] = document_units.clone();
                }
                let reply = replay.value(request);
                if let Some(expected) = text("resolves_to") {
                    assert_eq!(reply["source"], "document", "{id}: {reply}");
                    assert_eq!(reply["document_unit"], expected, "{id}");
                } else if let Some(identifier) = text("resolves_to_identifier") {
                    assert_eq!(reply["source"], "register", "{id}: {reply}");
                    assert!(
                        reply["identifiers"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|value| value == identifier),
                        "{id}: {reply}"
                    );
                } else {
                    panic!("{id}: resolve case names no expectation");
                }
            }
            "error" => {
                let reply = if text("operation") == Some("canonical") {
                    let mut request = json!({
                        "op": "canonical",
                        "left": replay.operand(None, text("expression")),
                    });
                    if let Some(definitions) = &definitions {
                        request["definitions"] = definitions.clone();
                    }
                    replay.wire(request)
                } else if let Some(xml) = text("xml") {
                    let mut request = json!({"op": "resolve_initial_unit", "xml": xml});
                    if let Some(document_units) = row.get("document_units") {
                        request["document_units"] = document_units.clone();
                    }
                    replay.wire(request)
                } else if id == "err-equivalence-refuses-difference" {
                    let delta = replay.value(json!({
                        "op": "subtract",
                        "left": replay.operand(text("value"), text("unit_expression")),
                        "right": replay.operand(text("other_value"), text("other_unit_expression")),
                    }));
                    convert(result_operand(&delta))
                } else {
                    convert(replay.operand(text("value"), text("unit_expression")))
                };
                assert_eq!(row["error"], "ConversionError", "{id}");
                assert_eq!(reply["class"], "error", "{id}: {reply}");
                assert_eq!(
                    reply["error"]["code"],
                    conversion_error_code(id),
                    "{id}: {reply}"
                );
                let detail = reply["error"]["detail"].as_str().unwrap();
                assert!(
                    matches_pattern(detail, text("matches").unwrap()),
                    "{id}: {detail:?} does not match {:?}",
                    text("matches").unwrap()
                );
            }
            other => panic!("{id}: unlisted {other} row"),
        }
        replayed.insert(id);
    }
    let all: BTreeSet<&str> = cases
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect();
    assert_eq!(replayed, all);
    assert_eq!(replayed.len(), 41);
}

#[test]
fn ucum_corpus_matches_ruby() {
    let Some(data) = corpus("corpora/ucum/expected-ucum.json") else {
        return;
    };
    let replay = Replay::new();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 32);
    let mut kinds = 0;
    let mut round_trips = 0;
    for row in cases {
        let id = row["id"].as_str().unwrap();
        match row["kind"].as_str().unwrap() {
            "to_ucum" => {
                let code = replay.value(json!({
                    "op": "to_ucum",
                    "left": replay.operand(None, row["expression"].as_str()),
                }));
                assert_eq!(code, row["expected"], "{id}");
                kinds += 1;
            }
            "from_ucum" => {
                let result = replay.value(json!({"op": "from_ucum", "code": row["code"]}));
                let expected = row["expected"].as_str().unwrap();
                let identified = replay.value(json!({
                    "op": "identify",
                    "left": replay.operand(Some("1"), Some(expected)),
                }));
                assert_eq!(result["terms"], identified["terms"], "{id}");
                if row["round_trip"] == true {
                    let code = replay.value(json!({
                        "op": "to_ucum",
                        "left": {"terms": result["terms"]},
                    }));
                    assert_eq!(code, row["code"], "{id} round trip");
                    round_trips += 1;
                }
                kinds += 1;
            }
            "ucum_error" => {
                let request = if row["direction"] == "to" {
                    json!({
                        "op": "to_ucum",
                        "left": replay.operand(None, row["expression"].as_str()),
                    })
                } else {
                    json!({"op": "from_ucum", "code": row["code"]})
                };
                let reply = replay.wire(request.clone());
                assert_eq!(reply["class"], "error", "{id}: {reply}");
                assert_eq!(reply["error"]["code"], "ucum_error", "{id}: {reply}");
                let detail = reply["error"]["detail"].as_str().unwrap();
                assert!(
                    matches_pattern(detail, row["matches"].as_str().unwrap()),
                    "{id}: {detail:?} does not match {}",
                    row["matches"]
                );
                kinds += 1;
            }
            other => panic!("{id}: unknown UCUM case kind {other}"),
        }
    }
    assert_eq!(kinds, 32);
    assert_eq!(round_trips, 9);
}

/// Decode the entity forms the render corpus uses (mirrors the TypeScript
/// replay-oracle's NAMED_ENTITIES).
fn decode_entities(xml: &str) -> String {
    let named = |name: &str| -> Option<char> {
        Some(match name {
            "micro" => 'µ',
            "Omega" => 'Ω',
            "deg" => '°',
            "prime" => '′',
            "minus" => '−',
            "sdot" => '⋅',
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => ' ',
            _ => return None,
        })
    };
    let decode_numeric = |input: &str, hex: bool| -> String {
        let chars: Vec<char> = input.chars().collect();
        let mut out = String::with_capacity(input.len());
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '&' && i + 2 < chars.len() && chars[i + 1] == '#' {
                let mut j = i + 2;
                if hex && j < chars.len() && chars[j] == 'x' {
                    j += 1;
                    let start = j;
                    while j < chars.len() && chars[j].is_ascii_hexdigit() {
                        j += 1;
                    }
                    if j > start && j < chars.len() && chars[j] == ';' {
                        let digits: String = chars[start..j].iter().collect();
                        if let Some(ch) = u32::from_str_radix(&digits, 16)
                            .ok()
                            .and_then(char::from_u32)
                        {
                            out.push(ch);
                            i = j + 1;
                            continue;
                        }
                    }
                } else if !hex && j < chars.len() && chars[j].is_ascii_digit() {
                    let start = j;
                    while j < chars.len() && chars[j].is_ascii_digit() {
                        j += 1;
                    }
                    if j < chars.len() && chars[j] == ';' {
                        let digits: String = chars[start..j].iter().collect();
                        if let Some(ch) = digits.parse::<u32>().ok().and_then(char::from_u32) {
                            out.push(ch);
                            i = j + 1;
                            continue;
                        }
                    }
                }
            }
            out.push(chars[i]);
            i += 1;
        }
        out
    };
    let hex = decode_numeric(xml, true);
    let decimal = decode_numeric(&hex, false);
    let chars: Vec<char> = decimal.chars().collect();
    let mut out = String::with_capacity(decimal.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '&' && i + 1 < chars.len() && chars[i + 1].is_ascii_alphabetic() {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_alphanumeric() {
                j += 1;
            }
            if j < chars.len() && chars[j] == ';' {
                let name: String = chars[i + 1..j].iter().collect();
                if let Some(ch) = named(&name) {
                    out.push(ch);
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The corpus's semantic XML/MathML comparison: whitespace between tags
/// collapsed, whitespace runs collapsed, attribute quoting unified, entities
/// decoded.
fn normalize_xml(xml: &str) -> String {
    let chars: Vec<char> = xml.chars().collect();
    let mut collapsed = String::with_capacity(xml.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '>' {
            collapsed.push('>');
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j > i + 1 && j < chars.len() && chars[j] == '<' {
                i = j;
                continue;
            }
            i += 1;
            continue;
        }
        collapsed.push(chars[i]);
        i += 1;
    }
    let mut spaced = String::with_capacity(collapsed.len());
    let mut in_space = false;
    for ch in collapsed.chars() {
        if ch.is_whitespace() {
            if !in_space {
                spaced.push(' ');
                in_space = true;
            }
        } else {
            spaced.push(ch);
            in_space = false;
        }
    }
    let quoted = spaced.replace('"', "'");
    decode_entities(&quoted).trim().to_owned()
}

fn render_request(
    format: &str,
    model: &Value,
    text: &str,
    extras: &unitsml_rs::RenderExtras,
) -> Value {
    let mut extras_object = serde_json::Map::new();
    let mut push = |key: &str, value: &Option<String>| {
        if let Some(value) = value {
            extras_object.insert(key.to_owned(), json!(value));
        }
    };
    push("name", &extras.name);
    push("symbol", &extras.symbol);
    push("multiplier", &extras.multiplier);
    push("value", &extras.value);
    push("quantity", &extras.quantity);
    let mut operand = json!({"model": model, "text": text});
    if !extras_object.is_empty() {
        operand["extras"] = Value::Object(extras_object);
    }
    json!({"op": "render", "format": format, "left": operand})
}

#[test]
fn render_corpus_matches_ruby() {
    let Some(data) = corpus_generation("corpora/renders", "expected-renders.json") else {
        return;
    };
    let replay = Replay::new();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 93);
    let formats = [
        "norm_text",
        "asciimath",
        "latex",
        "html",
        "unicode",
        "xml",
        "mathml",
    ];
    let mut passed: BTreeMap<&str, usize> = formats.iter().map(|format| (*format, 0)).collect();
    let mut rendered_rows = 0;
    let mut skipped = 0;
    for row in cases {
        let input = row["input"].as_str().unwrap();
        if row["kind"] == "ruby_error" {
            skipped += 1;
            continue;
        }
        rendered_rows += 1;
        let (text, extras) = unitsml_rs::split_input(input);
        let model = replay
            .parser
            .parse(&unitsml_rs::normalize_expression(&text))
            .unwrap_or_else(|error| panic!("{input:?}: {error}"));
        let expected = &row["renders"];
        let mut failures = Vec::new();
        for format in formats {
            let want = expected[format]
                .as_str()
                .unwrap_or_else(|| panic!("{input:?}: missing {format}"));
            let request = render_request(format, &model, &text, &extras);
            let reply = replay.wire(request.clone());
            let got = match reply["class"].as_str() {
                Some("value") => reply["value"].as_str().unwrap_or("").to_owned(),
                _ => {
                    failures.push(format!("{format}: refused {reply}"));
                    continue;
                }
            };
            let matches = if format == "xml" || format == "mathml" {
                normalize_xml(&got) == normalize_xml(want)
            } else {
                got == want
            };
            if matches {
                *passed.get_mut(format).unwrap() += 1;
            } else {
                failures.push(format!("{format}: got {got:?}, want {want:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{input:?} mismatches:\n  {}",
            failures.join("\n  ")
        );
    }
    assert_eq!(skipped, 2);
    assert_eq!(rendered_rows, 91);
    for format in formats {
        assert_eq!(
            passed[format], 91,
            "{format}: {}/91 render rows pass",
            passed[format]
        );
    }
    println!(
        "render corpus: {rendered_rows}/91 rows pass ({skipped} ruby_error rows skipped); \
         per format: norm_text {}/91, asciimath {}/91, latex {}/91, html {}/91, \
         unicode {}/91, xml {}/91, mathml {}/91",
        passed["norm_text"],
        passed["asciimath"],
        passed["latex"],
        passed["html"],
        passed["unicode"],
        passed["xml"],
        passed["mathml"]
    );
}
