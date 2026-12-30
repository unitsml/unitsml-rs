//! UnitsML conversion definitions: XML parsing, exact evaluation,
//! initialUnit resolution, definitions on a Register, and the JSON wire
//! (unitsml-ruby lib/unitsml/conversion/definition.rb and
//! spec/unitsml/conversion_corpus_spec.rb).
use serde_json::{json, Value};
use unitsml_rs::definition::{parse_conversion_xml, ConversionKind, DocumentUnits};
use unitsml_rs::{
    decode_definitions, evaluate_json, rational, Definition, Definitions, Error, Quantity,
    Rational, Register, ResolvedInitialUnit, Scale, UnitTerm, WireError,
};

const DEGC_FROM_K: &str = "<Float64ConversionFrom xml:id=\"degC_from_K\" initialUnit=\"#UAA033\" \
     finalAddend=\"273.15\" exact=\"true\"/>";
const DEGF_FROM_K: &str = "<Float64ConversionFrom xml:id=\"degF_from_K\" initialUnit=\"#NISTu5\" \
     initialAddend=\"-273.15\" multiplicand=\"9\" divisor=\"5\" finalAddend=\"32\" exact=\"true\"/>";
const K_FROM_DEGC: &str = "<Float64ConversionFrom xml:id=\"K_from_degC\" initialUnit=\"#NISTu23\" \
     finalAddend=\"273.15\" exact=\"true\"/>";
const BAD_DEGC: &str = "<Float64ConversionFrom xml:id=\"bad_degC\" initialUnit=\"#NISTu5\" \
     finalAddend=\"-273.16\" exact=\"true\"/>";
const DEGC_AGREEING: &str =
    "<Float64ConversionFrom xml:id=\"degC_from_K\" initialUnit=\"#NISTu5\" \
     initialAddend=\"-273.15\" exact=\"true\"/>";

fn n(text: &str) -> Rational {
    rational(text).unwrap()
}

fn definition(xml: &str) -> Definition {
    Definition::from_xml(xml, DocumentUnits::new()).unwrap()
}

fn document_units(entries: &[(&str, &str)]) -> DocumentUnits {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_owned(), json!(value)))
        .collect()
}

fn with_definition(key: &str, xml: &str) -> Register {
    let mut definitions = Definitions::new();
    definitions.insert(key, definition(xml));
    let mut register = Register::default();
    register.set_definitions(definitions);
    register
}

fn record_identifiers(record: &Value) -> Vec<&str> {
    record["identifiers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|identifier| identifier["id"].as_str())
        .collect()
}

#[test]
fn float64_definitions_parse_and_evaluate_exactly() {
    let model = parse_conversion_xml(DEGC_FROM_K).unwrap();
    assert_eq!(model.kind, ConversionKind::Float64);
    assert_eq!(model.id.as_deref(), Some("degC_from_K"));
    assert_eq!(model.initial_unit.as_deref(), Some("#UAA033"));
    assert_eq!(model.exact, Some(true));
    let degc = Definition::from_xml(DEGC_FROM_K, DocumentUnits::new()).unwrap();
    assert!(degc.exact());
    assert_eq!(degc.model().lexical_decimal("initial_addend"), Some("0"));
    assert_eq!(degc.model().lexical_decimal("multiplicand"), Some("1"));
    assert_eq!(degc.model().lexical_decimal("divisor"), Some("1"));
    assert_eq!(degc.model().lexical_decimal("final_addend"), Some("273.15"));
    assert_eq!(degc.model().lexical_decimal("initialAddend"), Some("0"));
    assert_eq!(degc.model().lexical_decimal("unknown"), None);
    assert_eq!(degc.forward(&n("0")).unwrap(), n("273.15"));
    assert_eq!(degc.forward(&n("100")).unwrap(), n("373.15"));
    assert_eq!(degc.inverse(&n("273.15")).unwrap(), n("0"));
    assert_eq!(degc.inverse(&n("373.15")).unwrap(), n("100"));

    let degf = definition(DEGF_FROM_K);
    assert_eq!(degf.forward(&n("273.15")).unwrap(), n("32"));
    assert_eq!(degf.forward(&n("373.15")).unwrap(), n("212"));
    assert_eq!(degf.inverse(&n("212")).unwrap(), n("373.15"));

    let percent = definition(
        "<Float64ConversionFrom xml:id=\"pct_from_one\" initialUnit=\"#one\" \
         divisor=\"100\" exact=\"true\"/>",
    );
    assert_eq!(percent.forward(&n("1")).unwrap(), n("1/100"));
    assert_eq!(percent.inverse(&n("1/100")).unwrap(), n("1"));

    let long = "0.5729577951308232087679815481";
    let ppd = definition(&format!(
        "<Float64ConversionFrom xml:id=\"ppd_from_deg\" initialUnit=\"#deg\" finalAddend=\"{long}\"/>"
    ));
    assert!(!ppd.exact());
    assert_eq!(ppd.model().exact, None);
    assert_eq!(ppd.model().lexical_decimal("final_addend"), Some(long));
    assert_eq!(ppd.forward(&n("0")).unwrap(), n(long));

    // XSD defaults: a = 0, b = 1, c = 1, d = 0.
    let identity = definition("<Float64ConversionFrom/>");
    assert!(!identity.exact());
    assert_eq!(identity.model().id, None);
    assert_eq!(identity.model().lexical_decimal("multiplicand"), Some("1"));
    assert_eq!(identity.forward(&n("5")).unwrap(), n("5"));
    assert_eq!(identity.inverse(&n("5")).unwrap(), n("5"));
    assert_eq!(identity.initial_unit_id(), "");

    // The reference boolean: true/t/1/y/yes in any case; anything else is
    // simply not exact.
    for spelling in ["true", "1", "t", "y", "yes", "TRUE", "Yes"] {
        assert!(
            definition(&format!("<Float64ConversionFrom exact=\"{spelling}\"/>")).exact(),
            "{spelling}"
        );
    }
    for spelling in ["false", "0", "n", "no", "on", "maybe", " True "] {
        assert!(
            !definition(&format!("<Float64ConversionFrom exact=\"{spelling}\"/>")).exact(),
            "{spelling}"
        );
    }
    // Lexical decimals evaluate with surrounding whitespace ignored and keep
    // XSD spellings such as "+2.50", "1e3", and "1/4".
    let padded = definition(
        "<Float64ConversionFrom xml:id=\"p\" initialUnit=\"#NISTu5\" multiplicand=\" 2 \" \
         initialAddend=\"1e3\" finalAddend=\"+2.50\" divisor=\"1/4\"/>",
    );
    assert_eq!(padded.model().lexical_decimal("multiplicand"), Some(" 2 "));
    assert_eq!(
        padded.coefficients().unwrap(),
        (n("1000"), n("2"), n("1/4"), n("5/2"))
    );
}

#[test]
fn conversion_elements_parse_from_bare_wrapped_and_prefixed_xml() {
    let wrapped = "<Unit xmlns=\"https://schemas.unitsml.org/unitsml/1.0\" xml:id=\"corpus\">\
        <Conversions>\
        <Float64ConversionFrom xml:id=\"a&quot;b\" initialUnit=\"#NISTu5\" multiplicand=\"2\"/>\
        </Conversions></Unit>";
    let model = parse_conversion_xml(wrapped).unwrap();
    assert_eq!(model.kind, ConversionKind::Float64);
    assert_eq!(model.id.as_deref(), Some("a\"b"));
    assert_eq!(model.multiplicand.as_deref(), Some("2"));
    assert_eq!(definition(wrapped).forward(&n("1")).unwrap(), n("2"));

    let prefixed = "<u:Float64ConversionFrom xmlns:u=\"https://schemas.unitsml.org/unitsml/1.0\" \
        xml:id=\"p\" initialUnit=\"#NISTu5\"/>";
    assert_eq!(
        parse_conversion_xml(prefixed).unwrap().id.as_deref(),
        Some("p")
    );
}

#[test]
fn invalid_or_missing_conversion_elements_refuse() {
    let cases = [
        ("<unclosed", "invalid conversion definition XML"),
        (
            "<Unit><Conversions></Conversions></Unit>",
            "no UnitsML conversion element",
        ),
        ("plain text", "invalid conversion definition XML"),
    ];
    for (xml, expected) in cases {
        let error = Definition::from_xml(xml, DocumentUnits::new()).unwrap_err();
        assert!(
            matches!(&error, Error::Conversion(detail) if detail.starts_with(expected)),
            "{xml}: {error}"
        );
        assert_eq!(error.result_class(), "error");
    }
}

#[test]
fn special_and_wsdl_definitions_are_not_executable() {
    let special = Definition::from_xml(
        "<SpecialConversionFrom xml:id=\"sp_from_x\" initialUnit=\"#x\" \
         conversionURL=\"https://example.com/convert\"/>",
        DocumentUnits::new(),
    )
    .unwrap_err();
    assert_eq!(
        special.to_string(),
        "SpecialConversionFrom \"sp_from_x\" is not executable: non-linear conversions have no linear approximation"
    );
    let wsdl = Definition::from_xml(
        "<WSDLConversionFrom xml:id=\"wsdl_from_x\" initialUnit=\"#x\" \
         wsdlURL=\"https://example.com/convert?wsdl\"/>",
        DocumentUnits::new(),
    )
    .unwrap_err();
    assert_eq!(
        wsdl.to_string(),
        "WSDLConversionFrom \"wsdl_from_x\" is not executable: remote conversions are not evaluated"
    );
    let unnamed = parse_conversion_xml("<SpecialConversionFrom initialUnit=\"#x\"/>").unwrap();
    let error = Definition::from_model(unnamed, DocumentUnits::new()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "SpecialConversionFrom nil is not executable: non-linear conversions have no linear approximation"
    );
}

#[test]
fn initial_unit_resolution_prefers_document_units_then_the_register() {
    let degc = Definition::from_xml(DEGC_FROM_K, document_units(&[("UAA033", "kelvin")])).unwrap();
    assert_eq!(degc.initial_unit_id(), "UAA033");
    let ResolvedInitialUnit::Document(value) = degc.resolve_initial_unit().unwrap() else {
        panic!("document-local initialUnit");
    };
    assert_eq!(value, &json!("kelvin"));

    // Document units only answer their own fragment.
    let fallback = Definition::from_xml(
        "<Float64ConversionFrom xml:id=\"d\" initialUnit=\"#NISTu23\" finalAddend=\"273.15\"/>",
        document_units(&[("UAA033", "kelvin")]),
    )
    .unwrap();
    let ResolvedInitialUnit::Register(record) = fallback.resolve_initial_unit().unwrap() else {
        panic!("register initialUnit");
    };
    assert!(record_identifiers(record).contains(&"NISTu23"));
    assert_eq!(record["symbols"][0]["id"], "degC");

    for uri in [
        "#NISTu23",
        "NISTu23",
        "http://si-digital-framework.org/SI/units/degreeCelsius",
    ] {
        let definition = Definition::from_xml(
            &format!(
                "<Float64ConversionFrom xml:id=\"d\" initialUnit=\"{uri}\" finalAddend=\"273.15\"/>"
            ),
            DocumentUnits::new(),
        )
        .unwrap();
        let ResolvedInitialUnit::Register(record) = definition.resolve_initial_unit().unwrap()
        else {
            panic!("{uri}: register initialUnit");
        };
        assert!(
            record_identifiers(record).contains(&"NISTu23"),
            "{uri}: {:?}",
            record_identifiers(record)
        );
    }

    let dangling = Definition::from_xml(
        "<Float64ConversionFrom xml:id=\"dangling\" initialUnit=\"#nowhere\"/>",
        DocumentUnits::new(),
    )
    .unwrap();
    assert_eq!(
        dangling.resolve_initial_unit().unwrap_err().to_string(),
        "unresolvable initialUnit \"#nowhere\": not found in the register"
    );
    let missing = Definition::from_xml(
        "<Float64ConversionFrom xml:id=\"missing\"/>",
        DocumentUnits::new(),
    )
    .unwrap();
    assert_eq!(
        missing.resolve_initial_unit().unwrap_err().to_string(),
        "unresolvable initialUnit \"\": not found in the register"
    );
}

#[test]
fn definitions_replace_canonical_factor_and_offset() {
    let db = with_definition("K", K_FROM_DEGC);
    let degc = db.resolve(&[UnitTerm::new("degC")]).unwrap();
    let kelvin = db.resolve(&[UnitTerm::new("K")]).unwrap();
    assert_eq!(kelvin.factor(), &n("1"));
    assert_eq!(kelvin.offset(), &n("0"));
    assert_eq!(
        Quantity::new(n("20"), degc)
            .convert(&kelvin)
            .unwrap()
            .magnitude(),
        &n("293.15")
    );

    let db = with_definition("degF", DEGF_FROM_K);
    let degc = db.resolve(&[UnitTerm::new("degC")]).unwrap();
    let degf = db.resolve(&[UnitTerm::new("degF")]).unwrap();
    assert_eq!(degf.factor(), &n("5/9"));
    assert_eq!(degf.offset(), &n("229835/900"));
    assert_eq!(degf.scale(), Scale::Interval);
    for (value, expected) in [("20", "68"), ("100", "212")] {
        assert_eq!(
            Quantity::new(n(value), degc.clone())
                .convert(&degf)
                .unwrap()
                .magnitude(),
            &n(expected),
            "{value} degC"
        );
    }

    // Keys match unit identifiers as well as symbols.
    for key in ["NISTu5", "u:kelvin", "K"] {
        let db = with_definition(key, K_FROM_DEGC);
        assert_eq!(
            db.resolve(&[UnitTerm::new("K")]).unwrap().offset(),
            &n("0"),
            "{key}"
        );
    }
    for key in ["NISTu23", "u:degree_Celsius", "Cel", "degC"] {
        let db = with_definition(key, DEGC_AGREEING);
        let degc = db.resolve(&[UnitTerm::new("degC")]).unwrap();
        assert_eq!(degc.factor(), &n("1"), "{key}");
        assert_eq!(degc.offset(), &n("273.15"), "{key}");
    }

    // A prefix scales with the definition, and a difference skips addends.
    let db = with_definition("K", K_FROM_DEGC);
    let millikelvin = db
        .resolve(&[UnitTerm {
            prefix: Some("m".to_owned()),
            ..UnitTerm::new("K")
        }])
        .unwrap();
    assert_eq!(millikelvin.factor(), &n("1/1000"));
    let dd = with_definition("K", K_FROM_DEGC);
    let degc = dd.resolve(&[UnitTerm::new("degC")]).unwrap();
    let kelvin = dd.resolve(&[UnitTerm::new("K")]).unwrap();
    let difference = Quantity::difference(n("5"), degc);
    let converted = difference.convert(&kelvin).unwrap();
    assert_eq!(converted.magnitude(), &n("5"));
    assert_eq!(converted.scale(), Scale::Difference);
}

#[test]
fn definitions_must_agree_with_canonical_data() {
    let db = with_definition("degC", BAD_DEGC);
    let error = db.resolve(&[UnitTerm::new("degC")]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "conversion definition \"bad_degC\" disagrees with canonical data for \"degC\": \
         canonical (1, 5463/20) vs definition (1, 6829/25)"
    );
    assert_eq!(error.result_class(), "error");
    // The default register still resolves the same unit.
    assert_eq!(
        Register::default()
            .resolve(&[UnitTerm::new("degC")])
            .unwrap()
            .offset(),
        &n("273.15")
    );

    // A purely multiplicative definition still disagrees on the offset, and
    // canonical affine data at a power refuses the same way at any power.
    let linear = "<Float64ConversionFrom xml:id=\"degF_linear\" initialUnit=\"#NISTu5\" \
                  multiplicand=\"9\" divisor=\"5\" exact=\"true\"/>";
    let db = with_definition("degF", linear);
    let error = db.resolve(&[UnitTerm::new("degF")]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "conversion definition \"degF_linear\" disagrees with canonical data for \"degF\": \
         canonical (5/9, 45967/180) vs definition (5/9, 0)"
    );
    let error = db
        .resolve(&[UnitTerm {
            power: n("2"),
            ..UnitTerm::new("degF")
        }])
        .unwrap_err();
    assert_eq!(
        error,
        Error::Conversion("affine unit raised to power 2".to_owned())
    );
}

#[test]
fn affine_definitions_refuse_powers_and_composites() {
    let db = with_definition("degF", DEGF_FROM_K);
    let squared = db.resolve(&[UnitTerm {
        power: n("2"),
        ..UnitTerm::new("degF")
    }]);
    assert_eq!(
        squared,
        Err(Error::Conversion(
            "affine unit raised to power 2".to_owned()
        ))
    );
    let fractional = db.resolve(&[UnitTerm {
        power: n("3/2"),
        ..UnitTerm::new("degF")
    }]);
    assert_eq!(
        fractional,
        Err(Error::Conversion(
            "affine unit raised to power 3/2".to_owned()
        ))
    );
    let composite = db.resolve(&[UnitTerm::new("degF"), UnitTerm::new("m")]);
    assert_eq!(composite, Err(Error::AffineComposition));

    // Without definitions the resolved-leaf contract is unchanged.
    let canonical = Register::default().resolve(&[UnitTerm {
        power: n("2"),
        ..UnitTerm::new("degF")
    }]);
    assert_eq!(canonical, Err(Error::AffineComposition));
}

#[test]
fn multiplicative_definitions_power_through_exact_roots() {
    let db = with_definition(
        "h",
        "<Float64ConversionFrom xml:id=\"h_from_s\" initialUnit=\"#NISTu3\" divisor=\"3600\" exact=\"true\"/>",
    );
    let hour = db.resolve(&[UnitTerm::new("h")]).unwrap();
    assert_eq!(hour.factor(), &n("3600"));
    let squared = db
        .resolve(&[UnitTerm {
            power: n("2"),
            ..UnitTerm::new("h")
        }])
        .unwrap();
    assert_eq!(squared.factor(), &n("12960000"));
    let rooted = db
        .resolve(&[UnitTerm {
            power: n("1/2"),
            ..UnitTerm::new("h")
        }])
        .unwrap();
    assert_eq!(rooted.factor(), &n("60"));
    assert_eq!(rooted.dimensions()["Time"], n("1/2"));

    let db = with_definition(
        "min",
        "<Float64ConversionFrom xml:id=\"min_from_s\" initialUnit=\"#NISTu3\" divisor=\"60\" exact=\"true\"/>",
    );
    assert_eq!(
        db.resolve(&[UnitTerm {
            power: n("1/2"),
            ..UnitTerm::new("min")
        }]),
        Err(Error::InexactPower)
    );
}

#[test]
fn zero_and_invalid_coefficients_refuse() {
    let zero_divisor =
        definition("<Float64ConversionFrom xml:id=\"z\" initialUnit=\"#NISTu5\" divisor=\"0\"/>");
    assert_eq!(
        zero_divisor.forward(&n("1")),
        Err(Error::Conversion(
            "conversion definition divisor is zero".to_owned()
        ))
    );
    let zero_multiplicand = definition(
        "<Float64ConversionFrom xml:id=\"z\" initialUnit=\"#NISTu5\" multiplicand=\"0\"/>",
    );
    assert_eq!(
        zero_multiplicand.inverse(&n("1")),
        Err(Error::Conversion(
            "conversion definition multiplicand is zero".to_owned()
        ))
    );
    let invalid = definition(
        "<Float64ConversionFrom xml:id=\"z\" initialUnit=\"#NISTu5\" multiplicand=\"abc\"/>",
    );
    assert!(matches!(
        invalid.forward(&n("1")),
        Err(Error::InvalidNumber(_))
    ));
}

#[test]
fn decode_definitions_matches_the_register_decoder_contract() {
    assert!(decode_definitions(None).unwrap().is_empty());
    let entries = json!([
        {"key": "K", "xml": K_FROM_DEGC},
        {"key": "degF", "xml": DEGF_FROM_K},
    ]);
    let definitions = decode_definitions(Some(&entries)).unwrap();
    assert_eq!(definitions.len(), 2);
    assert!(!definitions.is_empty());
    assert!(definitions.get("K").is_some());
    assert!(definitions.get("degF").is_some());

    assert!(matches!(
        decode_definitions(Some(&Value::Null)),
        Err(WireError::Invalid(detail)) if detail == "invalid or missing definitions"
    ));
    let extra = json!([{"key": "K", "xml": K_FROM_DEGC, "factor": "1"}]);
    assert!(matches!(
        decode_definitions(Some(&extra)),
        Err(WireError::Invalid(_))
    ));
    let missing = json!([{"key": "K"}]);
    assert!(matches!(
        decode_definitions(Some(&missing)),
        Err(WireError::Invalid(_))
    ));
    let special = json!([{"key": "x", "xml": "<SpecialConversionFrom xml:id=\"s\"/>"}]);
    assert!(matches!(
        decode_definitions(Some(&special)),
        Err(WireError::Algebra(Error::Conversion(detail))) if detail.starts_with("SpecialConversionFrom")
    ));
    let too_many = Value::Array(vec![json!({"key": "K", "xml": K_FROM_DEGC}); 257]);
    assert!(matches!(
        decode_definitions(Some(&too_many)),
        Err(WireError::Algebra(Error::ResourceLimit))
    ));

    // Registers are independent: a definition on one never leaks to another.
    let defined = with_definition("degC", BAD_DEGC);
    assert!(defined.resolve(&[UnitTerm::new("degC")]).is_err());
    assert!(Register::default()
        .resolve(&[UnitTerm::new("degC")])
        .is_ok());
}

#[test]
fn wire_convert_uses_definitions() {
    let wire = |request: Value| evaluate_json(request.to_string().as_bytes());
    let degc = json!({"value": "20", "terms": [{"unit": "degC"}]});
    let reply = wire(json!({
        "op": "convert",
        "left": degc,
        "right": {"terms": [{"unit": "K"}]},
        "definitions": [{"key": "K", "xml": K_FROM_DEGC}],
    }));
    assert_eq!(reply["class"], "value");
    assert_eq!(reply["value"]["magnitude"], "5863/20");

    for (value, expected) in [("20", "68"), ("100", "212")] {
        let reply = wire(json!({
            "op": "convert",
            "left": {"value": value, "terms": [{"unit": "degC"}]},
            "right": {"terms": [{"unit": "degF"}]},
            "definitions": [{"key": "degF", "xml": DEGF_FROM_K}],
        }));
        assert_eq!(reply["class"], "value", "{value}: {reply}");
        assert_eq!(reply["value"]["magnitude"], expected, "{value}");
    }

    let reply = wire(json!({
        "op": "convert",
        "left": {"value": "5", "terms": [{"unit": "degC"}], "difference": true},
        "right": {"terms": [{"unit": "K"}]},
        "definitions": [{"key": "K", "xml": K_FROM_DEGC}],
    }));
    assert_eq!(reply["class"], "value");
    assert_eq!(reply["value"]["magnitude"], "5");
    assert_eq!(reply["value"]["scale"], "difference");

    let reply = wire(json!({
        "op": "convert",
        "left": {"value": "20", "terms": [{"unit": "K"}]},
        "right": {"terms": [{"unit": "degC"}]},
        "definitions": [{"key": "degC", "xml": BAD_DEGC}],
    }));
    assert_eq!(reply["class"], "error");
    assert_eq!(reply["error"]["code"], "conversion_error");
    assert!(reply["error"]["detail"]
        .as_str()
        .unwrap()
        .contains("disagrees with canonical data"));
}

#[test]
fn wire_canonical_reports_factor_offset_and_definition_refusals() {
    let wire = |request: Value| evaluate_json(request.to_string().as_bytes());
    let reply = wire(json!({
        "op": "canonical",
        "left": {"terms": [{"unit": "m", "prefix": "k", "power": "2"}]},
    }));
    assert_eq!(reply["class"], "value");
    assert_eq!(reply["value"], json!({"factor": "1000000", "offset": "0"}));

    let reply = wire(json!({
        "op": "canonical",
        "left": {"terms": [{"unit": "degC"}]},
    }));
    assert_eq!(reply["value"], json!({"factor": "1", "offset": "5463/20"}));

    let reply = wire(json!({
        "op": "canonical",
        "left": {"terms": [{"unit": "degF", "power": "2"}]},
        "definitions": [{"key": "degF", "xml": DEGF_FROM_K}],
    }));
    assert_eq!(reply["class"], "error");
    assert_eq!(reply["error"]["code"], "conversion_error");
    assert_eq!(reply["error"]["detail"], "affine unit raised to power 2");

    // The resolved-leaf contract without definitions is unchanged.
    let reply = wire(json!({
        "op": "resolve",
        "left": {"value": "1", "terms": [{"unit": "degC", "power": "2"}]},
    }));
    assert_eq!(reply["error"]["code"], "affine_composition");
}

#[test]
fn wire_definition_and_resolve_initial_unit_operations() {
    let wire = |request: Value| evaluate_json(request.to_string().as_bytes());
    let metadata = wire(json!({
        "op": "definition",
        "xml": DEGC_FROM_K,
        "document_units": {"UAA033": "kelvin"},
    }));
    assert_eq!(metadata["class"], "value");
    assert_eq!(
        metadata["value"],
        json!({
            "kind": "Float64ConversionFrom",
            "id": "degC_from_K",
            "exact": true,
            "initial_unit": "#UAA033",
            "lexical": {
                "initial_addend": "0",
                "multiplicand": "1",
                "divisor": "1",
                "final_addend": "273.15",
            },
        })
    );
    for (direction, input, expected) in [
        ("forward", "0", "5463/20"),
        ("forward", "100", "7463/20"),
        ("inverse", "273.15", "0"),
        ("inverse", "373.15", "100"),
    ] {
        let reply = wire(json!({
            "op": "definition",
            "xml": DEGC_FROM_K,
            "document_units": {"UAA033": "kelvin"},
            "direction": direction,
            "input": input,
        }));
        assert_eq!(reply["class"], "value", "{direction}({input}): {reply}");
        assert_eq!(reply["value"]["value"], expected, "{direction}({input})");
    }
    let non_exact = wire(json!({
        "op": "definition",
        "xml": "<Float64ConversionFrom xml:id=\"ppd\" initialUnit=\"#deg\" \
                finalAddend=\"0.5729577951308232087679815481\"/>",
    }));
    assert_eq!(non_exact["value"]["exact"], false);
    assert_eq!(
        non_exact["value"]["lexical"]["final_addend"],
        "0.5729577951308232087679815481"
    );

    for (xml, expected) in [
        (
            "<SpecialConversionFrom xml:id=\"sp_from_x\" initialUnit=\"#x\" \
             conversionURL=\"https://example.com/convert\"/>",
            "SpecialConversionFrom \"sp_from_x\" is not executable",
        ),
        (
            "<WSDLConversionFrom xml:id=\"wsdl_from_x\" initialUnit=\"#x\" \
             wsdlURL=\"https://example.com/convert?wsdl\"/>",
            "WSDLConversionFrom \"wsdl_from_x\" is not executable",
        ),
    ] {
        let reply = wire(json!({"op": "definition", "xml": xml}));
        assert_eq!(reply["class"], "error");
        assert_eq!(reply["error"]["code"], "conversion_error");
        assert!(reply["error"]["detail"]
            .as_str()
            .unwrap()
            .starts_with(expected));
    }

    let reply =
        wire(json!({"op":"definition","xml":DEGC_FROM_K,"direction":"sideways","input":"1"}));
    assert_eq!(reply["error"]["code"], "invalid_request");
    let reply = wire(json!({"op":"definition","xml":DEGC_FROM_K,"input":"1"}));
    assert_eq!(reply["error"]["code"], "invalid_request");
    let reply = wire(json!({"op":"definition","xml":DEGC_FROM_K,"direction":"forward"}));
    assert_eq!(reply["error"]["code"], "invalid_request");

    let document = wire(json!({
        "op": "resolve_initial_unit",
        "xml": DEGC_FROM_K,
        "document_units": {"UAA033": "kelvin"},
    }));
    assert_eq!(
        document["value"],
        json!({"source": "document", "document_unit": "kelvin"})
    );
    let register = wire(json!({
        "op": "resolve_initial_unit",
        "xml": "<Float64ConversionFrom xml:id=\"d\" initialUnit=\"#NISTu23\"/>",
    }));
    assert_eq!(register["value"]["source"], "register");
    assert_eq!(register["value"]["id"], "NISTu23");
    assert_eq!(register["value"]["symbol"], "degC");
    assert!(register["value"]["identifiers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|identifier| identifier == "NISTu23"));
    let uri = wire(json!({
        "op": "resolve_initial_unit",
        "xml": "<Float64ConversionFrom xml:id=\"d\" \
                initialUnit=\"http://si-digital-framework.org/SI/units/degreeCelsius\"/>",
    }));
    assert_eq!(uri["value"]["id"], "NISTu23");
    let dangling = wire(json!({
        "op": "resolve_initial_unit",
        "xml": "<Float64ConversionFrom xml:id=\"dangling\" initialUnit=\"#nowhere\"/>",
        "document_units": {},
    }));
    assert_eq!(dangling["error"]["code"], "conversion_error");
    assert_eq!(
        dangling["error"]["detail"],
        "unresolvable initialUnit \"#nowhere\": not found in the register"
    );
    let bad_units = wire(json!({
        "op": "resolve_initial_unit",
        "xml": DEGC_FROM_K,
        "document_units": ["not", "an", "object"],
    }));
    assert_eq!(bad_units["error"]["code"], "invalid_request");

    let bad_definitions = wire(json!({
        "op": "convert",
        "left": {"value": "20", "terms": [{"unit": "degC"}]},
        "right": {"terms": [{"unit": "K"}]},
        "definitions": {"key": "K", "xml": K_FROM_DEGC},
    }));
    assert_eq!(bad_definitions["error"]["code"], "invalid_request");
}
