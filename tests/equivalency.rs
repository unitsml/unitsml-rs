//! Cross-dimension equivalency conversions (unitsml-ruby
//! spec/unitsml/equivalency_spec.rb).
use serde_json::json;
use unitsml_rs::equivalency::{self, DimensionClass, Equivalence};
use unitsml_rs::{
    evaluate_json, rational, Error, Quantity, Rational, Register, Scale, Unit, UnitTerm,
};

fn n(value: &str) -> Rational {
    rational(value).unwrap()
}

fn prefixed(unit: &str, prefix: &str, power: &str) -> UnitTerm {
    UnitTerm {
        prefix: Some(prefix.to_owned()),
        power: n(power),
        ..UnitTerm::new(unit)
    }
}

fn powered(unit: &str, power: &str) -> UnitTerm {
    UnitTerm {
        power: n(power),
        ..UnitTerm::new(unit)
    }
}

fn unit(db: &Register, terms: &[UnitTerm]) -> Unit {
    db.resolve(terms).unwrap()
}

fn convert(
    db: &Register,
    value: &str,
    from: &UnitTerm,
    to: &UnitTerm,
    equivalence: &str,
) -> Result<Quantity, Error> {
    let quantity = Quantity::new(n(value), unit(db, std::slice::from_ref(from)));
    let target = unit(db, std::slice::from_ref(to));
    quantity.convert_with_equivalence(&target, equivalence)
}

fn converted(
    db: &Register,
    value: &str,
    from: &UnitTerm,
    to: &UnitTerm,
    equivalence: &str,
) -> Rational {
    convert(db, value, from, to, equivalence)
        .unwrap()
        .magnitude()
        .clone()
}

#[test]
fn exact_si_defining_constants() {
    assert_eq!(
        equivalency::NAMES,
        ["spectral", "mass_energy", "temperature_energy"]
    );
    assert_eq!(equivalency::speed_of_light(), n("299792458"));
    assert_eq!(equivalency::planck_constant(), n("6.62607015e-34"));
    assert_eq!(equivalency::boltzmann_constant(), n("1.380649e-23"));
    assert_eq!(equivalency::resolve("spectral").unwrap().name(), "spectral");
    assert_eq!(
        equivalency::resolve("mass_energy").unwrap(),
        Equivalence::MassEnergy
    );
    assert!(matches!(
        equivalency::resolve("thermal"),
        Err(Error::UnknownEquivalence(_))
    ));
}

#[test]
fn spectral_relations_match_the_reference_values() {
    let db = Register::default();
    let nm = prefixed("m", "n", "1");
    let thz = prefixed("Hz", "T", "1");
    let ghz = prefixed("Hz", "G", "1");
    let cm_inverse = prefixed("m", "c", "-1");
    let joule = UnitTerm::new("J");
    let (c, h) = (
        equivalency::speed_of_light(),
        equivalency::planck_constant(),
    );
    let hc = &h * &c;

    assert_eq!(
        converted(&db, "500", &nm, &thz, "spectral"),
        n("149896229/250000")
    );
    assert_eq!(
        converted(&db, "500", &nm, &joule, "spectral"),
        n("19864458571489287/50000000000000000000000000000000000")
    );
    assert_eq!(
        converted(&db, "500", &nm, &joule, "spectral"),
        &hc / n("5/10000000")
    );
    assert_eq!(
        converted(&db, "500", &nm, &cm_inverse, "spectral"),
        n("20000")
    );
    assert_eq!(
        converted(&db, "1", &joule, &cm_inverse, "spectral"),
        n("1000000000000000000000000000000000000000/19864458571489287")
    );
    assert_eq!(
        converted(&db, "1", &joule, &cm_inverse, "spectral"),
        n("1") / (n("100") * &hc)
    );
    assert_eq!(
        converted(&db, "1", &cm_inverse, &ghz, "spectral"),
        n("149896229/5000000")
    );
    assert_eq!(
        converted(&db, "1", &ghz, &joule, "spectral"),
        n("132521403/200000000000000000000000000000000")
    );
    assert_eq!(
        converted(&db, "1", &ghz, &joule, "spectral"),
        &h * n("1000000000")
    );
    let result = convert(&db, "1", &thz, &joule, "spectral").unwrap();
    assert_eq!(result.unit(), &unit(&db, &[joule]));
    assert_eq!(result.scale(), Scale::Ratio);
}

#[test]
fn mass_energy_relations() {
    let db = Register::default();
    let kg = UnitTerm::new("kg");
    let joule = UnitTerm::new("J");
    let c = equivalency::speed_of_light();
    assert_eq!(
        converted(&db, "1", &kg, &joule, "mass_energy"),
        n("89875517873681764")
    );
    assert_eq!(converted(&db, "1", &kg, &joule, "mass_energy"), &c * &c);
    assert_eq!(
        converted(&db, "1", &joule, &kg, "mass_energy"),
        n("1/89875517873681764")
    );
}

#[test]
fn temperature_energy_relations() {
    let db = Register::default();
    let kelvin = UnitTerm::new("K");
    let joule = UnitTerm::new("J");
    let celsius = UnitTerm::new("degC");
    let kb = equivalency::boltzmann_constant();
    assert_eq!(
        converted(&db, "1", &kelvin, &joule, "temperature_energy"),
        n("1380649/100000000000000000000000000000")
    );
    assert_eq!(
        converted(&db, "1", &kelvin, &joule, "temperature_energy"),
        kb
    );
    assert_eq!(
        converted(&db, "20", &celsius, &joule, "temperature_energy"),
        n("8094745087/2000000000000000000000000000000")
    );
    let celsius_energy = converted(&db, "20", &celsius, &joule, "temperature_energy");
    let kelvin_energy = converted(&db, "293.15", &kelvin, &joule, "temperature_energy");
    assert_eq!(celsius_energy, kelvin_energy);
    assert_eq!(
        converted(&db, "1", &joule, &kelvin, "temperature_energy"),
        n("100000000000000000000000000000/1380649")
    );
}

#[test]
fn gates_match_the_reference_rules() {
    let db = Register::default();
    let nm = prefixed("m", "n", "1");
    let km = prefixed("m", "k", "1");
    let metre = UnitTerm::new("m");
    let second = UnitTerm::new("s");
    let kg = UnitTerm::new("kg");
    let joule = UnitTerm::new("J");
    let kelvin = UnitTerm::new("K");
    let celsius = UnitTerm::new("degC");

    assert_eq!(converted(&db, "500", &nm, &nm, "spectral"), n("500"));
    assert_eq!(converted(&db, "1", &km, &metre, "mass_energy"), n("1000"));

    assert!(matches!(
        convert(&db, "1", &kg, &joule, "spectral"),
        Err(Error::EquivalenceMismatch { equivalence, source, target })
            if equivalence == "spectral" && source == "mass" && target == "energy"
    ));
    assert!(matches!(
        convert(&db, "1", &kg, &kelvin, "mass_energy"),
        Err(Error::EquivalenceMismatch { source, target, .. })
            if source == "mass" && target == "temperature"
    ));

    let velocity = unit(&db, &[metre.clone(), powered("s", "-1")]);
    let quantity = Quantity::new(n("1"), velocity);
    assert_eq!(equivalency::classify(quantity.unit().dimensions()), None);
    assert!(matches!(
        quantity.convert_with_equivalence(&unit(&db, &[joule.clone()]), "mass_energy"),
        Err(Error::UnclassifiableDimension { .. })
    ));

    assert!(matches!(
        convert(&db, "1", &metre, &second, "thermal"),
        Err(Error::UnknownEquivalence(name)) if name == "thermal"
    ));

    let hot = Quantity::new(n("25"), unit(&db, &[celsius.clone()]));
    let cold = Quantity::new(n("20"), unit(&db, &[celsius]));
    let difference = hot.subtract(&cold).unwrap();
    assert_eq!(difference.scale(), Scale::Difference);
    assert!(matches!(
        difference.convert_with_equivalence(&unit(&db, &[joule]), "temperature_energy"),
        Err(Error::EquivalenceDifference(name)) if name == "temperature_energy"
    ));
}

#[test]
fn equivalence_data_api_classifies_and_refuses() {
    let db = Register::default();
    let length = equivalency::classify(unit(&db, &[UnitTerm::new("m")]).dimensions());
    let mass = equivalency::classify(unit(&db, &[UnitTerm::new("kg")]).dimensions());
    let energy = equivalency::classify(unit(&db, &[UnitTerm::new("J")]).dimensions());
    let velocity = unit(&db, &[UnitTerm::new("m"), powered("s", "-1")]);
    assert_eq!(length, Some(DimensionClass::Length));
    assert_eq!(mass, Some(DimensionClass::Mass));
    assert_eq!(energy, Some(DimensionClass::Energy));
    assert_eq!(equivalency::classify(velocity.dimensions()), None);
    assert_eq!(DimensionClass::Length.name(), "length");
    assert!(equivalency::relation(
        Equivalence::Spectral,
        DimensionClass::Mass,
        DimensionClass::Energy
    )
    .is_err());
    let relation = equivalency::relation(
        Equivalence::Spectral,
        DimensionClass::Length,
        DimensionClass::Frequency,
    )
    .unwrap();
    assert_eq!(relation.apply(&n("5/10000000")), Ok(n("599584916000000")));
    assert_eq!(relation.apply(&n("0")), Err(Error::DivisionByZero));
    assert_eq!(Error::DivisionByZero.result_class(), "indeterminate");
}

#[test]
fn wire_equivalence_conversions_and_refusals() {
    let evaluate = |request: serde_json::Value| evaluate_json(request.to_string().as_bytes());
    let reply = evaluate(json!({
        "op": "convert",
        "left": {"value": "500", "terms": [{"unit": "m", "prefix": "n"}]},
        "right": {"terms": [{"unit": "Hz", "prefix": "T"}]},
        "equivalence": "spectral",
    }));
    assert_eq!(reply["class"], "value", "{reply}");
    assert_eq!(reply["value"]["magnitude"], "149896229/250000");
    let reply = evaluate(json!({
        "op": "convert",
        "left": {"value": "20", "model": {"unitName": "degC"}},
        "right": {"terms": [{"unit": "J"}]},
        "equivalence": "temperature_energy",
    }));
    assert_eq!(
        reply["value"]["magnitude"],
        "8094745087/2000000000000000000000000000000"
    );
    let reply = evaluate(json!({
        "op": "convert",
        "left": {"value": "500", "terms": [{"unit": "m", "prefix": "n"}]},
        "right": {"terms": [{"unit": "m", "prefix": "n"}]},
        "equivalence": "spectral",
    }));
    assert_eq!(reply["value"]["magnitude"], "500");

    let refusal = evaluate(json!({
        "op": "convert",
        "left": {"value": "1", "terms": [{"unit": "kg"}]},
        "right": {"terms": [{"unit": "J"}]},
        "equivalence": "spectral",
    }));
    assert_eq!(refusal["class"], "error");
    assert_eq!(refusal["error"]["code"], "equivalence_mismatch");
    assert_eq!(
        refusal["error"]["detail"],
        "spectral equivalence does not relate mass and energy"
    );
    let refusal = evaluate(json!({
        "op": "convert",
        "left": {"value": "1", "terms": [{"unit": "m"}, {"unit": "s", "power": "-1"}]},
        "right": {"terms": [{"unit": "J"}]},
        "equivalence": "mass_energy",
    }));
    assert_eq!(refusal["class"], "error");
    assert_eq!(refusal["error"]["code"], "unclassifiable_dimension");
    assert!(refusal["error"]["detail"]
        .as_str()
        .unwrap()
        .contains("equivalence cannot classify the dimensions"));
    let refusal = evaluate(json!({
        "op": "convert",
        "left": {"value": "1", "terms": [{"unit": "m"}]},
        "right": {"terms": [{"unit": "s"}]},
        "equivalence": "thermal",
    }));
    assert_eq!(refusal["error"]["code"], "unknown_equivalence");
    assert!(refusal["error"]["detail"]
        .as_str()
        .unwrap()
        .contains("unknown equivalence \"thermal\""));
    let refusal = evaluate(json!({
        "op": "convert",
        "left": {"value": "5", "terms": [{"unit": "degC"}], "difference": true},
        "right": {"terms": [{"unit": "J"}]},
        "equivalence": "temperature_energy",
    }));
    assert_eq!(refusal["class"], "error");
    assert_eq!(refusal["error"]["code"], "equivalence_difference");
    assert_eq!(
        refusal["error"]["detail"],
        "the temperature_energy equivalence applies to absolute quantities, not differences"
    );
    let malformed = evaluate(json!({
        "op": "convert",
        "left": {"value": "1", "terms": [{"unit": "m"}]},
        "right": {"terms": [{"unit": "s"}]},
        "equivalence": 3,
    }));
    assert_eq!(malformed["error"]["code"], "invalid_request");
}
