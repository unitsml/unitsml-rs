//! The UnitsML XML document builder — a port of unitsml-ts `src/render.ts`
//! and `src/utility.ts`, itself a port of unitsml-ruby's `Formula#to_xml`.

use super::data;
use super::mathml::to_mathml_string_with_opts;
use super::model::{Dimension, Formula, Node, Number, Opts, Power, Prefix, Unit, UNKNOWN};
use super::{RenderError, RenderExtras, RenderOptions};
use serde_json::Value;
use std::cmp::Ordering;

const UNITSML_NS: &str = "https://schema.unitsml.org/unitsml/1.0";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

struct U2dInfo {
    dimension: &'static str,
    order: u32,
    symbol: &'static str,
}

fn u2d(unit: &str) -> Option<U2dInfo> {
    Some(match unit {
        "m" => U2dInfo {
            dimension: "Length",
            order: 1,
            symbol: "L",
        },
        "g" | "kg" => U2dInfo {
            dimension: "Mass",
            order: 2,
            symbol: "M",
        },
        "s" => U2dInfo {
            dimension: "Time",
            order: 3,
            symbol: "T",
        },
        "A" => U2dInfo {
            dimension: "ElectricCurrent",
            order: 4,
            symbol: "I",
        },
        "K" | "degK" => U2dInfo {
            dimension: "ThermodynamicTemperature",
            order: 5,
            symbol: "Theta",
        },
        "mol" => U2dInfo {
            dimension: "AmountOfSubstance",
            order: 6,
            symbol: "N",
        },
        "cd" => U2dInfo {
            dimension: "LuminousIntensity",
            order: 7,
            symbol: "J",
        },
        "deg" => U2dInfo {
            dimension: "PlaneAngle",
            order: 8,
            symbol: "phi",
        },
        _ => return None,
    })
}

fn dim2d_symbol(dimension: &str) -> Option<&'static str> {
    match dimension {
        "dim_L" => Some("L"),
        "dim_M" => Some("M"),
        "dim_T" => Some("T"),
        "dim_I" => Some("I"),
        "dim_Theta" => Some("Theta"),
        "dim_N" => Some("N"),
        "dim_J" => Some("J"),
        "dim_phi" => Some("phi"),
        _ => None,
    }
}

fn component_element(key: &str) -> Option<&'static str> {
    match key {
        "length" => Some("Length"),
        "mass" => Some("Mass"),
        "time" => Some("Time"),
        "electric_current" => Some("ElectricCurrent"),
        "thermodynamic_temperature" => Some("ThermodynamicTemperature"),
        "amount_of_substance" => Some("AmountOfSubstance"),
        "luminous_intensity" => Some("LuminousIntensity"),
        "plane_angle" => Some("PlaneAngle"),
        _ => None,
    }
}

fn element_for_dimension(name: &str) -> &str {
    match name {
        "dim_L" => "Length",
        "dim_M" => "Mass",
        "dim_T" => "Time",
        "dim_I" => "ElectricCurrent",
        "dim_Theta" => "ThermodynamicTemperature",
        "dim_N" => "AmountOfSubstance",
        "dim_J" => "LuminousIntensity",
        "dim_phi" => "PlaneAngle",
        other => other,
    }
}

fn u2d_order(name: &str) -> u32 {
    match name {
        "dim_L" => 1,
        "dim_M" => 2,
        "dim_T" => 3,
        "dim_I" => 4,
        "dim_Theta" => 5,
        "dim_N" => 6,
        "dim_J" => 7,
        "dim_phi" => 8,
        _ => 99,
    }
}

fn js_locale_compare(a: &str, b: &str) -> Ordering {
    let lower_a = a.to_lowercase();
    let lower_b = b.to_lowercase();
    match lower_a.cmp(&lower_b) {
        Ordering::Equal => {
            let case_key = |text: &str| -> Vec<u8> {
                text.chars()
                    .map(|ch| if ch.is_ascii_uppercase() { 1 } else { 0 })
                    .collect()
            };
            case_key(a).cmp(&case_key(b)).then_with(|| a.cmp(b))
        }
        ordering => ordering,
    }
}

/// An exponent inside a decomposed dimension entry: either a computed number
/// (freshly decomposed) or a model `Number_`/`Fenced` (kept or merged).
#[derive(Debug, Clone)]
enum Exponent {
    Computed(f64),
    Model(Power),
}

impl Exponent {
    fn to_float(&self) -> f64 {
        match self {
            Exponent::Computed(value) => *value,
            Exponent::Model(power) => power.to_float(),
        }
    }

    fn lookup_text(&self) -> String {
        match self {
            Exponent::Computed(value) => data::js_number_string(*value),
            // Ruby/TS stringify model exponent objects, so a merged exponent
            // never matches a unitsdb dimension vector.
            Exponent::Model(_) => "[object Object]".to_owned(),
        }
    }

    fn is_one(&self) -> bool {
        match self {
            Exponent::Computed(value) => *value == 1.0,
            Exponent::Model(power) => power.to_int() == Some(1),
        }
    }

    fn float_to_display(&self) -> String {
        match self {
            Exponent::Computed(value) => data::js_float_display(*value),
            Exponent::Model(power) => power.float_to_display(),
        }
    }
}

#[derive(Debug, Clone)]
struct DimEntry {
    dimension: String,
    unit: String,
    exponent: Exponent,
    symbol: String,
    order: u32,
}

#[derive(Debug, Clone)]
enum PrefixRef {
    None,
    Name(String),
    Prefix(Prefix),
    Record(&'static Value),
}

#[derive(Clone, Copy)]
enum Wrapped<'a> {
    Instance(&'a Prefix),
    Record(&'static Value),
}

impl<'a> Wrapped<'a> {
    fn base(self) -> Option<f64> {
        match self {
            Wrapped::Instance(prefix) => prefix.base(),
            Wrapped::Record(record) => record.get("base").and_then(Value::as_f64),
        }
    }

    fn power(self) -> Option<f64> {
        match self {
            Wrapped::Instance(prefix) => prefix.power(),
            Wrapped::Record(record) => record.get("power").and_then(Value::as_f64),
        }
    }

    fn symbol_id(self) -> Option<String> {
        match self {
            Wrapped::Instance(prefix) => prefix.symbolid(),
            Wrapped::Record(record) => record
                .get("symbols")
                .and_then(Value::as_array)
                .and_then(|symbols| symbols.first())
                .and_then(|symbol| data::str_field(symbol, "ascii"))
                .map(str::to_owned),
        }
    }
}

impl PrefixRef {
    fn wrap(&self) -> Option<Wrapped<'_>> {
        match self {
            PrefixRef::None => None,
            PrefixRef::Name(name) => data::find_prefix_by_symbol_name(name).map(Wrapped::Record),
            PrefixRef::Prefix(prefix) => Some(Wrapped::Instance(prefix)),
            PrefixRef::Record(record) => Some(Wrapped::Record(record)),
        }
    }
}

fn prefix_name_of(prefix: &PrefixRef) -> Option<String> {
    match prefix {
        PrefixRef::None => None,
        PrefixRef::Name(name) => (!name.is_empty()).then(|| name.clone()),
        PrefixRef::Prefix(prefix) => Some(prefix.prefix_name.clone()),
        PrefixRef::Record(record) => record
            .get("symbols")
            .and_then(Value::as_array)
            .and_then(|symbols| symbols.first())
            .and_then(|symbol| data::str_field(symbol, "ascii"))
            .map(str::to_owned),
    }
}

fn combine_prefixes(p1: &PrefixRef, p2: &PrefixRef) -> PrefixRef {
    let a1 = p1.wrap();
    let a2 = p2.wrap();
    if a1.is_none() && a2.is_none() {
        return PrefixRef::None;
    }
    if a2.is_none() {
        return PrefixRef::Name(
            a1.and_then(Wrapped::symbol_id)
                .unwrap_or_else(|| UNKNOWN.to_owned()),
        );
    }
    if a1.is_none() {
        return PrefixRef::Name(
            a2.and_then(Wrapped::symbol_id)
                .unwrap_or_else(|| UNKNOWN.to_owned()),
        );
    }
    let (w1, w2) = (a1.unwrap(), a2.unwrap());
    let (Some(base1), Some(base2)) = (w1.base(), w2.base()) else {
        return PrefixRef::Name(UNKNOWN.to_owned());
    };
    if base1 != base2 {
        return PrefixRef::Name(UNKNOWN.to_owned());
    }
    let (Some(power1), Some(power2)) = (w1.power(), w2.power()) else {
        return PrefixRef::Name(UNKNOWN.to_owned());
    };
    let target = power1 + power2;
    for name in data::prefix_symbol_names() {
        if let Some(candidate) = data::find_prefix_by_symbol_name(&name) {
            let base = candidate.get("base").and_then(Value::as_f64);
            let power = candidate.get("power").and_then(Value::as_f64);
            if base == Some(base1) && power == Some(target) {
                return PrefixRef::Record(candidate);
            }
        }
    }
    PrefixRef::Name(UNKNOWN.to_owned())
}

#[derive(Debug, Clone)]
struct DecompUnit {
    unit_name: String,
    power: Option<Exponent>,
    prefix: PrefixRef,
}

fn decompose_unit(unit: &Unit) -> Vec<DecompUnit> {
    let system_type = unit
        .system_type()
        .map(|system| super::model::snake_case(&system));
    let unit_prefix = match &unit.prefix {
        Some(prefix) => PrefixRef::Prefix(prefix.clone()),
        None => PrefixRef::None,
    };
    if unit.unit_name == "g" || system_type.as_deref() == Some("si_base") {
        return vec![DecompUnit {
            unit_name: unit.unit_name.clone(),
            power: unit.power.clone().map(Exponent::Model),
            prefix: unit_prefix,
        }];
    }
    let Some(bases) = unit.si_derived_bases() else {
        return vec![DecompUnit {
            unit_name: UNKNOWN.to_owned(),
            power: None,
            prefix: PrefixRef::None,
        }];
    };
    let unit_power = unit.power.as_ref().map(Power::to_float).unwrap_or(1.0);
    bases
        .iter()
        .map(|base| {
            let prefix = match base
                .get("prefix_reference")
                .filter(|value| !value.is_null())
            {
                Some(reference) => {
                    let record = data::str_field(reference, "id").and_then(data::find_prefix_by_id);
                    let reference = match record {
                        Some(record) => PrefixRef::Record(record),
                        None => PrefixRef::None,
                    };
                    combine_prefixes(&reference, &unit_prefix)
                }
                None => unit_prefix.clone(),
            };
            let unit_name = base
                .pointer("/unit_reference/id")
                .and_then(Value::as_str)
                .and_then(data::find_unit_by_id)
                .and_then(|record| record.get("symbols")?.as_array()?.first())
                .and_then(|symbol| data::str_field(symbol, "id"))
                .map(str::to_owned)
                .unwrap_or_else(|| UNKNOWN.to_owned());
            let base_power = match base.get("power") {
                None | Some(Value::Null) => 1.0,
                Some(Value::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
                Some(Value::String(text)) => text.parse::<f64>().unwrap_or(f64::NAN),
                Some(_) => f64::NAN,
            };
            DecompUnit {
                unit_name,
                power: Some(Exponent::Computed(base_power * unit_power)),
                prefix,
            }
        })
        .collect()
}

fn exponent_float(exponent: &Option<Exponent>) -> f64 {
    match exponent {
        None => 1.0,
        Some(exponent) => exponent.to_float(),
    }
}

fn gather_units(mut units: Vec<DecompUnit>) -> Vec<DecompUnit> {
    units.sort_by(|a, b| js_locale_compare(&a.unit_name, &b.unit_name));
    let mut out: Vec<DecompUnit> = Vec::new();
    for k in units {
        if let Some(last) = out.last_mut().filter(|last| last.unit_name == k.unit_name) {
            let sum = exponent_float(&k.power) + exponent_float(&last.power);
            last.power = Some(Exponent::Model(Power::Number(Number {
                value: data::js_number_string(sum),
            })));
            last.prefix = combine_prefixes(&last.prefix, &k.prefix);
        } else {
            out.push(k);
        }
    }
    out
}

fn decompose_units_list(units: &[Unit]) -> Vec<DecompUnit> {
    let flattened = units.iter().flat_map(decompose_unit).collect();
    gather_units(flattened)
}

fn units2dimensions(units: &[Unit]) -> Option<Vec<DimEntry>> {
    let norm = decompose_units_list(units);
    if norm.iter().any(|unit| {
        unit.unit_name == UNKNOWN || prefix_name_of(&unit.prefix).as_deref() == Some(UNKNOWN)
    }) {
        return None;
    }
    let mut entries: Vec<DimEntry> = Vec::new();
    for unit in norm {
        if let Some(info) = u2d(&unit.unit_name) {
            entries.push(DimEntry {
                dimension: info.dimension.to_owned(),
                unit: unit.unit_name,
                exponent: unit.power.unwrap_or(Exponent::Computed(1.0)),
                symbol: info.symbol.to_owned(),
                order: info.order,
            });
        }
    }
    entries.sort_by_key(|entry| entry.order);
    Some(entries)
}

fn dim_id(dims: &[DimEntry]) -> String {
    let mut by_dimension: std::collections::BTreeMap<&str, &DimEntry> =
        std::collections::BTreeMap::new();
    for dim in dims {
        by_dimension.insert(dim.dimension.as_str(), dim);
    }
    let vector = data::DIMS_VECTOR
        .iter()
        .map(|name| {
            by_dimension
                .get(name)
                .map(|entry| entry.exponent.lookup_text())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(":");
    if let Some(found) = data::find_dimension_by_vector(&vector) {
        if let Some(id) = data::str_field(found, "id") {
            return id.to_owned();
        }
    }
    let mut out = String::from("D_");
    for dim in dims {
        let symbol = u2d(&dim.unit)
            .map(|info| info.symbol)
            .or_else(|| dim2d_symbol(&dim.dimension))
            .unwrap_or("");
        out.push_str(symbol);
        if !dim.exponent.is_one() {
            out.push_str(&dim.exponent.float_to_display());
        }
    }
    out
}

fn extract_units(nodes: &[Node]) -> Vec<Unit> {
    let mut out = Vec::new();
    for node in nodes {
        match node {
            Node::Unit(unit) => out.push(unit.clone()),
            Node::Formula(formula) => out.extend(extract_units(&formula.value)),
            Node::Sqrt(sqrt) => {
                if let Some(inner) = &sqrt.value {
                    if let Node::Unit(unit) = &**inner {
                        out.push(unit.clone());
                    }
                }
            }
            Node::Fenced(fenced) => {
                out.extend(extract_units(std::slice::from_ref(&fenced.value)));
            }
            _ => {}
        }
    }
    out
}

fn extract_dimensions(nodes: &[Node]) -> Vec<Dimension> {
    let mut dims = Vec::new();
    for node in nodes {
        match node {
            Node::Dimension(dimension) => dims.push(dimension.clone()),
            Node::Sqrt(sqrt) => {
                if let Some(inner) = &sqrt.value {
                    match &**inner {
                        Node::Dimension(dimension) => dims.push(Dimension {
                            dimension_name: dimension.dimension_name.clone(),
                            power: Some(Power::Number(Number {
                                value: "0.5".to_owned(),
                            })),
                        }),
                        Node::Fenced(fenced) => dims.extend(fenced_dimensions(fenced)),
                        _ => {}
                    }
                }
            }
            Node::Formula(formula) => dims.extend(extract_dimensions(&formula.value)),
            Node::Fenced(fenced) => dims.extend(fenced_dimensions(fenced)),
            _ => {}
        }
    }
    dims
}

fn fenced_dimensions(fenced: &super::model::Fenced) -> Vec<Dimension> {
    match &*fenced.value {
        Node::Dimension(dimension) => vec![dimension.clone()],
        Node::Formula(formula) => extract_dimensions(&formula.value),
        Node::Fenced(inner) => fenced_dimensions(inner),
        _ => Vec::new(),
    }
}

fn dimensions_xml(dims: &[Dimension]) -> String {
    let mut sorted = dims.to_vec();
    sorted.sort_by_key(|dimension| u2d_order(&dimension.dimension_name));
    let dim_id_value: String = sorted.iter().map(Dimension::generate_id).collect();
    let lines: Vec<String> = sorted
        .iter()
        .map(|dimension| {
            let symbol = dimension
                .dimension_name
                .rsplit('_')
                .next()
                .unwrap_or(&dimension.dimension_name);
            let power = dimension
                .power
                .as_ref()
                .map(Power::raw_value)
                .unwrap_or_else(|| "1".to_owned());
            format!(
                "  <{} symbol=\"{}\" powerNumerator=\"{}\"/>",
                element_for_dimension(&dimension.dimension_name),
                symbol,
                power
            )
        })
        .collect();
    format!(
        "<Dimension xmlns=\"{UNITSML_NS}\" xml:id=\"D_{dim_id_value}\">\n{}\n</Dimension>",
        lines.join("\n")
    )
}

fn dimension_components_xml(dims: Option<&[DimEntry]>) -> Option<String> {
    let dims = dims.filter(|dims| !dims.is_empty())?;
    let id = dim_id(dims);
    let lines: Vec<String> = dims
        .iter()
        .map(|dim| {
            let key = super::model::snake_case(&dim.dimension);
            let element = component_element(&key).unwrap_or(&key);
            format!(
                "  <{} symbol=\"{}\" powerNumerator=\"{}\"/>",
                element,
                esc(&dim.symbol),
                dim.exponent.float_to_display()
            )
        })
        .collect();
    Some(format!(
        "<Dimension xmlns=\"{UNITSML_NS}\" xml:id=\"{}\">\n{}\n</Dimension>",
        esc(&id),
        lines.join("\n")
    ))
}

fn unit_id(text: &str) -> String {
    let stripped: String = text.chars().filter(|ch| *ch != '(' && *ch != ')').collect();
    let unit = data::find_unit_by_symbol_id(&stripped);
    let suffix = match unit {
        Some(unit) => data::unit_nist_id(unit).unwrap_or("").replace('\'', "_"),
        None => stripped.replace('*', ".").replace('^', ""),
    };
    format!("U_{suffix}")
}

fn dimension_xml(norm_text: &str) -> Result<Option<String>, RenderError> {
    let Some(unit) = data::find_unit_by_symbol_id(norm_text) else {
        return Ok(None);
    };
    let Some(dim_id_value) = data::unit_dimension_id(unit).map_err(RenderError::Data)? else {
        return Ok(None);
    };
    if dim_id_value.is_empty() {
        return Ok(None);
    }
    let mut lines: Vec<String> = Vec::new();
    if let Some(dimension) = data::find_dimension_by_id(&dim_id_value) {
        for (key, component) in data::dimension_components(dimension) {
            let Some(element) = component_element(key) else {
                continue;
            };
            let symbol = data::str_field(component, "symbol").unwrap_or("");
            let exponent = match component.get("power") {
                Some(Value::Number(power)) => {
                    data::js_float_display(power.as_f64().unwrap_or(f64::NAN))
                }
                _ => String::new(),
            };
            lines.push(format!(
                "  <{element} symbol=\"{}\" powerNumerator=\"{exponent}\"/>",
                esc(symbol)
            ));
        }
    }
    if lines.is_empty() {
        Ok(Some(format!(
            "<Dimension xmlns=\"{UNITSML_NS}\" xml:id=\"{}\"/>",
            esc(&dim_id_value)
        )))
    } else {
        Ok(Some(format!(
            "<Dimension xmlns=\"{UNITSML_NS}\" xml:id=\"{}\">\n{}\n</Dimension>",
            esc(&dim_id_value),
            lines.join("\n")
        )))
    }
}

fn quantity_instance(id: Option<&str>) -> Option<&'static Value> {
    let id = id.filter(|id| !id.is_empty())?;
    data::find_quantity_by_id(id)
}

fn quantity_xml(norm_text: &str, instance: Option<&str>) -> Result<Option<String>, RenderError> {
    let unit = data::find_unit_by_symbol_id(norm_text);
    let single_quantity = unit.is_some_and(|unit| {
        unit.get("quantity_references")
            .and_then(Value::as_array)
            .is_some_and(|references| references.len() == 1)
    });
    if !single_quantity && quantity_instance(instance).is_none() {
        return Ok(None);
    }
    let quantity_id = instance
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            unit.and_then(|unit| {
                unit.get("quantity_references")
                    .and_then(Value::as_array)
                    .and_then(|references| references.first())
                    .and_then(|reference| data::str_field(reference, "id"))
                    .map(str::to_owned)
            })
        });
    let dimension_id = unit
        .map(data::unit_dimension_id)
        .transpose()
        .map_err(RenderError::Data)?
        .flatten();
    let dimension_url = format!(
        "#{}",
        dimension_id.unwrap_or_else(|| "undefined".to_owned())
    );
    let quantity = quantity_instance(quantity_id.as_deref());
    let id = quantity
        .and_then(|record| data::str_field(record, "id"))
        .map(str::to_owned)
        .or(quantity_id)
        .unwrap_or_else(|| "undefined".to_owned());
    let names: Vec<String> = quantity
        .and_then(|record| record.get("names"))
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter(|name| data::str_field(name, "lang") == Some("en"))
                .map(|name| {
                    format!(
                        "  <QuantityName xml:lang=\"en\">{}</QuantityName>",
                        esc(data::str_field(name, "value").unwrap_or(""))
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(format!(
        "<Quantity xmlns:xml=\"{XML_NS}\" xmlns=\"{UNITSML_NS}\" xml:id=\"{}\" quantityType=\"base\" dimensionURL=\"{}\">\n{}\n</Quantity>",
        esc(&id),
        esc(&dimension_url),
        names.join("\n")
    )))
}

fn unit_system_xml(units: &[Unit]) -> String {
    let any_non_si = units.iter().any(|unit| !unit.si_system_type());
    let any_si = units.iter().any(Unit::si_system_type);
    let mut parts = Vec::new();
    if any_non_si {
        parts.push("  <UnitSystem name=\"not_SI\" type=\"not_SI\" xml:lang=\"en\"/>".to_owned());
    }
    if any_si {
        let mut base = false;
        if units.len() == 1 {
            let unit = &units[0];
            base = unit.downcase_system_type().as_deref() == Some("si_base");
            if unit.unit_name == "g" && unit.prefix_name().as_deref() == Some("k") {
                base = true;
            }
        }
        parts.push(format!(
            "  <UnitSystem name=\"SI\" type=\"{}\" xml:lang=\"en\"/>",
            if base { "SI_base" } else { "SI_derived" }
        ));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("{}\n", parts.join("\n"))
    }
}

fn root_units_xml(units: &[Unit]) -> String {
    if units.len() == 1 && units[0].prefix.is_none() {
        return String::new();
    }
    let entries: Vec<String> = units
        .iter()
        .map(|unit| {
            let name = unit
                .enumerated_name()
                .unwrap_or_else(|| unit.unit_name.clone());
            let mut attrs = format!(" unit=\"{}\"", esc(&name));
            if let Some(prefix) = &unit.prefix {
                attrs.push_str(&format!(" prefix=\"{}\"", esc(&prefix.prefix_name)));
            }
            let raw_power = unit.power.as_ref().map(Power::raw_value);
            if let Some(raw_power) = raw_power.filter(|power| power != "1") {
                attrs.push_str(&format!(" powerNumerator=\"{}\"", esc(&raw_power)));
            }
            format!("    <EnumeratedRootUnit{attrs}/>")
        })
        .collect();
    format!("  <RootUnits>\n{}\n  </RootUnits>", entries.join("\n"))
}

fn prefix_xml(prefix: &Prefix) -> String {
    let record = prefix.instance();
    let base = prefix
        .base()
        .map(data::js_number_string)
        .unwrap_or_else(|| "10".to_owned());
    let power = prefix
        .power()
        .map(data::js_number_string)
        .unwrap_or_else(|| "0".to_owned());
    let id = prefix.id().unwrap_or_default();
    let name = prefix.name().unwrap_or_default();
    let symbols: Option<&Value> = record
        .and_then(|record| record.get("symbols"))
        .and_then(Value::as_array)
        .and_then(|symbols| symbols.last());
    let symbol_value = |key: &str| -> String {
        symbols
            .and_then(|symbol| data::str_field(symbol, key))
            .unwrap_or("")
            .to_owned()
    };
    let lines: Vec<String> = [
        ("ASCII", "ascii"),
        ("unicode", "unicode"),
        ("LaTeX", "latex"),
        ("HTML", "html"),
    ]
    .iter()
    .map(|(kind, key)| {
        format!(
            "  <PrefixSymbol type=\"{kind}\">{}</PrefixSymbol>",
            symbol_value(key)
        )
    })
    .collect();
    format!(
        "<Prefix xmlns:xml=\"{XML_NS}\" xmlns=\"{UNITSML_NS}\" prefixBase=\"{base}\" prefixPower=\"{power}\" xml:id=\"{}\">\n  <PrefixName xml:lang=\"en\">{}</PrefixName>\n{}\n</Prefix>",
        esc(&id),
        esc(&name),
        lines.join("\n")
    )
}

fn prefixes_xml(units: &[Unit]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    let mut rendered: Vec<String> = Vec::new();
    for unit in units {
        if let Some(prefix) = &unit.prefix {
            if !seen.contains(&prefix.prefix_name.as_str()) {
                seen.push(&prefix.prefix_name);
                rendered.push(prefix_xml(prefix));
            }
        }
    }
    rendered.join("\n")
}

fn unitsymbols_xml(formula: &Formula, opts: &Opts) -> Result<String, RenderError> {
    let html = format!(
        "  <UnitSymbol type=\"HTML\">{}</UnitSymbol>",
        formula.to_html(opts)
    );
    let mathml = to_mathml_string_with_opts(formula, opts)?;
    let mathml = format!("  <UnitSymbol type=\"MathMl\">\n{mathml}\n  </UnitSymbol>");
    Ok(format!("{html}\n{mathml}\n"))
}

fn unit_xml(
    units: &[Unit],
    formula: &Formula,
    dims: Option<&[DimEntry]>,
    norm_text: &str,
    extras: &RenderExtras,
    opts: &Opts,
) -> Result<String, RenderError> {
    let id_attr = format!(" xml:id=\"{}\"", esc(&unit_id(norm_text)));
    let dim_url = dims
        .map(|dims| {
            let id = if dims.is_empty() {
                "undefined".to_owned()
            } else {
                dim_id(dims)
            };
            format!(" dimensionURL=\"#{id}\"")
        })
        .unwrap_or_default();
    let systems = unit_system_xml(units);
    let name = extras
        .name
        .clone()
        .or_else(|| {
            data::find_unit_by_symbol_id(norm_text)
                .and_then(data::unit_en_name)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| norm_text.to_owned());
    let unit_name_xml = format!("  <UnitName xml:lang=\"en\">{}</UnitName>", esc(&name));
    let symbols = unitsymbols_xml(formula, opts)?;
    let roots = root_units_xml(units);
    Ok(format!(
        "<Unit xmlns=\"{UNITSML_NS}\"{dim_url}{id_attr}>\n{systems}{unit_name_xml}\n{symbols}{roots}\n</Unit>"
    ))
}

fn units_xml(formula: &Formula, extras: &RenderExtras, opts: &Opts) -> Result<String, RenderError> {
    let all_units = extract_units(&formula.value);
    let norm_text: String = all_units
        .iter()
        .map(Unit::xml_postprocess_name)
        .collect::<Vec<_>>()
        .join("*");
    let dims = units2dimensions(&extract_units(&formula.value));
    let main = unit_xml(
        &all_units,
        formula,
        dims.as_deref(),
        &norm_text,
        extras,
        opts,
    )?;
    let prefix_part = prefixes_xml(&all_units);
    let mut dim_parts: Vec<String> = Vec::new();
    if let Some(dimension) = dimension_xml(&norm_text)? {
        dim_parts.push(dimension);
    }
    if let Some(dimension) = dimension_components_xml(dims.as_deref()) {
        dim_parts.push(dimension);
    }
    let mut unique_dims: Vec<String> = Vec::new();
    for part in dim_parts {
        if !unique_dims.contains(&part) {
            unique_dims.push(part);
        }
    }
    let quantity = quantity_xml(&norm_text, extras.quantity.as_deref())?;
    let mut parts: Vec<String> = vec![main];
    if !prefix_part.is_empty() {
        parts.push(prefix_part);
    }
    parts.extend(unique_dims);
    if let Some(quantity) = quantity.filter(|quantity| !quantity.is_empty()) {
        parts.push(quantity);
    }
    Ok(parts.join("\n\n"))
}

fn prefixes_only_xml(formula: &Formula, extras: &RenderExtras) -> Result<String, RenderError> {
    let norm_text = formula.norm_text.split('-').next().unwrap_or("").to_owned();
    let prefix_object = Unit {
        unit_name: String::new(),
        power: None,
        prefix: Some(Prefix {
            prefix_name: norm_text.clone(),
            only_instance: false,
        }),
    };
    let mut parts: Vec<String> = Vec::new();
    let prefixes = prefixes_xml(&[prefix_object]);
    if !prefixes.is_empty() {
        parts.push(prefixes);
    }
    if let Some(dimension) = dimension_xml(&norm_text)?.filter(|part| !part.is_empty()) {
        parts.push(dimension);
    }
    if let Some(quantity) = quantity_xml(&norm_text, extras.quantity.as_deref())? {
        if !quantity.is_empty() {
            parts.push(quantity);
        }
    }
    Ok(parts.join("\n\n"))
}

pub(crate) fn to_xml(
    formula: &Formula,
    extras: &RenderExtras,
    options: &RenderOptions,
) -> Result<String, RenderError> {
    let opts = formula.update_options(extras, options);
    let dims = extract_dimensions(&formula.value);
    if !dims.is_empty() {
        return Ok(dimensions_xml(&dims));
    }
    if formula.orig_text.ends_with('-') {
        return prefixes_only_xml(formula, extras);
    }
    units_xml(formula, extras, &opts)
}
