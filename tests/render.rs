#![cfg(feature = "render")]

use serde_json::{json, Value};
use unitsml_rs::{
    evaluate_json, normalize_expression, render_model, split_input, RenderExtras, RenderFormat,
    RenderOptions,
};

fn render(
    model: &Value,
    text: &str,
    extras: &RenderExtras,
    options: &RenderOptions,
    format: RenderFormat,
) -> String {
    render_model(model, text, extras, options, format).unwrap_or_else(|error| {
        panic!("{} on {text:?}: {error}", format.name());
    })
}

#[test]
fn simple_unit_renders_every_format() {
    let model = json!({"unitName": "m"});
    let extras = RenderExtras::default();
    let options = RenderOptions::default();
    assert_eq!(
        render(&model, "m", &extras, &options, RenderFormat::NormText),
        "m"
    );
    assert_eq!(
        render(&model, "m", &extras, &options, RenderFormat::Latex),
        "\\ensuremath{\\mathrm{m}}"
    );
    assert_eq!(
        render(&model, "m", &extras, &options, RenderFormat::AsciiMath),
        "m"
    );
    assert_eq!(
        render(&model, "m", &extras, &options, RenderFormat::Html),
        "m"
    );
    assert_eq!(
        render(&model, "m", &extras, &options, RenderFormat::Unicode),
        "m"
    );

    let xml = render(&model, "m", &extras, &options, RenderFormat::Xml);
    assert!(xml.starts_with(
        "<Unit xmlns=\"https://schema.unitsml.org/unitsml/1.0\" dimensionURL=\"#NISTd1\" xml:id=\"U_NISTu1\">"
    ));
    assert!(xml.contains("  <UnitName xml:lang=\"en\">metre</UnitName>"));
    assert!(xml.contains("  <UnitSystem name=\"SI\" type=\"SI_base\" xml:lang=\"en\"/>"));
    assert!(xml.contains(
        "<Dimension xmlns=\"https://schema.unitsml.org/unitsml/1.0\" xml:id=\"NISTd1\">\n  <Length symbol=\"L\" powerNumerator=\"1\"/>\n</Dimension>"
    ));
    assert!(!xml.contains("<RootUnits>"));
    assert!(!xml.contains("<Quantity"));

    let mathml = render(&model, "m", &extras, &options, RenderFormat::Mathml);
    assert_eq!(
        mathml,
        "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\">\n  <mi mathvariant=\"normal\">m</mi>\n</math>"
    );
}

#[test]
fn quotient_applies_exponent_inversion_and_value_extra() {
    // The structural model is what the AsciiUnits parser produces, before the
    // renderer applies the "/" exponent rule.
    let model = json!({
        "value": [
            {"unitName": "m"},
            {"text": "/"},
            {"unitName": "s", "powerNumerator": {"value": "2"}}
        ]
    });
    let extras = RenderExtras {
        value: Some("9.80665".to_owned()),
        ..Default::default()
    };
    let options = RenderOptions::default();
    assert_eq!(
        render(&model, "m/s^2", &extras, &options, RenderFormat::NormText),
        "m/s^2"
    );
    assert_eq!(
        render(&model, "m/s^2", &extras, &options, RenderFormat::AsciiMath),
        "9.80665 m/s^-2"
    );
    assert_eq!(
        render(&model, "m/s^2", &extras, &options, RenderFormat::Latex),
        "9.80665 \\ensuremath{\\mathrm{m}}\\cdot \\ensuremath{\\mathrm{s}}^-2"
    );
    assert_eq!(
        render(&model, "m/s^2", &extras, &options, RenderFormat::Html),
        "9.80665&#xa0;m&#x22c5;s<sup>&#x2212;2</sup>"
    );
    assert_eq!(
        render(&model, "m/s^2", &extras, &options, RenderFormat::Unicode),
        "9.80665 m/s^-2"
    );
    let xml = render(&model, "m/s^2", &extras, &options, RenderFormat::Xml);
    assert!(xml.contains("dimensionURL=\"#D_LT-2\" xml:id=\"U_NISTu1.u3e-2/1\""));
    assert!(xml.contains("<UnitName xml:lang=\"en\">meter per second squared</UnitName>"));
    assert!(xml.contains(
        "<UnitSymbol type=\"HTML\">9.80665&#xa0;m&#x22c5;s<sup>&#x2212;2</sup></UnitSymbol>"
    ));
    assert!(xml.contains(
        "  <RootUnits>\n    <EnumeratedRootUnit unit=\"metre\"/>\n    <EnumeratedRootUnit unit=\"second\" powerNumerator=\"-2\"/>\n  </RootUnits>"
    ));
    let mathml = render(&model, "m/s^2", &extras, &options, RenderFormat::Mathml);
    assert!(mathml.contains("<mn>9.80665</mn>"));
    assert!(mathml.contains("<mspace width=\"thickmathspace\"/>"));
}

#[test]
fn plane_angle_units_attach_the_value_without_a_space() {
    let model = json!({"unitName": "deg"});
    let extras = RenderExtras {
        value: Some("30".to_owned()),
        ..Default::default()
    };
    let options = RenderOptions::default();
    assert_eq!(
        render(&model, "deg", &extras, &options, RenderFormat::AsciiMath),
        "30deg"
    );
    assert_eq!(
        render(&model, "deg", &extras, &options, RenderFormat::Html),
        "30&#176;"
    );
    assert_eq!(
        render(&model, "deg", &extras, &options, RenderFormat::Unicode),
        "30º"
    );
    assert_eq!(
        render(&model, "deg", &extras, &options, RenderFormat::Latex),
        "30\\ensuremath{\\mathrm{^{\\circ}}}"
    );
    let xml = render(&model, "deg", &extras, &options, RenderFormat::Xml);
    assert!(xml.contains("xml:id=\"U_NISTu149\""));
    assert!(xml.contains("<UnitName xml:lang=\"en\">degree (degree of arc)</UnitName>"));
    assert!(xml.contains("<Dimension xmlns=\"https://schema.unitsml.org/unitsml/1.0\" xml:id=\"NISTd9\">\n  <PlaneAngle symbol=\"phi\" powerNumerator=\"1\"/>\n</Dimension>"));
    assert!(xml.contains("xml:id=\"NISTq9\" quantityType=\"base\" dimensionURL=\"#NISTd9\""));
    let mathml = render(&model, "deg", &extras, &options, RenderFormat::Mathml);
    assert!(mathml.contains("<mn>30</mn>"));
    assert!(!mathml.contains("<mspace"));
}

#[test]
fn multiplier_extra_and_fences_render() {
    let model = json!({
        "value": [
            {"open": "(", "value": {"unitName": "Hz", "powerNumerator": {"value": "10"}}, "close": ")"},
            {"text": "*"},
            {"unitName": "darcy", "powerNumerator": {"value": "100"}}
        ]
    });
    let extras = RenderExtras {
        multiplier: Some("xx".to_owned()),
        ..Default::default()
    };
    let options = RenderOptions::default();
    let text = "(Hz^10)*(darcy^100)";
    assert_eq!(
        render(&model, text, &extras, &options, RenderFormat::AsciiMath),
        "(Hz^10)xxd^100"
    );
    assert_eq!(
        render(&model, text, &extras, &options, RenderFormat::Latex),
        "(\\ensuremath{\\mathrm{Hz}}^10)xx\\ensuremath{\\mathrm{d}}^100"
    );
    assert_eq!(
        render(&model, text, &extras, &options, RenderFormat::Html),
        "(Hz<sup>10</sup>)xxd<sup>100</sup>"
    );
    assert_eq!(
        render(&model, text, &extras, &options, RenderFormat::Unicode),
        "(Hz^10)xxd^100"
    );
    let mathml = render(&model, text, &extras, &options, RenderFormat::Mathml);
    assert!(mathml.contains("<mo>xx</mo>"));

    // The explicit_parenthesis option controls whether fences are shown.
    let fenced = json!({"open": "(", "value": {"unitName": "Hz"}, "close": ")"});
    let shown = RenderOptions::default();
    assert_eq!(
        render(&fenced, "(Hz)", &extras, &shown, RenderFormat::Html),
        "(Hz)"
    );
    let hidden = RenderOptions {
        explicit_parenthesis: Some(false),
        ..Default::default()
    };
    assert_eq!(
        render(
            &fenced,
            "(Hz)",
            &RenderExtras::default(),
            &hidden,
            RenderFormat::Html
        ),
        "Hz"
    );
}

#[test]
fn sqrt_sets_half_powers() {
    let model = json!({"value": {"unitName": "Hz"}});
    let extras = RenderExtras::default();
    let options = RenderOptions::default();
    assert_eq!(
        render(
            &model,
            "sqrt(Hz)",
            &extras,
            &options,
            RenderFormat::AsciiMath
        ),
        "Hz^0.5"
    );
    assert_eq!(
        render(&model, "sqrt(Hz)", &extras, &options, RenderFormat::Latex),
        "\\ensuremath{\\mathrm{Hz}}^0.5"
    );
    assert_eq!(
        render(&model, "sqrt(Hz)", &extras, &options, RenderFormat::Html),
        "Hz<sup>0.5</sup>"
    );
    let xml = render(&model, "sqrt(Hz)", &extras, &options, RenderFormat::Xml);
    assert!(xml.contains("dimensionURL=\"#D_T-0.5\" xml:id=\"U_Hz0.5\""));
    assert!(xml.contains(
        "<Dimension xmlns=\"https://schema.unitsml.org/unitsml/1.0\" xml:id=\"D_T-0.5\">\n  <Time symbol=\"T\" powerNumerator=\"-0.5\"/>\n</Dimension>"
    ));
    let mathml = render(&model, "sqrt(Hz)", &extras, &options, RenderFormat::Mathml);
    assert!(mathml.contains("<msup>"));
    assert!(mathml.contains("<mn>0.5</mn>"));
}

#[test]
fn dimension_expression_renders_its_components() {
    let model = json!({
        "value": [
            {"dimensionName": "dim_Theta"},
            {"text": " "},
            {"dimensionName": "dim_L"}
        ]
    });
    let extras = RenderExtras::default();
    let options = RenderOptions::default();
    let text = "dim_Theta dim_L";
    assert_eq!(
        render(&model, text, &extras, &options, RenderFormat::AsciiMath),
        "Theta L"
    );
    assert_eq!(
        render(&model, text, &extras, &options, RenderFormat::Latex),
        "\\ensuremath{\\mathsf{\\Theta}}\\cdot \\ensuremath{\\mathsf{L}}"
    );
    assert_eq!(
        render(&model, text, &extras, &options, RenderFormat::Html),
        "&#x1D760;&#x22c5;&#x1D5AB;"
    );
    assert_eq!(
        render(&model, text, &extras, &options, RenderFormat::Unicode),
        "𝝧 𝖫"
    );
    assert_eq!(
        render(&model, text, &extras, &options, RenderFormat::Xml),
        "<Dimension xmlns=\"https://schema.unitsml.org/unitsml/1.0\" xml:id=\"D_LTheta\">\n  <Length symbol=\"L\" powerNumerator=\"1\"/>\n  <ThermodynamicTemperature symbol=\"Theta\" powerNumerator=\"1\"/>\n</Dimension>"
    );
}

#[test]
fn prefix_only_input_renders_prefix_dimension_and_quantity() {
    let model = json!({"prefixName": "d", "onlyInstance": false});
    let extras = RenderExtras::default();
    let options = RenderOptions::default();
    assert_eq!(
        render(&model, "d-", &extras, &options, RenderFormat::NormText),
        "d-"
    );
    assert_eq!(
        render(&model, "d-", &extras, &options, RenderFormat::AsciiMath),
        "d"
    );
    assert_eq!(
        render(&model, "d-", &extras, &options, RenderFormat::Latex),
        "d"
    );
    let xml = render(&model, "d-", &extras, &options, RenderFormat::Xml);
    assert!(xml.starts_with(
        "<Prefix xmlns:xml=\"http://www.w3.org/XML/1998/namespace\" xmlns=\"https://schema.unitsml.org/unitsml/1.0\" prefixBase=\"10\" prefixPower=\"-1\" xml:id=\"NISTp10_-1\">\n  <PrefixName xml:lang=\"en\">deci</PrefixName>"
    ));
    assert!(xml.contains("<PrefixSymbol type=\"HTML\">d</PrefixSymbol>"));
    assert!(xml.contains("<Dimension xmlns=\"https://schema.unitsml.org/unitsml/1.0\" xml:id=\"NISTd3\">\n  <Time symbol=\"T\" powerNumerator=\"1\"/>\n</Dimension>"));
    assert!(xml.contains("xml:id=\"NISTq3\" quantityType=\"base\" dimensionURL=\"#NISTd3\""));
    let mathml = render(&model, "d-", &extras, &options, RenderFormat::Mathml);
    assert_eq!(
        mathml,
        "<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\">\n  <mi>d</mi>\n</math>"
    );
}

#[test]
fn split_input_separates_wrapper_extras_and_normalizes_minus() {
    let (text, extras) = split_input("unitsml(((Hz^10))*(darcy^100), multiplier: xx)");
    assert_eq!(text, "((Hz^10))*(darcy^100)");
    assert_eq!(extras.multiplier.as_deref(), Some("xx"));

    let (text, extras) = split_input("unitsml(cd*sr*m^(-2),symbol:cd cdot sr cdot m^(-2))");
    assert_eq!(text, "cd*sr*m^(-2)");
    assert_eq!(extras.symbol.as_deref(), Some("cd cdot sr cdot m^(-2)"));

    let (text, extras) = split_input("unitsml(kg, name: custom kilogram)");
    assert_eq!(text, "kg");
    assert_eq!(extras.name.as_deref(), Some("custom kilogram"));

    let (text, extras) = split_input("unitsml(degC, value: 30.2)");
    assert_eq!(text, "degC");
    assert_eq!(extras.value.as_deref(), Some("30.2"));

    let (text, extras) = split_input("unitsml(m)");
    assert_eq!(text, "m");
    assert_eq!(extras, RenderExtras::default());

    assert_eq!(normalize_expression("m−2"), "m-2");
}

#[test]
fn render_wire_operation_returns_rendered_strings_and_refusals() {
    let reply = evaluate_json(
        br#"{"op":"render","format":"latex","left":{"model":{"unitName":"m"},"text":"m"}}"#,
    );
    assert_eq!(reply["class"], "value");
    assert_eq!(reply["value"], "\\ensuremath{\\mathrm{m}}");

    let reply = evaluate_json(
        br#"{"op":"render","format":"xml","left":{"model":{"unitName":"m"},"text":"m","extras":{"name":"metre custom"}}}"#,
    );
    assert_eq!(reply["class"], "value");
    assert!(reply["value"]
        .as_str()
        .unwrap()
        .contains("<UnitName xml:lang=\"en\">metre custom</UnitName>"));

    let reply = evaluate_json(
        br#"{"op":"render","format":"asciimath","left":{"model":{"value":[{"unitName":"m"},{"text":"/"},{"unitName":"s","powerNumerator":{"value":"2"}}]},"text":"m/s^2","extras":{"value":"9.80665"}}}"#,
    );
    assert_eq!(reply["value"], "9.80665 m/s^-2");

    let refused =
        evaluate_json(br#"{"op":"render","format":"pdf","left":{"model":{"unitName":"m"}}}"#);
    assert_eq!(refused["class"], "error");
    assert_eq!(refused["error"]["code"], "invalid_request");

    let refused =
        evaluate_json(br#"{"op":"render","format":"latex","left":{"model":{"nonsense":true}}}"#);
    assert_eq!(refused["class"], "error");
    assert_eq!(refused["error"]["code"], "invalid_request");

    let refused = evaluate_json(br#"{"op":"render","format":"latex","left":{}}"#);
    assert_eq!(refused["class"], "error");
    assert_eq!(refused["error"]["code"], "invalid_request");
}

#[test]
fn deeply_nested_models_refuse_instead_of_overflowing() {
    let mut model = json!({"unitName": "m"});
    for _ in 0..300 {
        model = json!({"open": "(", "value": model, "close": ")"});
    }
    let error = render_model(
        &model,
        "m",
        &RenderExtras::default(),
        &RenderOptions::default(),
        RenderFormat::Html,
    )
    .unwrap_err();
    assert_eq!(error.code(), "invalid_request");
}

#[test]
fn render_format_names_round_trip() {
    for (name, format) in [
        ("norm_text", RenderFormat::NormText),
        ("xml", RenderFormat::Xml),
        ("latex", RenderFormat::Latex),
        ("asciimath", RenderFormat::AsciiMath),
        ("html", RenderFormat::Html),
        ("unicode", RenderFormat::Unicode),
        ("mathml", RenderFormat::Mathml),
    ] {
        assert_eq!(RenderFormat::from_name(name), Some(format));
        assert_eq!(format.name(), name);
    }
    assert_eq!(RenderFormat::from_name("pdf"), None);
}
