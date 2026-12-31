//! The `unitsml` command line binary: commands, output shapes and exit codes.
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn run(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_unitsml"))
        .args(args)
        .output()
        .expect("run the unitsml binary");
    (
        output.status.code().expect("exit code"),
        String::from_utf8(output.stdout).expect("UTF-8 stdout"),
        String::from_utf8(output.stderr).expect("UTF-8 stderr"),
    )
}

fn assert_success(args: &[&str]) -> String {
    let (status, out, err) = run(args);
    assert_eq!(status, 0, "{args:?} failed: {err}");
    assert!(err.is_empty(), "{args:?} wrote to stderr: {err}");
    out
}

fn assert_status(args: &[&str], expected: i32) -> String {
    let (status, out, err) = run(args);
    assert_eq!(status, expected, "{args:?}: stdout {out:?}, stderr {err:?}");
    err
}

fn parsed_json(args: &[&str]) -> Value {
    let out = assert_success(args);
    serde_json::from_str(&out).unwrap_or_else(|error| panic!("{args:?}: {error}: {out}"))
}

fn temp_file(name: &str, content: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("unitsml-cli-{}-{name}", std::process::id()));
    fs::write(&path, content).expect("write fixture");
    path
}

const DEG_F_XML: &str = r##"<Unit xmlns="https://schemas.unitsml.org/unitsml/1.0" xml:id="degF">
  <Conversions>
    <Float64ConversionFrom xml:id="degF_from_K" initialUnit="#NISTu5"
      initialAddend="-273.15" multiplicand="9" divisor="5" finalAddend="32"
      exact="true"/>
  </Conversions>
</Unit>
"##;

const EMPTY_UNIT_XML: &str =
    r#"<Unit xmlns="https://schemas.unitsml.org/unitsml/1.0" xml:id="x"/>"#;

const SPECIAL_UNIT_XML: &str = r##"<Unit xmlns="https://schemas.unitsml.org/unitsml/1.0" xml:id="x">
  <Conversions>
    <SpecialConversionFrom xml:id="s" initialUnit="#NISTu5" conversionURL="https://example.com/convert"/>
  </Conversions>
</Unit>
"##;

#[test]
fn help_and_version() {
    let usage = assert_success(&[]);
    assert!(usage.starts_with("Usage: unitsml COMMAND [options]\n"));
    assert!(usage.contains("  parse EXPRESSION"));
    assert!(usage.contains("  convert VALUE UNIT"));
    assert!(usage.contains("  lookup QUERY"));
    assert!(usage.contains("  version"));
    assert!(usage.contains("  help [COMMAND]"));
    assert_eq!(assert_success(&["help"]), usage);
    assert_eq!(assert_success(&["--help"]), usage);
    assert_eq!(assert_success(&["help", "bogus"]), usage);

    let convert = assert_success(&["help", "convert"]);
    assert!(convert.starts_with("Usage: unitsml convert VALUE UNIT --to TARGET [options]\n"));
    assert!(convert.contains("  --to TARGET          target unit expression (required)\n"));
    assert!(convert
        .contains("  --equivalence NAME   convert across dimensions: spectral, mass_energy, temperature_energy\n"));
    assert!(
        convert.contains("  --definitions FILE   XML with a <Unit xml:id=\"...\"><Conversions>\n")
    );
    assert!(convert.contains("  --decimal            print the result as a decimal\n"));
    assert!(convert.contains("  --json               print a JSON object\n"));

    let parse = assert_success(&["help", "parse"]);
    assert!(parse.starts_with("Usage: unitsml parse EXPRESSION [--format FORMAT] [--json]\n"));
    assert!(parse.contains(
        "--format renders one format: ucum, xml, mathml, latex, asciimath, html, unicode.\n"
    ));
    assert!(parse.contains("Inline key: value extras (name, symbol, multiplier, value, quantity) are\npassed to the renderers.\n"));
    assert_eq!(assert_success(&["parse", "--help"]), parse);
    assert_eq!(assert_success(&["--help", "parse"]), parse);

    assert!(assert_success(&["help", "lookup"]).starts_with(
        "Usage: unitsml lookup QUERY [--quantities | --prefixes | --dimensions] [--json]\n"
    ));

    for args in [&["version"][..], &["--version"], &["-v"]] {
        assert_eq!(
            assert_success(args).trim(),
            env!("CARGO_PKG_VERSION"),
            "{args:?}"
        );
    }
}

#[test]
fn unknown_command_is_a_usage_error() {
    let (status, out, err) = run(&["bogus"]);
    assert_eq!(status, 2);
    assert!(out.is_empty());
    assert_eq!(
        err,
        format!(
            "unitsml: unknown command \"bogus\"\n{}",
            assert_success(&[])
        )
    );
}

#[test]
fn parse_summarises_an_expression() {
    assert_eq!(
        assert_success(&["parse", "m/s"]),
        "norm_text: m/s\ndimension:  NISTd11\nkind:       -\n"
    );
    assert_eq!(
        assert_success(&["parse", "unitsml(m/s)"]),
        "norm_text: m/s\ndimension:  NISTd11\nkind:       -\n"
    );
    // The unitsml(...) wrapper and comma-separated extras are stripped.
    assert_eq!(
        assert_success(&["parse", "unitsml(m/s, quantity: speed)"]),
        "norm_text: m/s\ndimension:  NISTd11\nkind:       -\n"
    );
    assert_eq!(
        assert_success(&["parse", "degK"]),
        "norm_text: degK\ndimension:  NISTd5\nkind:       ITS-90 temperature (K)\n"
    );
    assert_eq!(
        assert_success(&["parse", "--", "m/s"]),
        "norm_text: m/s\ndimension:  NISTd11\nkind:       -\n"
    );

    let payload = parsed_json(&["parse", "unitsml(degK)", "--json"]);
    assert_eq!(
        payload,
        json!({
            "expression": "degK",
            "norm_text": "degK",
            "dimension_id": "NISTd5",
            "dimension_vector": {"ThermodynamicTemperature": 1},
            "quantity_kind": "ITS-90 temperature (K)",
        })
    );

    let payload = parsed_json(&["parse", "m/s", "--json"]);
    assert_eq!(
        payload,
        json!({
            "expression": "m/s",
            "norm_text": "m/s",
            "dimension_id": "NISTd11",
            "dimension_vector": {"Length": 1, "Time": -1},
            "quantity_kind": null,
        })
    );

    let payload = parsed_json(&["parse", "m^(1/2)", "--json"]);
    assert_eq!(
        payload,
        json!({
            "expression": "m^(1/2)",
            "norm_text": "m^(1/2)",
            "dimension_id": null,
            "dimension_vector": {"Length": "1/2"},
            "quantity_kind": null,
        })
    );

    // A sqrt tree reports no dimension vector, as the reference CLIs do.
    let payload = parsed_json(&["parse", "sqrt(Hz)", "--json"]);
    assert_eq!(
        payload,
        json!({
            "expression": "sqrt(Hz)",
            "norm_text": "sqrt(Hz)",
            "dimension_id": null,
            "dimension_vector": null,
            "quantity_kind": null,
        })
    );

    let payload = parsed_json(&["parse", "m/s", "--json"]);
    assert!(payload.get("format").is_none());
    assert!(payload.get("render").is_none());
}

#[test]
fn parse_renders_ucum_and_formula_formats() {
    assert_eq!(
        assert_success(&["parse", "m/s", "--format", "ucum"]),
        "m.s-1\n"
    );
    assert_eq!(
        assert_success(&["parse", "unitsml(degK)", "--format", "ucum"]),
        "K\n"
    );
    assert_eq!(
        assert_success(&["parse", "unitsml(km/h)", "--format=ucum", "--json"]),
        concat!(
            r#"{"expression":"km/h","norm_text":"km/h","dimension_id":"NISTd11","#,
            r#""dimension_vector":{"Length":1,"Time":-1},"quantity_kind":null,"#,
            r#""format":"ucum","render":"km.h-1"}"#,
            "\n"
        )
    );

    assert_eq!(
        assert_success(&["parse", "m/s", "--format", "latex"]),
        "\\ensuremath{\\mathrm{m}}\\cdot \\ensuremath{\\mathrm{s}}^-1\n"
    );
    assert_eq!(
        assert_success(&["parse", "m/s", "--format", "asciimath"]),
        "m/s^-1\n"
    );
    assert_eq!(
        assert_success(&["parse", "m/s", "--format", "unicode"]),
        "m/s^-1\n"
    );
    assert_eq!(
        assert_success(&["parse", "m/s", "--format", "html"]),
        "m&#x22c5;s<sup>&#x2212;1</sup>\n"
    );
    let mathml = assert_success(&["parse", "m/s", "--format", "mathml"]);
    assert!(mathml
        .starts_with("<math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\">\n"));
    assert!(mathml.contains("<msup>"));
    let xml = assert_success(&["parse", "unitsml(degK)", "--format", "xml"]);
    assert!(xml.starts_with("<Unit xmlns=\"https://schema.unitsml.org/unitsml/1.0\""));
    assert!(
        xml.contains("<UnitName xml:lang=\"en\">kelvin</UnitName>"),
        "{xml}"
    );

    let payload = parsed_json(&["parse", "unitsml(km/h)", "--format", "latex", "--json"]);
    assert_eq!(payload["format"], json!("latex"));
    assert_eq!(
        payload["render"],
        json!("k\\ensuremath{\\mathrm{m}}\\cdot \\ensuremath{\\mathrm{h}}^-1")
    );

    let err = assert_status(&["parse", "m/s", "--format", "pdf"], 2);
    assert!(
        err.contains(
            "invalid argument: --format pdf (supported: ucum, xml, mathml, latex, asciimath, html, unicode)"
        ),
        "{err}"
    );
    let err = assert_status(&["parse", "m/s", "--format=pdf"], 2);
    assert!(err.contains("invalid argument: --format=pdf"), "{err}");
    let err = assert_status(&["parse", "m/s", "--format", "norm_text"], 2);
    assert!(
        err.contains("invalid argument: --format norm_text"),
        "{err}"
    );

    // A unit with no UCUM spelling refuses as a UnitsML error.
    let err = assert_status(&["parse", "rem", "--format", "ucum"], 1);
    assert!(err.contains("No UCUM code"), "{err}");
}

#[test]
fn parse_passes_inline_extras_to_the_renderers() {
    assert_eq!(
        assert_success(&["parse", "unitsml(m, value: 10.5)", "--format", "unicode"]),
        "10.5 m\n"
    );
    assert_eq!(
        assert_success(&[
            "parse",
            "unitsml(m/s^2, value: 9.80665)",
            "--format",
            "asciimath"
        ]),
        "9.80665 m/s^-2\n"
    );
    let xml = assert_success(&[
        "parse",
        "unitsml(kg, name: custom kilogram)",
        "--format",
        "xml",
    ]);
    assert!(
        xml.contains("<UnitName xml:lang=\"en\">custom kilogram</UnitName>"),
        "{xml}"
    );
    let payload = parsed_json(&[
        "parse",
        "unitsml(m, value: 10.5)",
        "--format",
        "html",
        "--json",
    ]);
    assert_eq!(payload["expression"], json!("m"));
    assert_eq!(payload["format"], json!("html"));
    assert_eq!(payload["render"], json!("10.5&#xa0;m"));
}

#[test]
fn parse_usage_and_syntax_errors() {
    let err = assert_status(&["parse"], 2);
    assert_eq!(err, "unitsml: missing argument: EXPRESSION\n");

    let err = assert_status(&["parse", "m/"], 1);
    assert!(
        err.starts_with("unitsml: failed to parse \"m/\": syntax error"),
        "{err}"
    );
    let err = assert_status(&["parse", "unitsml(m/)"], 1);
    assert!(err.starts_with("unitsml: failed to parse \"m/\""), "{err}");

    let err = assert_status(&["parse", "m/s", "--bogus"], 2);
    assert_eq!(err, "unitsml: invalid option: --bogus\n");
    let err = assert_status(&["parse", "m/s", "--json=1"], 2);
    assert_eq!(err, "unitsml: needless argument: --json=1\n");
}

#[test]
fn convert_prints_exact_decimal_and_json() {
    assert_eq!(
        assert_success(&["convert", "100", "km/h", "--to", "m/s"]),
        "250/9 m/s\n"
    );
    assert_eq!(
        assert_success(&["convert", "100", "km/h", "--to", "m/s", "--decimal"]),
        "27.77777777777778 m/s\n"
    );
    // Options and positionals interleave; the wrapper and extras are stripped.
    assert_eq!(
        assert_success(&["convert", "--to", "unitsml(m/s)", "100", "unitsml(km/h)"]),
        "250/9 m/s\n"
    );
    assert_eq!(
        assert_success(&["convert", "3/2", "m", "--to", "cm"]),
        "150 cm\n"
    );
    assert_eq!(
        assert_success(&["convert", "1.5", "km", "--to", "m"]),
        "1500 m\n"
    );

    assert_eq!(
        assert_success(&["convert", "100", "km/h", "--to", "m/s", "--json"]),
        "{\"value\":\"250/9\",\"decimal\":\"27.77777777777778\",\"unit\":\"m/s\"}\n"
    );
    let payload = parsed_json(&["convert", "20", "degC", "--to", "K", "--json"]);
    assert_eq!(
        payload,
        json!({"value": "5863/20", "decimal": "293.15", "unit": "K"})
    );
}

#[test]
fn convert_applies_named_equivalences() {
    assert_eq!(
        assert_success(&[
            "convert",
            "500",
            "nm",
            "--to",
            "THz",
            "--equivalence",
            "spectral"
        ]),
        "149896229/250000 THz\n"
    );
    assert_eq!(
        assert_success(&[
            "convert",
            "1",
            "kg",
            "--to",
            "J",
            "--equivalence",
            "mass_energy"
        ]),
        "89875517873681764 J\n"
    );
    assert_eq!(
        assert_success(&[
            "convert",
            "1",
            "K",
            "--to",
            "J",
            "--equivalence",
            "temperature_energy"
        ]),
        "1380649/100000000000000000000000000000 J\n"
    );
    // A matching dimension ignores the equivalence and converts plainly.
    assert_eq!(
        assert_success(&[
            "convert",
            "1",
            "m",
            "--to",
            "cm",
            "--equivalence",
            "spectral"
        ]),
        "100 cm\n"
    );

    let err = assert_status(
        &[
            "convert",
            "1",
            "m",
            "--to",
            "s",
            "--equivalence",
            "spectral",
        ],
        1,
    );
    assert!(
        err.starts_with("unitsml: equivalence cannot classify"),
        "{err}"
    );

    let err = assert_status(
        &[
            "convert",
            "1",
            "kg",
            "--to",
            "s",
            "--equivalence",
            "mass_energy",
        ],
        1,
    );
    assert!(err.starts_with("unitsml:"), "{err}");
}

#[test]
fn convert_handles_logarithmic_level_units() {
    assert_eq!(
        assert_success(&["convert", "30", "dBm", "--to", "W"]),
        "1 W\n"
    );
    assert_eq!(
        assert_success(&["convert", "0", "dBm", "--to", "mW"]),
        "1 mW\n"
    );
    assert_eq!(
        assert_success(&["convert", "1", "W", "--to", "dBm"]),
        "30 dBm\n"
    );
    assert_eq!(
        assert_success(&["convert", "1000", "mW", "--to", "dBm"]),
        "30 dBm\n"
    );
    assert_eq!(
        assert_success(&["convert", "0", "dBm", "--to", "W", "--decimal"]),
        "0.001 W\n"
    );
    let payload = parsed_json(&["convert", "30", "dBm", "--to", "W", "--json"]);
    assert_eq!(payload, json!({"value": "1", "decimal": "1", "unit": "W"}));

    // 10^(3/10) is not an exact rational.
    let err = assert_status(&["convert", "3", "dBm", "--to", "W"], 1);
    assert_eq!(err, "unitsml: inexact power\n");
}

#[test]
fn convert_applies_a_definition_file() {
    let path = temp_file("degf.xml", DEG_F_XML);
    let file = path.to_str().expect("UTF-8 path");
    assert_eq!(
        assert_success(&[
            "convert",
            "20",
            "degC",
            "--to",
            "degF",
            "--definitions",
            file
        ]),
        "68 degF\n"
    );
    assert_eq!(
        assert_success(&[
            "convert",
            "68",
            "degF",
            "--to",
            "degC",
            "--definitions",
            file
        ]),
        "20 degC\n"
    );
    let payload = parsed_json(&[
        "convert",
        "20",
        "degC",
        "--to",
        "degF",
        "--definitions",
        file,
        "--json",
    ]);
    assert_eq!(
        payload,
        json!({"value": "68", "decimal": "68", "unit": "degF"})
    );
    let _ = fs::remove_file(&path);

    for (name, xml, needle) in [
        ("empty", EMPTY_UNIT_XML, "--definitions needs a Unit xml:id"),
        (
            "special",
            SPECIAL_UNIT_XML,
            "--definitions needs a Unit xml:id",
        ),
    ] {
        let path = temp_file(&format!("{name}.xml"), xml);
        let file = path.to_str().expect("UTF-8 path");
        let err = assert_status(
            &[
                "convert",
                "20",
                "degC",
                "--to",
                "degF",
                "--definitions",
                file,
            ],
            2,
        );
        assert!(err.contains(needle), "{name}: {err}");
        let _ = fs::remove_file(&path);
    }

    let missing =
        std::env::temp_dir().join(format!("unitsml-cli-{}-missing.xml", std::process::id()));
    let err = assert_status(
        &[
            "convert",
            "20",
            "degC",
            "--to",
            "degF",
            "--definitions",
            missing.to_str().expect("UTF-8 path"),
        ],
        2,
    );
    assert!(err.contains("--definitions cannot read"), "{err}");
}

#[test]
fn convert_errors_distinguish_unitsml_from_usage() {
    let err = assert_status(&["convert", "1", "m", "--to", "s"], 1);
    assert_eq!(err, "unitsml: dimension mismatch\n");

    assert_eq!(
        assert_status(&["convert", "1", "m"], 2),
        "unitsml: missing argument: --to\n"
    );
    assert_eq!(
        assert_status(&["convert", "1"], 2),
        "unitsml: missing argument: VALUE UNIT\n"
    );
    assert_eq!(
        assert_status(&["convert", "1", "m", "--to"], 2),
        "unitsml: missing argument: --to\n"
    );
    assert_eq!(
        assert_status(&["convert", "abc", "m", "--to", "cm"], 2),
        "unitsml: invalid argument: value \"abc\"\n"
    );
    assert_eq!(
        assert_status(&["convert", "1/0", "m", "--to", "cm"], 2),
        "unitsml: invalid argument: value \"1/0\"\n"
    );
    assert_eq!(
        assert_status(
            &["convert", "1", "m", "--to", "s", "--equivalence", "thermal"],
            2
        ),
        "unitsml: invalid argument: --equivalence thermal\n"
    );
    assert_eq!(
        assert_status(&["convert", "1", "m", "--to", "s", "--bogus"], 2),
        "unitsml: invalid option: --bogus\n"
    );
    assert_eq!(
        assert_status(&["convert", "1", "m", "--to", "s", "--json=1"], 2),
        "unitsml: needless argument: --json=1\n"
    );

    let err = assert_status(&["convert", "1", "m/", "--to", "cm"], 1);
    assert!(err.starts_with("unitsml: failed to parse \"m/\""), "{err}");
}

#[test]
fn lookup_finds_units_by_symbol_id_and_name() {
    let symbol = assert_success(&["lookup", "degK"]);
    assert_eq!(
        symbol,
        concat!(
            "unit:      kelvin\n",
            "names:     kelvin\n",
            "symbols:   K, degK\n",
            "ids:       nist:NISTu5, unitsml:u:kelvin, ucum:K, iec-62720:0112/2///62720#UAA185\n",
            "kind:      ITS-90 temperature (K)\n",
            "scale:     continuous_ratio\n",
            "system:    si-base\n",
            "root:      true\n",
        )
    );
    // Names match case-insensitively; a current unit wins over historic ones
    // carrying the same symbol.
    assert_eq!(assert_success(&["lookup", "Kelvin"]), symbol);
    assert_eq!(assert_success(&["lookup", "NISTu5"]), symbol);
    let metre = assert_success(&["lookup", "m"]);
    assert!(metre.starts_with("unit:      meter\n"), "{metre}");
    assert!(metre.contains("symbols:   m\n"), "{metre}");

    let payload = parsed_json(&["lookup", "kelvin", "--json"]);
    assert_eq!(
        payload,
        json!({
            "collection": "units",
            "short": "kelvin",
            "names": ["kelvin"],
            "ids": [
                "nist:NISTu5",
                "unitsml:u:kelvin",
                "ucum:K",
                "iec-62720:0112/2///62720#UAA185",
            ],
            "symbols": ["K", "degK"],
            "quantity_kind": "ITS-90 temperature (K)",
            "scale": "continuous_ratio",
            "system": "si-base",
            "root": true,
        })
    );
}

#[test]
fn lookup_finds_prefixes_quantities_and_dimensions() {
    for query in ["k", "kilo", "NISTp10_3"] {
        let prefix = assert_success(&["lookup", query, "--prefixes"]);
        assert_eq!(
            prefix,
            concat!(
                "prefix:    kilo\n",
                "symbols:   k\n",
                "value:     10^3\n",
                "ids:       nist:NISTp10_3, unitsml:p:kilo, ucum:k\n",
            ),
            "{query}"
        );
    }
    assert_eq!(
        parsed_json(&["lookup", "kilo", "--prefixes", "--json"]),
        json!({
            "collection": "prefixes",
            "short": "kilo",
            "names": ["kilo"],
            "ids": ["nist:NISTp10_3", "unitsml:p:kilo", "ucum:k"],
        })
    );

    for query in ["work", "NISTq18"] {
        let quantity = assert_success(&["lookup", query, "--quantities"]);
        assert_eq!(
            quantity,
            concat!(
                "quantity:  work\n",
                "names:     work\n",
                "ids:       nist:NISTq18, unitsml:q:work\n",
                "dimension: NISTd15\n",
            ),
            "{query}"
        );
    }
    assert_eq!(
        parsed_json(&["lookup", "work", "--quantities", "--json"]),
        json!({
            "collection": "quantities",
            "short": "work",
            "names": ["work"],
            "ids": ["nist:NISTq18", "unitsml:q:work"],
        })
    );

    let dimension = assert_success(&["lookup", "NISTd15", "--dimensions"]);
    assert!(dimension.starts_with("dimension: NISTd15\n"), "{dimension}");
    assert!(dimension.contains("short:     -"), "{dimension}");
    assert_eq!(
        parsed_json(&["lookup", "NISTd15", "--dimensions", "--json"]),
        json!({
            "collection": "dimensions",
            "short": null,
            "names": [],
            "ids": [],
        })
    );

    // The last collection flag wins, as in the reference CLIs.
    assert!(
        assert_success(&["lookup", "--prefixes", "--dimensions", "NISTd15"])
            .starts_with("dimension: NISTd15\n")
    );
    assert!(
        assert_success(&["lookup", "--dimensions", "--prefixes", "k"])
            .starts_with("prefix:    kilo\n")
    );
}

#[test]
fn lookup_misses_and_usage_errors() {
    assert_eq!(
        assert_status(&["lookup", "nope"], 1),
        "unitsml: no units record matches \"nope\"\n"
    );
    assert_eq!(
        assert_status(&["lookup", "nope", "--prefixes"], 1),
        "unitsml: no prefixes record matches \"nope\"\n"
    );
    assert_eq!(
        assert_status(&["lookup", "nope", "--quantities"], 1),
        "unitsml: no quantities record matches \"nope\"\n"
    );
    assert_eq!(
        assert_status(&["lookup", "nope", "--dimensions"], 1),
        "unitsml: no dimensions record matches \"nope\"\n"
    );
    assert_eq!(
        assert_status(&["lookup"], 2),
        "unitsml: missing argument: QUERY\n"
    );
    assert_eq!(
        assert_status(&["lookup", "degK", "--bogus"], 2),
        "unitsml: invalid option: --bogus\n"
    );
}
