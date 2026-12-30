//! The unitsml expression model and its format renderers — a port of the
//! unitsml-ts model (`src/model.ts`), itself a port of unitsml-ruby's model
//! classes (`formula`, `unit`, `prefix`, `dimension`, `number`, `fenced`,
//! `sqrt`, `extender`).

use super::data;
use super::mathml::{html_entity_to_unicode, parse_fragment, string_to_html_entity, MathNode};
use super::{RenderError, RenderExtras, RenderOptions};
use serde_json::Value;

pub(crate) const UNKNOWN: &str = "unknown";

/// unitsml-ruby `Formula::PLANE_ANGLE_UNIT_IDS`: units whose symbol attaches
/// directly to the numerical value without a space.
const PLANE_ANGLE_UNIT_IDS: [&str; 7] = [
    "deg",
    "arcmin",
    "arcsec",
    "'",
    "''",
    "prime",
    "double_prime",
];

/// Resolved formula options: the caller's options merged with the formula's
/// `explicitValue` extras at the root.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Opts {
    pub multiplier: Option<String>,
    pub explicit_parenthesis: bool,
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Number {
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fenced {
    pub open: String,
    pub value: Box<Node>,
    pub close: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Unit {
    pub unit_name: String,
    pub power: Option<Power>,
    pub prefix: Option<Prefix>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Dimension {
    pub dimension_name: String,
    pub power: Option<Power>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Prefix {
    pub prefix_name: String,
    pub only_instance: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Extender {
    pub symbol: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Sqrt {
    pub value: Option<Box<Node>>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Formula {
    pub value: Vec<Node>,
    pub root: bool,
    pub orig_text: String,
    pub norm_text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Node {
    Unit(Unit),
    Dimension(Dimension),
    Prefix(Prefix),
    Number(Number),
    Fenced(Fenced),
    Extender(Extender),
    Sqrt(Sqrt),
    Formula(Formula),
}

/// A numeric exponent: a plain number or a parenthesized one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Power {
    Number(Number),
    Fenced(Fenced),
}

impl Power {
    pub(crate) fn raw_value(&self) -> String {
        match self {
            Power::Number(number) => number.value.clone(),
            Power::Fenced(fenced) => fenced.raw_value(),
        }
    }

    pub(crate) fn to_float(&self) -> f64 {
        match self {
            Power::Number(number) => parse_float_prefix(&number.value),
            Power::Fenced(fenced) => fenced.to_float(),
        }
    }

    pub(crate) fn to_int(&self) -> Option<i64> {
        match self {
            Power::Number(number) => parse_int_prefix(&number.value),
            Power::Fenced(fenced) => fenced.to_int(),
        }
    }

    pub(crate) fn float_to_display(&self) -> String {
        match self {
            Power::Number(number) => number.float_to_display(),
            Power::Fenced(fenced) => fenced.float_to_display(),
        }
    }

    fn update_negative_sign(&mut self) {
        match self {
            Power::Number(number) => number.update_negative_sign(),
            Power::Fenced(fenced) => fenced.update_negative_sign(),
        }
    }

    pub(crate) fn to_latex(&self, opts: &Opts) -> String {
        match self {
            Power::Number(number) => number.to_latex(),
            Power::Fenced(fenced) => fenced.to_latex(opts),
        }
    }

    fn to_asciimath(&self, opts: &Opts) -> String {
        match self {
            Power::Number(number) => number.to_asciimath(),
            Power::Fenced(fenced) => fenced.to_asciimath(opts),
        }
    }

    fn to_html(&self, opts: &Opts) -> String {
        match self {
            Power::Number(number) => number.to_html(),
            Power::Fenced(fenced) => fenced.to_html(opts),
        }
    }

    fn to_unicode(&self, opts: &Opts) -> String {
        match self {
            Power::Number(number) => number.to_unicode(),
            Power::Fenced(fenced) => fenced.to_unicode(opts),
        }
    }

    pub(crate) fn to_mathml(&self, opts: &Opts) -> Vec<MathNode> {
        match self {
            Power::Number(number) => vec![number.to_mathml()],
            Power::Fenced(fenced) => fenced.to_mathml(opts),
        }
    }
}

impl Number {
    fn negative(&self) -> bool {
        self.value.starts_with('-')
    }

    fn update_negative_sign(&mut self) {
        self.value = if self.negative() {
            self.value[1..].to_owned()
        } else {
            format!("-{}", self.value)
        };
    }

    fn to_float(&self) -> f64 {
        parse_float_prefix(&self.value)
    }

    fn float_to_display(&self) -> String {
        data::js_float_display(self.to_float())
    }

    fn to_mathml(&self) -> MathNode {
        // JS `value.match(/-?(.+)/)`: strip one leading minus when something
        // follows it.
        let digits = match self.value.strip_prefix('-') {
            Some(rest) if !rest.is_empty() => rest,
            _ => self.value.as_str(),
        };
        let mn = MathNode::mn(digits.to_owned());
        if self.negative() {
            MathNode::mrow(vec![MathNode::mo("&#x2212;".to_owned()), mn])
        } else {
            mn
        }
    }

    fn to_html(&self) -> String {
        self.value.replacen('-', "&#x2212;", 1)
    }

    fn to_latex(&self) -> String {
        self.value.clone()
    }

    fn to_asciimath(&self) -> String {
        self.value.clone()
    }

    fn to_unicode(&self) -> String {
        self.value.clone()
    }
}

impl Fenced {
    fn raw_value(&self) -> String {
        match &*self.value {
            Node::Number(number) => number.value.clone(),
            Node::Fenced(fenced) => fenced.raw_value(),
            _ => String::new(),
        }
    }

    fn update_negative_sign(&mut self) {
        match &mut *self.value {
            Node::Number(number) => number.update_negative_sign(),
            Node::Fenced(fenced) => fenced.update_negative_sign(),
            _ => {}
        }
    }

    fn to_float(&self) -> f64 {
        match &*self.value {
            Node::Number(number) => number.to_float(),
            Node::Fenced(fenced) => fenced.to_float(),
            _ => f64::NAN,
        }
    }

    fn to_int(&self) -> Option<i64> {
        match &*self.value {
            Node::Number(number) => parse_int_prefix(&number.value),
            Node::Fenced(fenced) => fenced.to_int(),
            _ => None,
        }
    }

    fn float_to_display(&self) -> String {
        match &*self.value {
            Node::Number(number) => number.float_to_display(),
            Node::Fenced(fenced) => fenced.float_to_display(),
            _ => String::new(),
        }
    }

    fn to_latex(&self, opts: &Opts) -> String {
        let value = self.value.to_latex(opts);
        self.fence(value, opts)
    }

    fn to_asciimath(&self, opts: &Opts) -> String {
        let value = self.value.to_asciimath(opts);
        self.fence(value, opts)
    }

    fn to_html(&self, opts: &Opts) -> String {
        let value = self.value.to_html(opts);
        self.fence(value, opts)
    }

    fn to_unicode(&self, opts: &Opts) -> String {
        let value = self.value.to_unicode(opts);
        self.fence(value, opts)
    }

    fn fence(&self, value: String, opts: &Opts) -> String {
        if !opts.explicit_parenthesis {
            return value;
        }
        format!("{}{}{}", self.open, value, self.close)
    }

    fn to_mathml(&self, opts: &Opts) -> Vec<MathNode> {
        let inner = self.value.to_mathml(opts);
        if !opts.explicit_parenthesis {
            return inner;
        }
        let mut children = vec![MathNode::mo(self.open.clone())];
        children.extend(inner);
        children.push(MathNode::mo(self.close.clone()));
        vec![MathNode::mrow(children)]
    }
}

impl Sqrt {
    fn to_latex(&self, opts: &Opts) -> String {
        self.value
            .as_deref()
            .map(|v| v.to_latex(opts))
            .unwrap_or_default()
    }

    fn to_asciimath(&self, opts: &Opts) -> String {
        self.value
            .as_deref()
            .map(|v| v.to_asciimath(opts))
            .unwrap_or_default()
    }

    fn to_html(&self, opts: &Opts) -> String {
        self.value
            .as_deref()
            .map(|v| v.to_html(opts))
            .unwrap_or_default()
    }

    fn to_unicode(&self, opts: &Opts) -> String {
        self.value
            .as_deref()
            .map(|v| v.to_unicode(opts))
            .unwrap_or_default()
    }

    fn to_mathml(&self, opts: &Opts) -> Vec<MathNode> {
        self.value
            .as_deref()
            .map(|v| v.to_mathml(opts))
            .unwrap_or_default()
    }
}

fn multiplier(extender: &str, unicode: bool, html: bool) -> String {
    match extender {
        "space" => space_extender(html, unicode),
        "nospace" => {
            if unicode {
                "&#x2062;".to_owned()
            } else {
                String::new()
            }
        }
        _ => {
            if unicode {
                string_to_html_entity(extender)
            } else {
                extender.to_owned()
            }
        }
    }
}

fn space_extender(html: bool, unicode: bool) -> String {
    if html {
        "&#xa0;".to_owned()
    } else if unicode {
        "&#x2062;".to_owned()
    } else {
        " ".to_owned()
    }
}

impl Extender {
    fn to_latex(&self, opts: &Opts) -> String {
        opts.multiplier
            .clone()
            .unwrap_or_else(|| "\\cdot ".to_owned())
    }

    fn to_asciimath(&self, opts: &Opts) -> String {
        opts.multiplier
            .clone()
            .unwrap_or_else(|| self.symbol.clone())
    }

    fn to_html(&self, opts: &Opts) -> String {
        let extender = opts.multiplier.clone().unwrap_or_else(|| "⋅".to_owned());
        multiplier(&extender, true, true)
    }

    fn to_unicode(&self, opts: &Opts) -> String {
        opts.multiplier.clone().unwrap_or_else(|| {
            if self.symbol == "*" {
                "·".to_owned()
            } else {
                self.symbol.clone()
            }
        })
    }

    fn to_mathml(&self, opts: &Opts) -> Vec<MathNode> {
        let rspace = (opts.multiplier.as_deref() == Some("space"))
            .then(|| ("rspace".to_owned(), "thickmathspace".to_owned()));
        let extender = opts.multiplier.clone().unwrap_or_else(|| "⋅".to_owned());
        let value = multiplier(&extender, true, false);
        vec![MathNode {
            method: "mo".to_owned(),
            value: Some(value),
            attrs: rspace.into_iter().collect(),
            children: Vec::new(),
        }]
    }
}

pub(crate) fn snake_case(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 4);
    let chars: Vec<char> = input.chars().collect();
    for (index, ch) in chars.iter().enumerate() {
        if *ch == '-' {
            out.push('_');
        } else {
            if index > 0 && chars[index - 1].is_ascii_lowercase() && ch.is_ascii_uppercase() {
                out.push('_');
            }
            out.extend(ch.to_lowercase());
        }
    }
    out
}

const SI_UNIT_SYSTEM: [&str; 3] = ["si_base", "si_derived_special", "si_derived_non_special"];

impl Prefix {
    pub(crate) fn instance(&self) -> Option<&'static Value> {
        data::find_prefix_by_symbol_name(&self.prefix_name)
    }

    pub(crate) fn id(&self) -> Option<String> {
        self.instance()
            .and_then(data::prefix_nist_id)
            .map(str::to_owned)
    }

    pub(crate) fn name(&self) -> Option<String> {
        self.instance()
            .and_then(data::prefix_en_name)
            .map(str::to_owned)
    }

    fn prefix_symbols(&self) -> Option<&'static Value> {
        self.instance()
            .and_then(|record| record.get("symbols")?.as_array()?.last())
    }

    pub(crate) fn symbolid(&self) -> Option<String> {
        self.prefix_symbols()
            .and_then(|symbol| data::str_field(symbol, "ascii"))
            .map(str::to_owned)
    }

    pub(crate) fn base(&self) -> Option<f64> {
        self.instance()
            .and_then(|record| record.get("base"))
            .and_then(Value::as_f64)
    }

    pub(crate) fn power(&self) -> Option<f64> {
        self.instance()
            .and_then(|record| record.get("power"))
            .and_then(Value::as_f64)
    }

    fn to_mathml(&self) -> MathNode {
        let html = self
            .prefix_symbols()
            .and_then(|symbol| data::str_field(symbol, "html"))
            .map(str::to_owned)
            .or_else(|| self.symbolid())
            .unwrap_or_else(|| self.prefix_name.clone());
        let value = string_to_html_entity(&html_entity_to_unicode(&html));
        MathNode::mi(value)
    }

    fn to_latex(&self, _opts: &Opts) -> String {
        self.prefix_symbols()
            .and_then(|symbol| data::str_field(symbol, "latex"))
            .map(str::to_owned)
            .or_else(|| self.symbolid())
            .unwrap_or_else(|| self.prefix_name.clone())
    }

    fn to_asciimath(&self, _opts: &Opts) -> String {
        self.symbolid().unwrap_or_else(|| self.prefix_name.clone())
    }

    fn to_html(&self, _opts: &Opts) -> String {
        self.prefix_symbols()
            .and_then(|symbol| data::str_field(symbol, "html"))
            .map(str::to_owned)
            .or_else(|| self.symbolid())
            .unwrap_or_else(|| self.prefix_name.clone())
    }

    fn to_unicode(&self, _opts: &Opts) -> String {
        self.prefix_symbols()
            .and_then(|symbol| data::str_field(symbol, "unicode"))
            .map(str::to_owned)
            .or_else(|| self.symbolid())
            .unwrap_or_else(|| self.prefix_name.clone())
    }
}

impl Unit {
    pub(crate) fn instance(&self) -> Option<&'static Value> {
        data::find_unit_by_symbol_id(&self.unit_name)
    }

    fn unit_symbols(&self) -> Option<&'static Value> {
        let record = self.instance()?;
        record
            .get("symbols")?
            .as_array()?
            .iter()
            .find(|symbol| data::str_field(symbol, "id") == Some(self.unit_name.as_str()))
    }

    fn symbol_field(&self, key: &str) -> String {
        self.unit_symbols()
            .and_then(|symbol| data::str_field(symbol, key))
            .unwrap_or("")
            .to_owned()
    }

    fn to_mathml(&self, opts: &Opts) -> Vec<MathNode> {
        let fragment = self
            .unit_symbols()
            .and_then(|symbol| data::str_field(symbol, "mathml"));
        let parsed = parse_fragment(fragment);
        let mut value = parsed.inner;
        if let Some(prefix) = &self.prefix {
            let prefix_node = prefix.to_mathml();
            let prefix_text = prefix_node.value.unwrap_or_default();
            value = format!("{prefix_text}{value}");
        }
        let mut node = MathNode {
            method: parsed.tag,
            value: Some(value),
            attrs: parsed.attrs,
            children: Vec::new(),
        };
        if let Some(power) = &self.power {
            let mut children = vec![node];
            children.extend(power.to_mathml(opts));
            node = MathNode {
                method: "msup".to_owned(),
                value: None,
                attrs: Vec::new(),
                children,
            };
        }
        vec![node]
    }

    fn to_latex(&self, opts: &Opts) -> String {
        let mut value = self.symbol_field("latex");
        if let Some(power) = &self.power {
            value = format!("{value}^{}", power.to_latex(opts));
        }
        if let Some(prefix) = &self.prefix {
            value = format!("{}{value}", prefix.to_latex(opts));
        }
        value
    }

    fn to_asciimath(&self, opts: &Opts) -> String {
        let mut value = self.symbol_field("ascii");
        if let Some(power) = &self.power {
            value = format!("{value}^{}", power.to_asciimath(opts));
        }
        if let Some(prefix) = &self.prefix {
            value = format!("{}{value}", prefix.to_asciimath(opts));
        }
        value
    }

    fn to_html(&self, opts: &Opts) -> String {
        let mut value = self.symbol_field("html");
        if let Some(power) = &self.power {
            value = format!("{value}<sup>{}</sup>", power.to_html(opts));
        }
        if let Some(prefix) = &self.prefix {
            value = format!("{}{value}", prefix.to_html(opts));
        }
        value
    }

    fn to_unicode(&self, opts: &Opts) -> String {
        let mut value = self.symbol_field("unicode");
        if let Some(power) = &self.power {
            value = format!("{value}^{}", power.to_unicode(opts));
        }
        if let Some(prefix) = &self.prefix {
            value = format!("{}{value}", prefix.to_unicode(opts));
        }
        value
    }

    pub(crate) fn enumerated_name(&self) -> Option<String> {
        self.instance()
            .and_then(data::unit_en_name)
            .map(str::to_owned)
    }

    pub(crate) fn prefix_name(&self) -> Option<String> {
        self.prefix
            .as_ref()
            .map(|prefix| prefix.prefix_name.clone())
    }

    pub(crate) fn system_type(&self) -> Option<String> {
        self.instance()
            .and_then(|record| record.get("unit_system_reference")?.as_array()?.first())
            .and_then(|reference| data::str_field(reference, "id"))
            .map(str::to_owned)
    }

    pub(crate) fn si_derived_bases(&self) -> Option<&'static [Value]> {
        self.instance()
            .and_then(|record| record.get("si_derived_bases"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .filter(|bases| !bases.is_empty())
    }

    pub(crate) fn xml_postprocess_name(&self) -> String {
        format!(
            "{}{}{}",
            self.prefix_name().unwrap_or_default(),
            self.unit_name,
            self.display_exp().unwrap_or_default()
        )
    }

    fn display_exp(&self) -> Option<String> {
        let power = self.power.as_ref()?;
        let exp = power.raw_value();
        (exp != "1").then(|| format!("^{exp}"))
    }

    pub(crate) fn downcase_system_type(&self) -> Option<String> {
        self.system_type().map(|system| snake_case(&system))
    }

    pub(crate) fn si_system_type(&self) -> bool {
        self.downcase_system_type()
            .is_some_and(|system| SI_UNIT_SYSTEM.contains(&system.as_str()))
    }

    fn invert_power(&mut self) {
        match &mut self.power {
            Some(power) => power.update_negative_sign(),
            None => {
                self.power = Some(Power::Number(Number {
                    value: "-1".to_owned(),
                }))
            }
        }
    }
}

impl Dimension {
    pub(crate) fn instance(&self) -> Option<&'static Value> {
        data::dimension_for_symbol(&self.dimension_name)
    }

    fn processed_keys(&self) -> Vec<&'static str> {
        self.instance()
            .map(|record| {
                data::dimension_components(record)
                    .into_iter()
                    .map(|(key, _)| key)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn dim_symbols(&self) -> Option<&'static Value> {
        let record = self.instance()?;
        let keys = self.processed_keys();
        let last = *keys.last()?;
        data::dimension_components(record)
            .into_iter()
            .find(|(key, _)| *key == last)
            .and_then(|(_, component)| component.get("symbols")?.as_array()?.first())
    }

    fn processed_symbol(&self) -> Option<String> {
        let record = self.instance()?;
        let keys = self.processed_keys();
        let first = *keys.first()?;
        data::dimension_components(record)
            .into_iter()
            .find(|(key, _)| *key == first)
            .and_then(|(_, component)| data::str_field(component, "symbol"))
            .map(str::to_owned)
    }

    pub(crate) fn generate_id(&self) -> String {
        format!(
            "{}{}",
            self.dimension_name
                .rsplit('_')
                .next()
                .unwrap_or(&self.dimension_name),
            self.power
                .as_ref()
                .map(Power::raw_value)
                .unwrap_or_default()
        )
    }

    fn invert_power(&mut self) {
        match &mut self.power {
            Some(power) => power.update_negative_sign(),
            None => {
                self.power = Some(Power::Number(Number {
                    value: "-1".to_owned(),
                }))
            }
        }
    }

    fn to_mathml(&self, opts: &Opts) -> Vec<MathNode> {
        let fragment = self
            .dim_symbols()
            .and_then(|symbol| data::str_field(symbol, "mathml"));
        let parsed = parse_fragment(fragment);
        let value = if parsed.inner.is_empty() {
            self.processed_symbol().unwrap_or_default()
        } else {
            parsed.inner
        };
        let node = MathNode {
            method: parsed.tag,
            value: Some(value),
            attrs: parsed.attrs,
            children: Vec::new(),
        };
        if let Some(power) = &self.power {
            let mut children = vec![MathNode::mrow(vec![node])];
            children.extend(power.to_mathml(opts));
            return vec![MathNode {
                method: "msup".to_owned(),
                value: None,
                attrs: Vec::new(),
                children,
            }];
        }
        vec![node]
    }

    fn generic_code(
        &self,
        field: &str,
        render: fn(&Power, &Opts) -> String,
        opts: &Opts,
    ) -> String {
        let mut value = self
            .dim_symbols()
            .and_then(|symbol| data::str_field(symbol, field))
            .unwrap_or("")
            .to_owned();
        if let Some(power) = &self.power {
            value = format!("{value}^{}", render(power, opts));
        }
        value
    }

    fn to_latex(&self, opts: &Opts) -> String {
        self.generic_code("latex", Power::to_latex, opts)
    }

    fn to_asciimath(&self, opts: &Opts) -> String {
        self.generic_code("ascii", Power::to_asciimath, opts)
    }

    fn to_unicode(&self, opts: &Opts) -> String {
        self.generic_code("unicode", Power::to_unicode, opts)
    }

    fn to_html(&self, opts: &Opts) -> String {
        let mut value = self
            .dim_symbols()
            .and_then(|symbol| data::str_field(symbol, "html"))
            .unwrap_or("")
            .to_owned();
        if let Some(power) = &self.power {
            value = format!("{value}<sup>{}</sup>", power.to_html(opts));
        }
        value
    }
}

impl Node {
    pub(crate) fn to_latex(&self, opts: &Opts) -> String {
        match self {
            Node::Unit(unit) => unit.to_latex(opts),
            Node::Dimension(dimension) => dimension.to_latex(opts),
            Node::Prefix(prefix) => prefix.to_latex(opts),
            Node::Number(number) => number.to_latex(),
            Node::Fenced(fenced) => fenced.to_latex(opts),
            Node::Extender(extender) => extender.to_latex(opts),
            Node::Sqrt(sqrt) => sqrt.to_latex(opts),
            Node::Formula(formula) => formula.to_latex(opts),
        }
    }

    pub(crate) fn to_asciimath(&self, opts: &Opts) -> String {
        match self {
            Node::Unit(unit) => unit.to_asciimath(opts),
            Node::Dimension(dimension) => dimension.to_asciimath(opts),
            Node::Prefix(prefix) => prefix.to_asciimath(opts),
            Node::Number(number) => number.to_asciimath(),
            Node::Fenced(fenced) => fenced.to_asciimath(opts),
            Node::Extender(extender) => extender.to_asciimath(opts),
            Node::Sqrt(sqrt) => sqrt.to_asciimath(opts),
            Node::Formula(formula) => formula.to_asciimath(opts),
        }
    }

    pub(crate) fn to_html(&self, opts: &Opts) -> String {
        match self {
            Node::Unit(unit) => unit.to_html(opts),
            Node::Dimension(dimension) => dimension.to_html(opts),
            Node::Prefix(prefix) => prefix.to_html(opts),
            Node::Number(number) => number.to_html(),
            Node::Fenced(fenced) => fenced.to_html(opts),
            Node::Extender(extender) => extender.to_html(opts),
            Node::Sqrt(sqrt) => sqrt.to_html(opts),
            Node::Formula(formula) => formula.to_html(opts),
        }
    }

    pub(crate) fn to_unicode(&self, opts: &Opts) -> String {
        match self {
            Node::Unit(unit) => unit.to_unicode(opts),
            Node::Dimension(dimension) => dimension.to_unicode(opts),
            Node::Prefix(prefix) => prefix.to_unicode(opts),
            Node::Number(number) => number.to_unicode(),
            Node::Fenced(fenced) => fenced.to_unicode(opts),
            Node::Extender(extender) => extender.to_unicode(opts),
            Node::Sqrt(sqrt) => sqrt.to_unicode(opts),
            Node::Formula(formula) => formula.to_unicode(opts),
        }
    }

    pub(crate) fn to_mathml(&self, opts: &Opts) -> Vec<MathNode> {
        match self {
            Node::Unit(unit) => unit.to_mathml(opts),
            Node::Dimension(dimension) => dimension.to_mathml(opts),
            Node::Prefix(prefix) => vec![prefix.to_mathml()],
            Node::Number(number) => vec![number.to_mathml()],
            Node::Fenced(fenced) => fenced.to_mathml(opts),
            Node::Extender(extender) => extender.to_mathml(opts),
            Node::Sqrt(sqrt) => sqrt.to_mathml(opts),
            Node::Formula(formula) => formula.to_mathml(opts),
        }
    }
}

impl Formula {
    pub(crate) fn update_options(&self, extras: &RenderExtras, options: &RenderOptions) -> Opts {
        if !self.root {
            return Opts::default();
        }
        Opts {
            multiplier: options
                .multiplier
                .clone()
                .or_else(|| extras.multiplier.clone()),
            explicit_parenthesis: options.explicit_parenthesis.unwrap_or(true),
            value: options.value.clone().or_else(|| extras.value.clone()),
        }
    }

    fn rendered_units(&self) -> Vec<&Unit> {
        fn collect<'a>(node: &'a Node, found: &mut Vec<&'a Unit>) {
            match node {
                Node::Unit(unit) => found.push(unit),
                Node::Formula(formula) => {
                    for child in &formula.value {
                        collect(child, found);
                    }
                }
                Node::Fenced(fenced) => collect(&fenced.value, found),
                Node::Sqrt(sqrt) => {
                    if let Some(inner) = &sqrt.value {
                        collect(inner, found);
                    }
                }
                _ => {}
            }
        }
        let mut found = Vec::new();
        for node in &self.value {
            collect(node, &mut found);
        }
        found
    }

    fn plane_angle_only(&self) -> bool {
        let units = self.rendered_units();
        !units.is_empty()
            && units
                .iter()
                .all(|unit| PLANE_ANGLE_UNIT_IDS.contains(&unit.unit_name.as_str()))
    }

    fn with_quantity_prefix(&self, rendered: String, separator: &str, opts: &Opts) -> String {
        match &opts.value {
            None => rendered,
            Some(quantity) => {
                let separator = if self.plane_angle_only() {
                    ""
                } else {
                    separator
                };
                format!("{quantity}{separator}{rendered}")
            }
        }
    }

    fn quantity_mathml_prefix(&self, opts: &Opts) -> Option<Vec<MathNode>> {
        let quantity = opts.value.as_ref()?;
        let mut nodes = vec![MathNode::mn(quantity.clone())];
        if !self.plane_angle_only() {
            nodes.push(MathNode {
                method: "mspace".to_owned(),
                value: None,
                attrs: vec![("width".to_owned(), "thickmathspace".to_owned())],
                children: Vec::new(),
            });
        }
        Some(nodes)
    }

    pub(crate) fn to_latex(&self, opts: &Opts) -> String {
        let rendered: String = self.value.iter().map(|node| node.to_latex(opts)).collect();
        self.with_quantity_prefix(rendered, " ", opts)
    }

    pub(crate) fn to_asciimath(&self, opts: &Opts) -> String {
        let rendered: String = self
            .value
            .iter()
            .map(|node| node.to_asciimath(opts))
            .collect();
        self.with_quantity_prefix(rendered, " ", opts)
    }

    pub(crate) fn to_html(&self, opts: &Opts) -> String {
        let rendered: String = self.value.iter().map(|node| node.to_html(opts)).collect();
        self.with_quantity_prefix(rendered, "&#xa0;", opts)
    }

    pub(crate) fn to_unicode(&self, opts: &Opts) -> String {
        let rendered: String = self
            .value
            .iter()
            .map(|node| node.to_unicode(opts))
            .collect();
        self.with_quantity_prefix(rendered, " ", opts)
    }

    pub(crate) fn to_mathml(&self, opts: &Opts) -> Vec<MathNode> {
        if self.root {
            let mut children: Vec<MathNode> = self
                .value
                .iter()
                .flat_map(|node| node.to_mathml(opts))
                .collect();
            if let Some(mut prefix) = self.quantity_mathml_prefix(opts) {
                prefix.append(&mut children);
                children = prefix;
            }
            vec![MathNode {
                method: "math".to_owned(),
                value: None,
                attrs: Vec::new(),
                children,
            }]
        } else {
            let mut instances: Vec<Vec<MathNode>> =
                self.value.iter().map(|node| node.to_mathml(opts)).collect();
            if let Some(prefix) = self.quantity_mathml_prefix(opts) {
                if let Some(first) = instances.first_mut() {
                    let mut combined = prefix;
                    combined.append(first);
                    *first = combined;
                }
            }
            instances.into_iter().flatten().collect()
        }
    }

    /// unitsml-ruby `Parser` preprocessing: parse a structural model into a
    /// root formula, apply the exponent rules, and record the source texts.
    pub(crate) fn from_model(model: &Value, text: &str) -> Result<Formula, RenderError> {
        let node = parse_node(model, 0)?;
        let mut value = match node {
            Node::Formula(formula) => formula.value,
            other => vec![other],
        };
        let norm_text = text.replace('\u{2212}', "-");
        update_units_exponents(&mut value, false, false);
        if norm_text.ends_with('-') {
            if let Some(Node::Prefix(prefix)) = value.first_mut() {
                prefix.only_instance = true;
            }
        }
        Ok(Formula {
            value,
            root: true,
            orig_text: text.to_owned(),
            norm_text,
        })
    }
}

fn parse_node(value: &Value, depth: usize) -> Result<Node, RenderError> {
    if depth >= 256 {
        return Err(RenderError::InvalidModel(
            "model nesting exceeds 256 levels".to_owned(),
        ));
    }
    let object = value
        .as_object()
        .ok_or_else(|| RenderError::InvalidModel("model node is not an object".to_owned()))?;
    if object.contains_key("unitName") {
        let unit_name = data::str_field(value, "unitName")
            .ok_or_else(|| RenderError::InvalidModel("unitName must be a string".to_owned()))?
            .to_owned();
        let power = value
            .get("powerNumerator")
            .filter(|power| !power.is_null())
            .map(|power| parse_power(power, depth + 1))
            .transpose()?;
        let prefix = value
            .get("prefix")
            .filter(|prefix| !prefix.is_null())
            .map(parse_prefix)
            .transpose()?;
        return Ok(Node::Unit(Unit {
            unit_name,
            power,
            prefix,
        }));
    }
    if object.contains_key("dimensionName") {
        let dimension_name = data::str_field(value, "dimensionName")
            .ok_or_else(|| RenderError::InvalidModel("dimensionName must be a string".to_owned()))?
            .to_owned();
        let power = value
            .get("powerNumerator")
            .filter(|power| !power.is_null())
            .map(|power| parse_power(power, depth + 1))
            .transpose()?;
        return Ok(Node::Dimension(Dimension {
            dimension_name,
            power,
        }));
    }
    if object.contains_key("open") && object.contains_key("close") {
        let open = data::str_field(value, "open")
            .ok_or_else(|| RenderError::InvalidModel("open must be a string".to_owned()))?
            .to_owned();
        let close = data::str_field(value, "close")
            .ok_or_else(|| RenderError::InvalidModel("close must be a string".to_owned()))?
            .to_owned();
        let inner = parse_node(
            value
                .get("value")
                .ok_or_else(|| RenderError::InvalidModel("fenced node has no value".to_owned()))?,
            depth + 1,
        )?;
        return Ok(Node::Fenced(Fenced {
            open,
            value: Box::new(inner),
            close,
        }));
    }
    if object.contains_key("prefixName") {
        let prefix_name = data::str_field(value, "prefixName")
            .ok_or_else(|| RenderError::InvalidModel("prefixName must be a string".to_owned()))?
            .to_owned();
        let only_instance = value
            .get("onlyInstance")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        return Ok(Node::Prefix(Prefix {
            prefix_name,
            only_instance,
        }));
    }
    if object.contains_key("text") {
        let symbol = data::str_field(value, "text")
            .ok_or_else(|| RenderError::InvalidModel("text must be a string".to_owned()))?
            .to_owned();
        return Ok(Node::Extender(Extender { symbol }));
    }
    if let Some(inner) = value.get("value") {
        return match inner {
            Value::Array(items) => {
                let children = items
                    .iter()
                    .map(|item| parse_node(item, depth + 1))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Node::Formula(Formula {
                    value: children,
                    root: false,
                    orig_text: String::new(),
                    norm_text: String::new(),
                }))
            }
            Value::Object(_) => Ok(Node::Sqrt(Sqrt {
                value: Some(Box::new(parse_node(inner, depth + 1)?)),
            })),
            Value::String(text) => Ok(Node::Number(Number {
                value: text.clone(),
            })),
            Value::Number(number) => Ok(Node::Number(Number {
                value: number.to_string(),
            })),
            _ => Err(RenderError::InvalidModel(
                "model value must be an array, object, or number".to_owned(),
            )),
        };
    }
    Err(RenderError::InvalidModel(
        "unrecognized model node".to_owned(),
    ))
}

fn parse_power(value: &Value, depth: usize) -> Result<Power, RenderError> {
    match value {
        Value::String(text) => Ok(Power::Number(Number {
            value: text.clone(),
        })),
        Value::Number(number) => Ok(Power::Number(Number {
            value: number.to_string(),
        })),
        _ => match parse_node(value, depth)? {
            Node::Number(number) => Ok(Power::Number(number)),
            Node::Fenced(fenced) => Ok(Power::Fenced(fenced)),
            _ => Err(RenderError::InvalidModel(
                "powerNumerator must be a number or fenced number".to_owned(),
            )),
        },
    }
}

fn parse_prefix(value: &Value) -> Result<Prefix, RenderError> {
    let prefix_name = data::str_field(value, "prefixName")
        .ok_or_else(|| RenderError::InvalidModel("prefixName must be a string".to_owned()))?
        .to_owned();
    let only_instance = value
        .get("onlyInstance")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok(Prefix {
        prefix_name,
        only_instance,
    })
}

/// unitsml-ruby `Parser#update_units_exponents`: sqrt -> 0.5 powers, "/" and
/// "//" invert the following exponents.
fn update_units_exponents(array: &mut [Node], inverse: bool, sqrt: bool) {
    let mut inverse = inverse;
    for node in array.iter_mut() {
        if let Node::Sqrt(sqrt_node) = node {
            if let Some(inner) = sqrt_node.value.as_deref_mut() {
                if matches!(&*inner, Node::Unit(_)) {
                    if let Node::Unit(unit) = &mut *inner {
                        unit.power = Some(Power::Number(Number {
                            value: "0.5".to_owned(),
                        }));
                    }
                } else {
                    update_units_exponents(std::slice::from_mut(&mut *inner), inverse, true);
                }
                apply_exponent_rules(&mut *inner, &mut inverse, sqrt);
            }
            continue;
        }
        apply_exponent_rules(node, &mut inverse, sqrt);
    }
}

fn apply_exponent_rules(node: &mut Node, inverse: &mut bool, sqrt: bool) {
    match node {
        Node::Unit(unit) => {
            if sqrt {
                unit.power = Some(Power::Number(Number {
                    value: "0.5".to_owned(),
                }));
            } else if *inverse {
                unit.invert_power();
            }
        }
        Node::Dimension(dimension) => {
            if sqrt {
                dimension.power = Some(Power::Number(Number {
                    value: "0.5".to_owned(),
                }));
            } else if *inverse {
                dimension.invert_power();
            }
        }
        Node::Extender(extender) => {
            if extender.symbol == "/" || extender.symbol == "//" {
                *inverse = !*inverse;
            }
        }
        Node::Formula(formula) => {
            update_units_exponents(&mut formula.value, *inverse, false);
        }
        Node::Fenced(fenced) => {
            update_units_exponents(std::slice::from_mut(&mut *fenced.value), *inverse, sqrt);
        }
        _ => {}
    }
}

fn parse_float_prefix(text: &str) -> f64 {
    let trimmed = text.trim_start();
    let bytes = trimmed.as_bytes();
    let mut end = 0;
    if bytes.first().is_some_and(|b| *b == b'+' || *b == b'-') {
        end = 1;
    }
    let mut digits = false;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
        digits = true;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        end += 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
            digits = true;
        }
    }
    if digits && end < bytes.len() && (bytes[end] == b'e' || bytes[end] == b'E') {
        let mut exp_end = end + 1;
        if exp_end < bytes.len() && (bytes[exp_end] == b'+' || bytes[exp_end] == b'-') {
            exp_end += 1;
        }
        let exp_digits = exp_end;
        while exp_end < bytes.len() && bytes[exp_end].is_ascii_digit() {
            exp_end += 1;
        }
        if exp_end > exp_digits {
            end = exp_end;
        }
    }
    if !digits {
        return f64::NAN;
    }
    trimmed[..end].parse::<f64>().unwrap_or(f64::NAN)
}

fn parse_int_prefix(text: &str) -> Option<i64> {
    let trimmed = text.trim_start();
    let bytes = trimmed.as_bytes();
    let mut end = 0;
    if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
        end += 1;
    }
    let digits_start = end;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == digits_start {
        return None;
    }
    trimmed[..end].parse::<i64>().ok()
}
