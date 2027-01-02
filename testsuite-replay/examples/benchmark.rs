//! Reproducible unitsml-rs benchmark: cold start, parse, identify/resolve,
//! conversion (canonical, equivalence, logarithmic), quantity algebra, UCUM,
//! and conversion-definition throughput, plus memory.
//!
//!   cargo run --release --locked --manifest-path testsuite-replay/Cargo.toml \
//!     --example benchmark -- [rounds [cold-samples]] [--quick]
//!
//! One round is one pass over the 10-expression input corpora, so the default
//! 1000 rounds is 10_000 operations per throughput row (8_000 on the 8-pair
//! logarithmic row). Each row warms up for one round before it is timed.
//! Cold start is the median of 5 fresh processes. Every run prints the
//! versions and hardware it measured with; the numbers quoted in README.md
//! come from this script (nightly, informational — never a gate).
//!
//! The benchmark lives in the unpublished testsuite-replay package because
//! the AsciiUnits parser is a dev-dependency there and stays out of the
//! published crate's dependency graph.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::Instant;

use asciiunits::{Parser, ARTIFACT_SHA256};
use serde_json::Value;
use unitsml_rs::definition::DocumentUnits;
use unitsml_rs::{
    from_ucum, rational, render_model, split_input, terms_from_asciiunits, to_ucum,
    unitsdb_data_version, Definition, Definitions, Error, Quantity, Rational, Register,
    RenderExtras, RenderFormat, RenderOptions, Unit, UnitTerm, VERSION,
};

const PARSE_CORPUS: [&str; 10] = [
    "m",
    "kg*m/s^2",
    "degC",
    "mol/(m^2*s)",
    "km/h",
    "nm",
    "THz",
    "J",
    "K",
    "degK",
];

const CONVERSIONS: [(&str, &str); 10] = [
    ("km/h", "m/s"),
    ("nm", "m"),
    ("THz", "Hz"),
    ("J", "N*m"),
    ("kg", "g"),
    ("K", "degC"),
    ("degC", "K"),
    ("m/s", "km/h"),
    ("cm^-1", "m^-1"),
    ("GHz", "Hz"),
];

const EQUIVALENCES: [(&str, &str, &str); 10] = [
    ("nm", "THz", "spectral"),
    ("nm", "J", "spectral"),
    ("cm^-1", "GHz", "spectral"),
    ("THz", "J", "spectral"),
    ("kg", "J", "mass_energy"),
    ("J", "kg", "mass_energy"),
    ("K", "J", "temperature_energy"),
    ("degC", "J", "temperature_energy"),
    ("J", "K", "temperature_energy"),
    ("m", "m", "spectral"),
];

const LOGARITHMIC: [(&str, &str, &str); 8] = [
    ("30", "dBm", "W"),
    ("1", "W", "dBm"),
    ("1000", "mW", "dBm"),
    ("30", "dBm", "mW"),
    ("10", "dB", "m/m"),
    ("10", "m/m", "dB"),
    ("10", "dB", "bel_B"),
    ("1", "bel_B", "m/m"),
];

type PairSpec = (&'static str, &'static str, &'static str, &'static str);

const ADD_PAIRS: [PairSpec; 10] = [
    ("1", "km", "500", "m"),
    ("1", "m", "25", "cm"),
    ("1", "kg", "500", "g"),
    ("1", "h", "30", "s"),
    ("1", "J", "1", "N*m"),
    ("10", "W", "5", "J/s"),
    ("2", "mol", "1", "mol"),
    ("1", "L", "100", "mL"),
    ("5", "kHz", "500", "Hz"),
    ("1", "m/s", "1", "km/h"),
];

const MULTIPLY_PAIRS: [PairSpec; 10] = [
    ("10", "V", "5", "A"),
    ("2", "m", "3", "m"),
    ("5", "N", "2", "m"),
    ("10", "kg", "2", "m/s^2"),
    ("60", "W", "1", "s"),
    ("2", "A", "3", "s"),
    ("5", "m/s", "2", "s"),
    ("1", "kPa", "2", "m^2"),
    ("3", "V", "4", "s"),
    ("2", "kg", "3", "m/s"),
];

const DIVIDE_PAIRS: [PairSpec; 10] = [
    ("10", "V", "5", "A"),
    ("100", "m", "10", "s"),
    ("1", "J", "2", "s"),
    ("10", "km", "2", "h"),
    ("6", "mol", "2", "m^3"),
    ("20", "N", "4", "m^2"),
    ("1", "kW", "500", "W"),
    ("9", "m^2", "3", "m"),
    ("1", "C", "1", "s"),
    ("100", "g", "10", "cm^3"),
];

const COMPARE_PAIRS: [PairSpec; 10] = [
    ("1", "km", "1000", "m"),
    ("20", "degC", "293.15", "K"),
    ("1", "J", "1", "N*m"),
    ("1", "kg", "1000", "g"),
    ("1", "h", "3600", "s"),
    ("1", "L", "0.001", "m^3"),
    ("100", "Hz", "1", "kHz"),
    ("1", "bar", "100000", "Pa"),
    ("1", "eV", "1", "J"),
    ("0", "degC", "273.15", "K"),
];

const RATIO_PAIRS: [PairSpec; 10] = [
    ("1", "km", "1", "m"),
    ("1", "m", "1", "cm"),
    ("1", "kg", "1", "g"),
    ("1", "h", "1", "s"),
    ("1", "J", "1", "N*m"),
    ("1", "kHz", "1", "Hz"),
    ("1", "L", "1", "m^3"),
    ("1", "bar", "1", "Pa"),
    ("1", "km/h", "1", "m/s"),
    ("1", "kW", "1", "W"),
];

const UCUM_TO: [&str; 10] = [
    "kg*m/s^2",
    "km/h",
    "MHz",
    "um",
    "degC",
    "degK",
    "m^2",
    "N",
    "mol/(m^2*s)",
    "J",
];

const UCUM_FROM: [&str; 10] = [
    "kg.m.s-2", "km.h-1", "MHz", "Cel", "[degF]", "m2", "um", "min", "K", "N",
];

// Each definition agrees with the canonical data of the unit it defines, so
// the register accepts it, and its `initialUnit` resolves in the register.
const DEFINITIONS: [(&str, &str); 10] = [
    (
        "degC",
        "<Float64ConversionFrom xml:id=\"degC_from_K\" initialUnit=\"#NISTu5\" \
         initialAddend=\"-273.15\" exact=\"true\"/>",
    ),
    (
        "degF",
        "<Float64ConversionFrom xml:id=\"degF_from_K\" initialUnit=\"#NISTu5\" \
         initialAddend=\"-273.15\" multiplicand=\"9\" divisor=\"5\" \
         finalAddend=\"32\" exact=\"true\"/>",
    ),
    (
        "K",
        "<Float64ConversionFrom xml:id=\"K_from_degC\" initialUnit=\"#NISTu23\" \
         finalAddend=\"273.15\" exact=\"true\"/>",
    ),
    (
        "h",
        "<Float64ConversionFrom xml:id=\"h_from_s\" initialUnit=\"#NISTu3\" \
         divisor=\"3600\" exact=\"true\"/>",
    ),
    (
        "min",
        "<Float64ConversionFrom xml:id=\"min_from_s\" initialUnit=\"#NISTu3\" \
         divisor=\"60\" exact=\"true\"/>",
    ),
    (
        "ft",
        "<Float64ConversionFrom xml:id=\"ft_from_m\" initialUnit=\"#NISTu1\" \
         divisor=\"0.3048\" exact=\"true\"/>",
    ),
    (
        "in",
        "<Float64ConversionFrom xml:id=\"in_from_m\" initialUnit=\"#NISTu1\" \
         divisor=\"0.0254\" exact=\"true\"/>",
    ),
    (
        "lb",
        "<Float64ConversionFrom xml:id=\"lb_from_kg\" initialUnit=\"#NISTu2\" \
         divisor=\"0.45359237\" exact=\"true\"/>",
    ),
    (
        "bar",
        "<Float64ConversionFrom xml:id=\"bar_from_Pa\" initialUnit=\"#NISTu12\" \
         divisor=\"100000\" exact=\"true\"/>",
    ),
    (
        "t",
        "<Float64ConversionFrom xml:id=\"t_from_kg\" initialUnit=\"#NISTu2\" \
         divisor=\"1000\" exact=\"true\"/>",
    ),
];

const DEFINITION_INPUTS: [&str; 10] = [
    "20", "212", "300", "7200", "120", "3", "5", "2", "250000", "4",
];

struct CountingAllocator;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, AtomicOrdering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, AtomicOrdering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, AtomicOrdering::Relaxed);
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn n(text: &str) -> Rational {
    rational(text).unwrap_or_else(|error| panic!("not an exact number {text:?}: {error}"))
}

fn ok<T>(label: &str, result: Result<T, Error>) -> T {
    result.unwrap_or_else(|error| panic!("{label}: {error}"))
}

fn ascii_ok<T>(label: &str, result: Result<T, asciiunits::Error>) -> T {
    result.unwrap_or_else(|error| panic!("{label}: {error}"))
}

fn terms(parser: &Parser, expression: &str) -> Vec<UnitTerm> {
    let model = parser
        .parse(expression)
        .unwrap_or_else(|error| panic!("parse {expression:?}: {error}"));
    terms_from_asciiunits(&model).unwrap_or_else(|error| panic!("adapt {expression:?}: {error}"))
}

fn resolve(db: &Register, parser: &Parser, expression: &str) -> Unit {
    db.resolve(&terms(parser, expression))
        .unwrap_or_else(|error| panic!("resolve {expression:?}: {error}"))
}

fn quantity(db: &Register, parser: &Parser, value: &str, expression: &str) -> Quantity {
    Quantity::new(n(value), resolve(db, parser, expression))
}

fn quantity_pairs(db: &Register, parser: &Parser, table: &[PairSpec]) -> Vec<(Quantity, Quantity)> {
    table
        .iter()
        .map(|(left_value, left_unit, right_value, right_unit)| {
            (
                quantity(db, parser, left_value, left_unit),
                quantity(db, parser, right_value, right_unit),
            )
        })
        .collect()
}

fn rss_mb() -> f64 {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                if let Some(kb) = rest
                    .split_whitespace()
                    .next()
                    .and_then(|value| value.parse::<f64>().ok())
                {
                    return kb / 1024.0;
                }
            }
        }
    }
    let pid = std::process::id().to_string();
    if let Ok(output) = Command::new("ps").args(["-o", "rss=", "-p", &pid]).output() {
        if let Ok(text) = String::from_utf8(output.stdout) {
            if let Ok(kb) = text.trim().parse::<f64>() {
                return kb / 1024.0;
            }
        }
    }
    f64::NAN
}

fn peak_rss_mb() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let kb = rest.split_whitespace().next()?.parse::<f64>().ok()?;
            return Some(kb / 1024.0);
        }
    }
    None
}

fn cpu_model() -> String {
    if cfg!(target_os = "macos") {
        if let Ok(output) = Command::new("sysctl")
            .args(["-n", "machdep.cpu.brand_string"])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if !text.is_empty() {
                return text;
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string("/proc/cpuinfo") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("model name") {
                if let Some((_, value)) = rest.split_once(':') {
                    let value = value.trim();
                    if !value.is_empty() {
                        return value.to_owned();
                    }
                }
            }
        }
    }
    "unknown cpu".to_owned()
}

fn rustc_version() -> String {
    Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "rustc unknown".to_owned())
}

fn load_register() -> Unit {
    let db = Register::default();
    let terms = [
        UnitTerm {
            unit: "g".to_owned(),
            prefix: Some("k".to_owned()),
            power: n("1"),
        },
        UnitTerm::new("m"),
        UnitTerm {
            power: n("-2"),
            ..UnitTerm::new("s")
        },
    ];
    db.resolve(&terms).expect("resolve kg*m/s^2")
}

fn run_probe(mode: &str) {
    match mode {
        "noop" => {}
        "load" => {
            black_box(load_register());
        }
        "parser" => {
            black_box(Parser::new().expect("AsciiUnits artifact"));
        }
        "parse" => {
            let parser = Parser::new().expect("AsciiUnits artifact");
            black_box(parser.parse("kg*m/s^2").expect("parse kg*m/s^2"));
        }
        "rss-load" => {
            black_box(load_register());
            println!("{:.1}", rss_mb());
        }
        "rss-parse" => {
            black_box(load_register());
            let parser = Parser::new().expect("AsciiUnits artifact");
            black_box(parser.parse("kg*m/s^2").expect("parse kg*m/s^2"));
            println!("{:.1}", rss_mb());
        }
        other => {
            eprintln!("unknown probe {other:?}");
            std::process::exit(2);
        }
    }
}

fn cold_start(mode: &str, samples: usize) -> f64 {
    let executable = std::env::current_exe().expect("current executable");
    let mut timings: Vec<f64> = (0..samples)
        .map(|_| {
            let started = Instant::now();
            let status = Command::new(&executable)
                .args(["--probe", mode])
                .stdout(Stdio::null())
                .status()
                .expect("spawn cold start probe");
            let elapsed = started.elapsed().as_secs_f64();
            assert!(status.success(), "cold start probe {mode:?} failed");
            elapsed
        })
        .collect();
    timings.sort_by(f64::total_cmp);
    timings[timings.len() / 2]
}

fn probe_rss(mode: &str) -> f64 {
    let executable = std::env::current_exe().expect("current executable");
    let output = Command::new(&executable)
        .args(["--probe", mode])
        .output()
        .expect("spawn RSS probe");
    assert!(output.status.success(), "RSS probe {mode:?} failed");
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .unwrap_or(f64::NAN)
}

fn throughput(label: &str, operations_per_round: usize, rounds: usize, work: impl Fn()) {
    // One warm-up round keeps the first measured round from absorbing lazy
    // initialization, so every row describes the warm path.
    work();
    let allocations_before = ALLOCATIONS.load(AtomicOrdering::Relaxed);
    let started = Instant::now();
    for _ in 0..rounds {
        work();
    }
    let elapsed = started.elapsed().as_secs_f64();
    let allocations = ALLOCATIONS.load(AtomicOrdering::Relaxed) - allocations_before;
    let operations = operations_per_round * rounds;
    let per_second = operations as f64 / elapsed;
    let micros = elapsed / operations as f64 * 1_000_000.0;
    let allocs_per_op = allocations as f64 / operations as f64;
    let rss = rss_mb();
    println!(
        "{label:<26} {operations:>6} ops {elapsed:>7.3} s {per_second:>9.0} ops/s \
         {micros:>8.1} us/op {allocs_per_op:>8.0} allocs/op {rss:>8.1} MB"
    );
}

fn usage() -> &'static str {
    "usage: cargo run --release --locked --manifest-path testsuite-replay/Cargo.toml \
     --example benchmark -- [rounds [cold-samples]] [--quick]"
}

struct Options {
    rounds: usize,
    cold_samples: usize,
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let quick = args.iter().any(|arg| arg == "--quick");
    if let Some(flag) = args
        .iter()
        .find(|arg| arg.starts_with("--") && *arg != "--quick")
    {
        return Err(format!("unknown flag {flag}\n{}", usage()));
    }
    let positional: Vec<&String> = args.iter().filter(|arg| !arg.starts_with("--")).collect();
    if positional.len() > 2 {
        return Err(usage().to_owned());
    }
    let rounds = match positional.first() {
        Some(text) => text
            .parse::<usize>()
            .map_err(|_| format!("invalid rounds {text:?}\n{}", usage()))?,
        None if quick => 10,
        None => 1000,
    };
    let cold_samples = match positional.get(1) {
        Some(text) => text
            .parse::<usize>()
            .map_err(|_| format!("invalid cold samples {text:?}\n{}", usage()))?,
        None if quick => 2,
        None => 5,
    };
    if rounds == 0 || cold_samples == 0 {
        return Err(format!(
            "rounds and cold samples must be positive\n{}",
            usage()
        ));
    }
    Ok(Options {
        rounds,
        cold_samples,
    })
}

fn run_benchmark(options: &Options) {
    let unitsdb = unitsdb_data_version().unwrap_or("unknown");
    let rustc = rustc_version();
    println!(
        "unitsml-rs {VERSION}, unitsdb data {unitsdb}, asciiunits artifact {}, \
         {rustc}, {} rounds",
        &ARTIFACT_SHA256[..12],
        options.rounds
    );
    println!(
        "hardware: {} x {} cores",
        cpu_model(),
        std::thread::available_parallelism()
            .map(|cores| cores.get())
            .unwrap_or(1)
    );
    println!();

    let process_start = cold_start("noop", options.cold_samples);
    let register_load = cold_start("load", options.cold_samples);
    let parser_load = cold_start("parser", options.cold_samples);
    let first_parse = cold_start("parse", options.cold_samples);
    let rss_load = probe_rss("rss-load");
    let rss_parse = probe_rss("rss-parse");
    println!(
        "cold start: process start {process_start:.3} s, unitsdb load (first resolve) \
         {register_load:.3} s, parser load (artifact) {parser_load:.3} s, \
         parser load + first parse {first_parse:.3} s, RSS after unitsdb load \
         {rss_load:.1} MB, RSS after parser load + first parse {rss_parse:.1} MB"
    );
    println!();

    let parser = Parser::new().expect("AsciiUnits artifact");
    let db = Register::default();

    let parse_models: Vec<Value> = PARSE_CORPUS
        .iter()
        .map(|text| {
            parser
                .parse(text)
                .unwrap_or_else(|error| panic!("parse {text:?}: {error}"))
        })
        .collect();
    let parsed_terms: Vec<Vec<UnitTerm>> = parse_models
        .iter()
        .map(|model| {
            terms_from_asciiunits(model).unwrap_or_else(|error| panic!("adapt model: {error}"))
        })
        .collect();
    for item in &parsed_terms {
        let _ = ok("identify", db.identify(item));
        let _ = ok("resolve", db.resolve(item));
    }

    let conversions: Vec<(Quantity, Unit)> = CONVERSIONS
        .iter()
        .map(|(from, to)| {
            let source = quantity(&db, &parser, "42", from);
            let target = resolve(&db, &parser, to);
            let _ = ok("convert (canonical)", source.convert(&target));
            (source, target)
        })
        .collect();

    let equivalents: Vec<(Quantity, Unit, &str)> = EQUIVALENCES
        .iter()
        .map(|(from, to, equivalence)| {
            let source = quantity(&db, &parser, "42", from);
            let target = resolve(&db, &parser, to);
            let _ = ok(
                "convert (equivalence)",
                source.convert_with_equivalence(&target, equivalence),
            );
            (source, target, *equivalence)
        })
        .collect();

    let levels: Vec<(Quantity, Unit)> = LOGARITHMIC
        .iter()
        .map(|(value, from, to)| {
            let source = quantity(&db, &parser, value, from);
            let target = resolve(&db, &parser, to);
            let _ = ok("convert (logarithmic)", source.convert(&target));
            (source, target)
        })
        .collect();

    let additions = quantity_pairs(&db, &parser, &ADD_PAIRS);
    for (left, right) in &additions {
        let _ = ok("add", left.add(right));
    }
    let multiplications = quantity_pairs(&db, &parser, &MULTIPLY_PAIRS);
    for (left, right) in &multiplications {
        let _ = ok("multiply", left.multiply(right));
    }
    let divisions = quantity_pairs(&db, &parser, &DIVIDE_PAIRS);
    for (left, right) in &divisions {
        let _ = ok("divide", left.divide(right));
    }
    let comparisons = quantity_pairs(&db, &parser, &COMPARE_PAIRS);
    for (left, right) in &comparisons {
        let _ = ok("compare", left.compare(right));
    }
    let ratios = quantity_pairs(&db, &parser, &RATIO_PAIRS);
    for (left, right) in &ratios {
        let _ = ok("ratio", left.ratio(right));
    }

    let ucum_terms: Vec<Vec<UnitTerm>> = UCUM_TO.iter().map(|text| terms(&parser, text)).collect();
    for item in &ucum_terms {
        let _ = ok("to_ucum", to_ucum(item));
    }
    for code in UCUM_FROM {
        let _ = ok("from_ucum", from_ucum(code));
    }

    let definitions: Vec<Definition> = DEFINITIONS
        .iter()
        .map(|(key, xml)| {
            Definition::from_xml(xml, DocumentUnits::new())
                .unwrap_or_else(|error| panic!("definition {key}: {error}"))
        })
        .collect();
    let definition_inputs: Vec<(&Definition, Rational)> = definitions
        .iter()
        .zip(DEFINITION_INPUTS)
        .map(|(definition, input)| {
            let input = n(input);
            let _ = ok("definition forward", definition.forward(&input));
            let _ = ok("definition inverse", definition.inverse(&input));
            (definition, input)
        })
        .collect();

    let mut definition_map = Definitions::new();
    for (key, xml) in DEFINITIONS {
        let definition = Definition::from_xml(xml, DocumentUnits::new())
            .unwrap_or_else(|error| panic!("definition {key}: {error}"));
        let _ = definition_map.insert(key, definition);
    }
    let mut defined_db = Register::default();
    defined_db.set_definitions(definition_map);
    let defined_terms: Vec<Vec<UnitTerm>> = DEFINITIONS
        .iter()
        .map(|(key, _)| vec![UnitTerm::new(*key)])
        .collect();
    for item in &defined_terms {
        let _ = ok("resolve (definitions)", defined_db.resolve(item));
    }

    throughput("parse", PARSE_CORPUS.len(), options.rounds, || {
        for text in PARSE_CORPUS {
            black_box(ascii_ok("parse", parser.parse(text)));
        }
    });
    throughput(
        "terms_from_asciiunits",
        parse_models.len(),
        options.rounds,
        || {
            for model in &parse_models {
                black_box(ok("terms_from_asciiunits", terms_from_asciiunits(model)));
            }
        },
    );
    throughput("identify", parsed_terms.len(), options.rounds, || {
        for item in &parsed_terms {
            black_box(ok("identify", db.identify(item)));
        }
    });
    throughput("resolve", parsed_terms.len(), options.rounds, || {
        for item in &parsed_terms {
            black_box(ok("resolve", db.resolve(item)));
        }
    });
    throughput(
        "convert (canonical)",
        conversions.len(),
        options.rounds,
        || {
            for (source, target) in &conversions {
                black_box(ok("convert (canonical)", source.convert(target)));
            }
        },
    );
    throughput(
        "convert (equivalence)",
        equivalents.len(),
        options.rounds,
        || {
            for (source, target, equivalence) in &equivalents {
                black_box(ok(
                    "convert (equivalence)",
                    source.convert_with_equivalence(target, equivalence),
                ));
            }
        },
    );
    throughput(
        "convert (logarithmic)",
        levels.len(),
        options.rounds,
        || {
            for (source, target) in &levels {
                black_box(ok("convert (logarithmic)", source.convert(target)));
            }
        },
    );
    throughput("add", additions.len(), options.rounds, || {
        for (left, right) in &additions {
            black_box(ok("add", left.add(right)));
        }
    });
    throughput("multiply", multiplications.len(), options.rounds, || {
        for (left, right) in &multiplications {
            black_box(ok("multiply", left.multiply(right)));
        }
    });
    throughput("divide", divisions.len(), options.rounds, || {
        for (left, right) in &divisions {
            black_box(ok("divide", left.divide(right)));
        }
    });
    throughput("compare", comparisons.len(), options.rounds, || {
        for (left, right) in &comparisons {
            black_box(ok("compare", left.compare(right)));
        }
    });
    throughput("ratio", ratios.len(), options.rounds, || {
        for (left, right) in &ratios {
            black_box(ok("ratio", left.ratio(right)));
        }
    });
    throughput("to_ucum", ucum_terms.len(), options.rounds, || {
        for item in &ucum_terms {
            black_box(ok("to_ucum", to_ucum(item)));
        }
    });
    throughput("from_ucum", UCUM_FROM.len(), options.rounds, || {
        for code in UCUM_FROM {
            black_box(ok("from_ucum", from_ucum(code)));
        }
    });
    let render_inputs: Vec<(String, RenderExtras)> = PARSE_CORPUS
        .iter()
        .map(|text| split_input(text))
        .collect();
    let render_formats = [
        ("render latex", RenderFormat::Latex),
        ("render asciimath", RenderFormat::AsciiMath),
        ("render html", RenderFormat::Html),
        ("render unicode", RenderFormat::Unicode),
        ("render mathml", RenderFormat::Mathml),
        ("render xml", RenderFormat::Xml),
    ];
    for (label, format) in render_formats {
        let do_render = &render_model;
        let render_inputs = &render_inputs;
        let parse_models = &parse_models;
        throughput(label, parse_models.len(), options.rounds, || {
            for (model, (text, extras)) in parse_models.iter().zip(render_inputs) {
                black_box(
                    do_render(model, text, extras, &RenderOptions::default(), format)
                        .unwrap_or_else(|error| panic!("{label}: {error}")),
                );
            }
        });
    }
    throughput(
        "definition parse",
        DEFINITIONS.len(),
        options.rounds,
        || {
            for (_, xml) in DEFINITIONS {
                black_box(ok(
                    "definition parse",
                    Definition::from_xml(xml, DocumentUnits::new()),
                ));
            }
        },
    );
    throughput(
        "definition forward",
        definition_inputs.len(),
        options.rounds,
        || {
            for (definition, input) in &definition_inputs {
                black_box(ok("definition forward", definition.forward(input)));
            }
        },
    );
    throughput(
        "definition inverse",
        definition_inputs.len(),
        options.rounds,
        || {
            for (definition, input) in &definition_inputs {
                black_box(ok("definition inverse", definition.inverse(input)));
            }
        },
    );
    throughput(
        "resolve (definitions)",
        defined_terms.len(),
        options.rounds,
        || {
            for item in &defined_terms {
                black_box(ok("resolve (definitions)", defined_db.resolve(item)));
            }
        },
    );

    match peak_rss_mb() {
        Some(peak) => println!("\npeak RSS (VmHWM) {peak:.1} MB"),
        None => println!("\nRSS after benchmark {:.1} MB", rss_mb()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--probe") {
        run_probe(args.get(1).map(String::as_str).unwrap_or("noop"));
        return;
    }
    let options = match parse_options(&args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    run_benchmark(&options);
}
