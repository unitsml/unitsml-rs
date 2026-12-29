//! Logarithmic level conversions through unitsdb `logarithmic_conversion`
//! (unitsml-ruby spec/unitsml/logarithmic_spec.rb).
use serde_json::json;
use unitsml_rs::{evaluate_json, rational, Error, Quantity, Rational, Register, Unit, UnitTerm};

fn n(value: &str) -> Rational {
    rational(value).unwrap()
}

fn term(unit: &str) -> UnitTerm {
    UnitTerm::new(unit)
}

fn prefixed(unit: &str, prefix: &str) -> UnitTerm {
    UnitTerm {
        unit: unit.to_owned(),
        prefix: Some(prefix.to_owned()),
        ..UnitTerm::new(unit)
    }
}

fn unit(db: &Register, terms: &[UnitTerm]) -> Unit {
    db.resolve(terms).unwrap()
}

fn q(db: &Register, value: &str, terms: &[UnitTerm]) -> Quantity {
    Quantity::new(n(value), unit(db, terms))
}

fn ratio_unit(db: &Register) -> Unit {
    let inverse = UnitTerm {
        power: n("-1"),
        ..UnitTerm::new("m")
    };
    unit(db, &[UnitTerm::new("m"), inverse])
}

fn convert(
    db: &Register,
    value: &str,
    from: &[UnitTerm],
    to: &[UnitTerm],
) -> Result<Rational, Error> {
    let target = unit(db, to);
    Ok(q(db, value, from).convert(&target)?.magnitude().clone())
}

#[test]
fn power_level_converts_to_and_from_its_reference_unit() {
    let db = Register::default();
    let w = [term("W")];
    let dbm = [term("dBm")];
    let mw = [prefixed("W", "m")];
    assert_eq!(convert(&db, "30", &dbm, &w), Ok(n("1")));
    assert_eq!(convert(&db, "0", &dbm, &w), Ok(n("1/1000")));
    assert_eq!(convert(&db, "1", &w, &dbm), Ok(n("30")));
    assert_eq!(convert(&db, "1000", &mw, &dbm), Ok(n("30")));
    assert_eq!(convert(&db, "30", &dbm, &mw), Ok(n("1000")));
}

#[test]
fn level_units_carry_the_reference_dimension() {
    let db = Register::default();
    let dbm = unit(&db, &[term("dBm")]);
    let w = unit(&db, &[term("W")]);
    assert_eq!(dbm.dimensions(), w.dimensions());
    assert_eq!(dbm.dimension_id(), Some("NISTd16"));
    assert_eq!(dbm.scale(), unitsml_rs::Scale::Ratio);
    let db = unit(&db, &[term("dB")]);
    assert!(db.dimensions().is_empty());
    assert_eq!(db.dimension_id(), None);
}

#[test]
fn dimensionless_levels_convert_through_ratio_units() {
    let db = Register::default();
    let ratio = ratio_unit(&db);
    let db_unit = [term("dB")];
    let bel = [term("bel_B")];
    assert_eq!(
        convert(
            &db,
            "10",
            &db_unit,
            &[
                UnitTerm::new("m"),
                UnitTerm {
                    power: n("-1"),
                    ..UnitTerm::new("m")
                }
            ]
        ),
        Ok(n("10"))
    );
    let q = q(
        &db,
        "10",
        &[
            UnitTerm::new("m"),
            UnitTerm {
                power: n("-1"),
                ..UnitTerm::new("m")
            },
        ],
    );
    assert_eq!(
        q.convert(&unit(&db, &db_unit)).unwrap().magnitude(),
        &n("10")
    );
    assert_eq!(convert(&db, "10", &db_unit, &bel), Ok(n("1")));
    assert_eq!(
        convert(
            &db,
            "1",
            &bel,
            &[
                UnitTerm::new("m"),
                UnitTerm {
                    power: n("-1"),
                    ..UnitTerm::new("m")
                }
            ]
        ),
        Ok(n("10"))
    );
    assert_eq!(ratio.factor(), &n("1"));
}

#[test]
fn neper_converts_exactly_only_when_the_power_is_one() {
    let db = Register::default();
    let ratio = [
        UnitTerm::new("m"),
        UnitTerm {
            power: n("-1"),
            ..UnitTerm::new("m")
        },
    ];
    assert_eq!(convert(&db, "0", &[term("Np")], &ratio), Ok(n("1")));
    assert_eq!(
        convert(&db, "1", &[term("Np")], &ratio),
        Err(Error::InexactPower)
    );
    let milli_neper = [prefixed("Np", "m")];
    assert_eq!(convert(&db, "0", &milli_neper, &ratio), Ok(n("1")));
    assert_eq!(
        convert(&db, "1000", &milli_neper, &ratio),
        Err(Error::InexactPower)
    );
    assert_eq!(convert(&db, "0", &[term("Np")], &milli_neper), Ok(n("0")));
}

#[test]
fn level_prefix_scales_the_level_value() {
    let db = Register::default();
    let ratio = [
        UnitTerm::new("m"),
        UnitTerm {
            power: n("-1"),
            ..UnitTerm::new("m")
        },
    ];
    let milli_bel = [prefixed("dB", "m")];
    // 10000 mdB is 10 dB = 10 (a ratio of 10).
    assert_eq!(convert(&db, "10000", &milli_bel, &ratio), Ok(n("10")));
    assert_eq!(convert(&db, "10", &ratio, &milli_bel), Ok(n("10000")));
}

#[test]
fn inexact_conversions_and_dimension_mismatches_refuse() {
    let db = Register::default();
    assert_eq!(
        convert(&db, "3", &[term("dBm")], &[term("W")]),
        Err(Error::InexactPower)
    );
    assert_eq!(
        convert(&db, "2", &[term("W")], &[term("dBm")]),
        Err(Error::InexactPower)
    );
    assert_eq!(
        convert(&db, "30", &[term("dBm")], &[term("dB")]),
        Err(Error::DimensionMismatch)
    );
    // Negative exponents are whole powers: -10 dBm is 1/10000 W.
    assert_eq!(
        convert(&db, "-10", &[term("dBm")], &[term("W")]),
        Ok(n("1/10000"))
    );
    // The logarithm of a non-positive ratio is not defined.
    assert!(matches!(
        convert(&db, "-1", &[term("W")], &[term("dBm")]),
        Err(Error::Conversion(message)) if message == "the logarithm of -1000 is not defined"
    ));
}

#[test]
fn level_to_level_and_field_levels() {
    let db = Register::default();
    assert_eq!(
        convert(&db, "0", &[term("dBW")], &[term("dBm")]),
        Ok(n("30"))
    );
    assert_eq!(
        convert(&db, "30", &[term("dBm")], &[term("dBW")]),
        Ok(n("0"))
    );
    let v = [term("V")];
    assert_eq!(convert(&db, "20", &[term("dBV")], &v), Ok(n("10")));
    assert_eq!(convert(&db, "0", &[term("dBV")], &v), Ok(n("1")));
    assert_eq!(convert(&db, "20", &[term("dBuV")], &v), Ok(n("1/100000")));
    assert_eq!(convert(&db, "0", &[term("dBuV")], &v), Ok(n("1/1000000")));
    assert_eq!(convert(&db, "1", &v, &[term("dBV")]), Ok(n("0")));
    assert_eq!(convert(&db, "1", &v, &[term("dBuV")]), Ok(n("120")));
}

#[test]
fn wire_conversions_and_refusals() {
    let convert = |request: serde_json::Value| evaluate_json(request.to_string().as_bytes());
    let reply = convert(json!({
        "op": "convert",
        "left": {"value": "30", "model": {"unitName": "dBm"}},
        "right": {"terms": [{"unit": "W"}]},
    }));
    assert_eq!(reply["class"], "value", "{reply}");
    assert_eq!(reply["value"]["magnitude"], "1");
    assert_eq!(reply["value"]["dimension_id"], "NISTd16");
    assert_eq!(
        reply["value"]["terms"],
        json!([{"unit": "NISTu14", "prefix": null, "power": "1"}])
    );
    let reply = convert(json!({
        "op": "convert",
        "left": {"value": "1", "model": {"unitName": "W"}},
        "right": {"model": {"unitName": "dBm"}},
    }));
    assert_eq!(reply["value"]["magnitude"], "30");
    let reply = convert(json!({
        "op": "convert",
        "left": {"value": "10", "model": {"unitName": "dB"}},
        "right": {"terms": [{"unit": "m"}, {"unit": "m", "power": "-1"}]},
    }));
    assert_eq!(reply["value"]["magnitude"], "10");
    let reply = convert(json!({
        "op": "convert",
        "left": {"value": "1", "model": {"unitName": "V"}},
        "right": {"terms": [{"unit": "dBuV"}]},
    }));
    assert_eq!(reply["value"]["magnitude"], "120");
    let reply = convert(json!({
        "op": "resolve",
        "left": {"value": "30", "model": {"unitName": "dBm"}},
    }));
    assert_eq!(reply["value"]["dimension_id"], "NISTd16");
    assert_eq!(reply["value"]["scale"], "ratio");
    assert_eq!(
        reply["value"]["dimensions"],
        json!({"Length": "2", "Mass": "1", "Time": "-3"})
    );

    let refusal = convert(json!({
        "op": "convert",
        "left": {"value": "3", "model": {"unitName": "dBm"}},
        "right": {"terms": [{"unit": "W"}]},
    }));
    assert_eq!(refusal["class"], "error");
    assert_eq!(refusal["error"]["code"], "inexact_power");
    let refusal = convert(json!({
        "op": "convert",
        "left": {"value": "30", "model": {"unitName": "dBm"}},
        "right": {"terms": [{"unit": "dB"}]},
    }));
    assert_eq!(refusal["error"]["code"], "dimension_mismatch");
    let refusal = convert(json!({
        "op": "convert",
        "left": {"value": "-1", "model": {"unitName": "W"}},
        "right": {"terms": [{"unit": "dBm"}]},
    }));
    assert_eq!(refusal["class"], "error");
    assert_eq!(refusal["error"]["code"], "conversion_error");
    assert_eq!(
        refusal["error"]["detail"],
        "the logarithm of -1000 is not defined"
    );
}
