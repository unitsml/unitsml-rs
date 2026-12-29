//! UCUM encode/decode (unitsml-ruby spec/unitsml/ucum_spec.rb and the
//! testsuite corpora/ucum vectors).
use serde_json::json;
use unitsml_rs::{
    evaluate_json, from_ucum, rational, to_ucum, to_ucum_model, Error, Rational, UnitTerm,
};

fn n(value: &str) -> Rational {
    rational(value).unwrap()
}

fn term(unit: &str) -> UnitTerm {
    UnitTerm::new(unit)
}

fn prefixed(unit: &str, prefix: &str) -> UnitTerm {
    UnitTerm {
        prefix: Some(prefix.to_owned()),
        ..UnitTerm::new(unit)
    }
}

fn powered(unit: &str, power: &str) -> UnitTerm {
    UnitTerm {
        power: n(power),
        ..UnitTerm::new(unit)
    }
}

fn ucum_error(result: Result<String, Error>) -> String {
    result.unwrap_err().to_string()
}

#[test]
fn to_ucum_composes_products_of_unit_powers() {
    let newton = [prefixed("g", "k"), term("m"), powered("s", "-2")];
    assert_eq!(to_ucum(&newton), Ok("kg.m.s-2".to_owned()));
    assert_eq!(
        to_ucum(&[prefixed("m", "k"), powered("h", "-1")]),
        Ok("km.h-1".to_owned())
    );
    assert_eq!(
        to_ucum(&[term("m"), powered("s", "-1"), prefixed("g", "k")]),
        Ok("m.s-1.kg".to_owned())
    );
    assert_eq!(to_ucum(&[prefixed("Hz", "M")]), Ok("MHz".to_owned()));
    assert_eq!(to_ucum(&[prefixed("m", "u")]), Ok("um".to_owned()));
    assert_eq!(to_ucum(&[term("degC")]), Ok("Cel".to_owned()));
    assert_eq!(to_ucum(&[term("degK")]), Ok("K".to_owned()));
    assert_eq!(to_ucum(&[term("byte_B")]), Ok("By".to_owned()));
    assert_eq!(to_ucum(&[powered("m", "2")]), Ok("m2".to_owned()));
    assert_eq!(
        to_ucum(&[powered("m", "2"), powered("s", "-1")]),
        Ok("m2.s-1".to_owned())
    );
    assert_eq!(
        to_ucum(&[
            term("g"),
            UnitTerm {
                prefix: Some("c".to_owned()),
                power: n("-3"),
                ..UnitTerm::new("m")
            }
        ]),
        Ok("g.cm-3".to_owned())
    );
    assert_eq!(to_ucum(&[term("h")]), Ok("h".to_owned()));
    assert_eq!(
        to_ucum(&[term("N"), prefixed("N", "m")]),
        Ok("N.mN".to_owned())
    );
}

#[test]
fn to_ucum_refuses_what_has_no_ucum_spelling() {
    assert_eq!(
        ucum_error(to_ucum(&[term("rem")])),
        "[unitsml] No UCUM code for the unit \"rem\"."
    );
    assert_eq!(
        ucum_error(to_ucum(&[prefixed("m", "Q")])),
        "[unitsml] No UCUM code for the prefix \"Q\"."
    );
    assert_eq!(
        ucum_error(to_ucum(&[powered("m", "1/2")])),
        "[unitsml] UCUM exponents are integers: m has power 1/2."
    );
    assert_eq!(
        ucum_error(to_ucum(&[])),
        "[unitsml] Cannot express an empty expression in UCUM."
    );
    assert_eq!(
        ucum_error(to_ucum(&[term("no such unit")])),
        "[unitsml] No UCUM code for the unit \"no such unit\"."
    );
}

#[test]
fn to_ucum_model_flattens_groups_and_names_unsupported_nodes() {
    let newton = json!({
        "value": [
            {"unitName": "g", "prefix": {"prefixName": "k"}},
            {"text": "*"},
            {"value": [
                {"unitName": "m"},
                {"text": "/"},
                {"unitName": "s", "powerNumerator": {"value": "2"}}
            ]}
        ]
    });
    assert_eq!(to_ucum_model(&newton), Ok("kg.m.s-2".to_owned()));
    let grouped = json!({
        "value": [
            {"open": "(", "value": {"value": [
                {"unitName": "m"},
                {"text": "/"},
                {"unitName": "s"}
            ]}, "close": ")"},
            {"text": "*"},
            {"unitName": "g", "prefix": {"prefixName": "k"}}
        ]
    });
    assert_eq!(to_ucum_model(&grouped), Ok("m.s-1.kg".to_owned()));
    let root = json!({"value": {"unitName": "Hz"}});
    assert!(ucum_error(to_ucum_model(&root)).contains("Cannot express Sqrt"));
    let dimension = json!({"dimensionName": "dim_L"});
    assert!(ucum_error(to_ucum_model(&dimension)).contains("Cannot express Dimension"));
    let number = json!({"value": "10"});
    assert!(ucum_error(to_ucum_model(&number)).contains("Cannot express Number"));
    let empty = json!({"value": []});
    assert!(ucum_error(to_ucum_model(&empty)).contains("Cannot express"));
}

#[test]
fn from_ucum_reads_codes_into_terms() {
    assert_eq!(
        from_ucum("kg.m.s-2"),
        Ok(vec![prefixed("g", "k"), term("m"), powered("s", "-2")])
    );
    assert_eq!(
        from_ucum("km/h"),
        Ok(vec![prefixed("m", "k"), powered("h", "-1")])
    );
    assert_eq!(
        from_ucum("kg.m/s2"),
        Ok(vec![prefixed("g", "k"), term("m"), powered("s", "-2")])
    );
    assert_eq!(from_ucum("MHz"), Ok(vec![prefixed("Hz", "M")]));
    assert_eq!(from_ucum("um"), Ok(vec![prefixed("m", "u")]));
    assert_eq!(from_ucum("min"), Ok(vec![term("min")]));
    assert_eq!(from_ucum("cd"), Ok(vec![term("cd")]));
    assert_eq!(from_ucum("dam"), Ok(vec![prefixed("m", "da")]));
    assert_eq!(from_ucum("Cel"), Ok(vec![term("degC")]));
    assert_eq!(from_ucum("[degF]"), Ok(vec![term("degF")]));
    assert_eq!(from_ucum("m2"), Ok(vec![powered("m", "2")]));
    assert_eq!(from_ucum("[degF]2"), Ok(vec![powered("degF", "2")]));
    assert_eq!(
        from_ucum("  kg.m.s-2  "),
        Ok(vec![prefixed("g", "k"), term("m"), powered("s", "-2")])
    );
}

#[test]
fn from_ucum_round_trips_through_to_ucum() {
    for code in [
        "kg.m.s-2", "MHz", "Cel", "[degF]", "m2", "[degF]2", "min", "cd", "dam",
    ] {
        let terms = from_ucum(code).unwrap();
        assert_eq!(to_ucum(&terms), Ok(code.to_owned()), "{code}");
    }
    // The solidus rows do not round trip: to_ucum normalizes to exponents.
    assert_eq!(
        to_ucum(&from_ucum("km/h").unwrap()),
        Ok("km.h-1".to_owned())
    );
    assert_eq!(
        to_ucum(&from_ucum("kg.m/s2").unwrap()),
        Ok("kg.m.s-2".to_owned())
    );
}

#[test]
fn from_ucum_refuses_unknown_atoms_broken_atoms_and_empty_codes() {
    assert_eq!(
        ucum_error(from_ucum("bogus").map(|_| String::new())),
        "[unitsml] Unknown UCUM unit \"bogus\" in \"bogus\"."
    );
    assert_eq!(
        ucum_error(from_ucum("10*3.m").map(|_| String::new())),
        "[unitsml] Unknown UCUM unit \"10*\" in \"10*3.m\"."
    );
    assert_eq!(
        ucum_error(from_ucum("[degF").map(|_| String::new())),
        "[unitsml] Unterminated UCUM atom \"[degF\"."
    );
    assert_eq!(
        ucum_error(from_ucum("").map(|_| String::new())),
        "[unitsml] Empty UCUM code."
    );
    assert_eq!(
        ucum_error(from_ucum("   ").map(|_| String::new())),
        "[unitsml] Empty UCUM code."
    );
    assert_eq!(
        ucum_error(from_ucum(".").map(|_| String::new())),
        "[unitsml] Empty UCUM code."
    );
    assert_eq!(
        ucum_error(from_ucum("[degF]x").map(|_| String::new())),
        "[unitsml] Unexpected UCUM atom \"[degF]x\"."
    );
}

#[test]
fn wire_to_ucum_and_from_ucum() {
    let evaluate = |request: serde_json::Value| evaluate_json(request.to_string().as_bytes());
    let reply = evaluate(json!({
        "op": "to_ucum",
        "left": {"terms": [
            {"unit": "g", "prefix": "k"},
            {"unit": "m"},
            {"unit": "s", "power": "-2"}
        ]},
    }));
    assert_eq!(reply["class"], "value", "{reply}");
    assert_eq!(reply["value"], "kg.m.s-2");

    let reply = evaluate(json!({
        "op": "to_ucum",
        "left": {"model": {
            "value": [
                {"unitName": "g", "prefix": {"prefixName": "k"}},
                {"text": "*"},
                {"value": [
                    {"unitName": "m"},
                    {"text": "/"},
                    {"unitName": "s", "powerNumerator": {"value": "2"}}
                ]}
            ]
        }},
    }));
    assert_eq!(reply["value"], "kg.m.s-2");

    let reply = evaluate(json!({"op": "from_ucum", "code": "kg.m.s-2"}));
    assert_eq!(reply["class"], "value", "{reply}");
    let terms = reply["value"]["terms"].clone();
    assert_eq!(
        terms,
        json!([
            {"unit": "NISTu27", "prefix": "NISTp10_3", "power": "1"},
            {"unit": "NISTu1", "prefix": null, "power": "1"},
            {"unit": "NISTu3", "prefix": null, "power": "-2"}
        ])
    );
    let reply = evaluate(json!({"op": "to_ucum", "left": {"terms": terms}}));
    assert_eq!(reply["value"], "kg.m.s-2");

    let reply = evaluate(json!({"op": "from_ucum", "code": "Cel"}));
    assert_eq!(
        reply["value"]["terms"],
        json!([{"unit": "NISTu23", "prefix": null, "power": "1"}])
    );
    let reply = evaluate(json!({"op": "from_ucum", "code": "dam"}));
    assert_eq!(
        reply["value"]["terms"],
        json!([{"unit": "NISTu1", "prefix": "NISTp10_1", "power": "1"}])
    );

    let refusal = evaluate(json!({
        "op": "to_ucum",
        "left": {"terms": [{"unit": "rem"}]},
    }));
    assert_eq!(refusal["class"], "error");
    assert_eq!(refusal["error"]["code"], "ucum_error");
    assert_eq!(
        refusal["error"]["detail"],
        "[unitsml] No UCUM code for the unit \"rem\"."
    );
    let refusal = evaluate(json!({"op": "from_ucum", "code": "bogus"}));
    assert_eq!(refusal["class"], "error");
    assert_eq!(refusal["error"]["code"], "ucum_error");
    let refusal = evaluate(json!({"op": "to_ucum", "left": {}}));
    assert_eq!(refusal["error"]["code"], "ucum_error");
    assert_eq!(
        refusal["error"]["detail"],
        "[unitsml] Cannot express an empty expression in UCUM."
    );
    let malformed = evaluate(json!({"op": "from_ucum"}));
    assert_eq!(malformed["error"]["code"], "invalid_request");
    let malformed = evaluate(json!({
        "op": "to_ucum",
        "left": {"terms": [{"unit": "m"}], "model": {"unitName": "m"}},
    }));
    assert_eq!(malformed["error"]["code"], "invalid_request");
}
