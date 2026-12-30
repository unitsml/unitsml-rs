//! Renderers for parsed UnitsML expressions: normalized text, UnitsML XML,
//! LaTeX, AsciiMath, HTML, Unicode, and MathML.
//!
//! The renderers are a port of the unitsml-ts implementation (`src/model.ts`,
//! `src/render.ts`, `src/utility.ts`), itself a port of unitsml-ruby's
//! `Formula#to_xml`, `#to_latex`, `#to_asciimath`, `#to_html`, `#to_unicode`
//! and `#to_mathml` (the last through the plurimath `mml` model stack, here
//! `mml-rs`).
//!
//! A caller parses the expression text with the AsciiUnits parser and passes
//! the resulting structural model to [`render_model`]. [`split_input`]
//! performs the unitsml-ruby `Parser` preprocessing (`unitsml(...)` wrapper
//! removal and trailing `key: value` extras).

mod data;
mod mathml;
mod model;
mod xml;

use serde_json::{Map, Value};

/// The output formats a render request can ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderFormat {
    NormText,
    Xml,
    Latex,
    AsciiMath,
    Html,
    Unicode,
    Mathml,
}

impl RenderFormat {
    /// Parse the wire format name (`norm_text`, `xml`, `latex`, `asciimath`,
    /// `html`, `unicode`, `mathml`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "norm_text" => Some(Self::NormText),
            "xml" => Some(Self::Xml),
            "latex" => Some(Self::Latex),
            "asciimath" => Some(Self::AsciiMath),
            "html" => Some(Self::Html),
            "unicode" => Some(Self::Unicode),
            "mathml" => Some(Self::Mathml),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::NormText => "norm_text",
            Self::Xml => "xml",
            Self::Latex => "latex",
            Self::AsciiMath => "asciimath",
            Self::Html => "html",
            Self::Unicode => "unicode",
            Self::Mathml => "mathml",
        }
    }
}

/// The `key: value` extras parsed from a `unitsml(...)` input
/// (`name`, `symbol`, `multiplier`, `value`, `quantity`). `symbol` is
/// accepted and carried for parity with unitsml-ruby, which parses it; the
/// renderers do not read it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderExtras {
    pub name: Option<String>,
    pub symbol: Option<String>,
    pub multiplier: Option<String>,
    pub value: Option<String>,
    pub quantity: Option<String>,
}

/// Caller render options (`multiplier` overrides the product glyph,
/// `explicit_parenthesis` controls fence rendering, `value` overrides the
/// quantity prefix). Unset options fall back to the extras and the
/// unitsml-ruby defaults (parentheses shown).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderOptions {
    pub multiplier: Option<String>,
    pub explicit_parenthesis: Option<bool>,
    pub value: Option<String>,
}

/// A renderer failure: a malformed structural model, missing UnitsDB data, or
/// a MathML serialization refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    InvalidModel(String),
    Data(String),
    Mathml(String),
}

impl RenderError {
    pub fn code(&self) -> &'static str {
        match self {
            RenderError::InvalidModel(_) => "invalid_request",
            RenderError::Data(_) | RenderError::Mathml(_) => "render_error",
        }
    }
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::InvalidModel(detail) => formatter.write_str(detail),
            RenderError::Data(detail) => formatter.write_str(detail),
            RenderError::Mathml(detail) => formatter.write_str(detail),
        }
    }
}

impl std::error::Error for RenderError {}

/// Render a parsed AsciiUnits structural model.
///
/// `model` is the JSON structural model the AsciiUnits parser produces for
/// `text`, the post-extras expression text (see [`split_input`]). The model is
/// parsed into the UnitsML formula tree, exponent rules are applied, and the
/// requested format is rendered. `extras` carries the parsed `key: value`
/// extras and `options` any caller overrides.
pub fn render_model(
    model: &Value,
    text: &str,
    extras: &RenderExtras,
    options: &RenderOptions,
    format: RenderFormat,
) -> Result<String, RenderError> {
    let formula = model::Formula::from_model(model, text)?;
    match format {
        RenderFormat::NormText => Ok(formula.norm_text.clone()),
        RenderFormat::Xml => xml::to_xml(&formula, extras, options),
        RenderFormat::Mathml => mathml::to_mathml_string(&formula, extras, options),
        RenderFormat::Latex
        | RenderFormat::AsciiMath
        | RenderFormat::Html
        | RenderFormat::Unicode => {
            let opts = formula.update_options(extras, options);
            Ok(match format {
                RenderFormat::Latex => formula.to_latex(&opts),
                RenderFormat::AsciiMath => formula.to_asciimath(&opts),
                RenderFormat::Html => formula.to_html(&opts),
                RenderFormat::Unicode => formula.to_unicode(&opts),
                _ => unreachable!(),
            })
        }
    }
}

/// unitsml-ruby `Parser` preprocessing: strip a leading `unitsml(` and one
/// trailing `)`, then split trailing comma-separated `key: value` extras off
/// the expression text.
pub fn split_input(input: &str) -> (String, RenderExtras) {
    let stripped = match input.strip_prefix("unitsml(") {
        Some(rest) => rest.strip_suffix(')').unwrap_or(rest),
        None => input,
    };
    let mut extras = RenderExtras::default();
    if !has_extra_marker(stripped) {
        return (stripped.to_owned(), extras);
    }
    let mut parts = stripped.split(',').map(str::trim);
    let head = parts.next().unwrap_or("").to_owned();
    for part in parts {
        if !has_extra_marker(part) {
            continue;
        }
        let Some((key, value)) = part.split_once(':') else {
            continue;
        };
        let value = value.trim().to_owned();
        let slot = match key {
            "quantity" => &mut extras.quantity,
            "name" => &mut extras.name,
            "symbol" => &mut extras.symbol,
            "multiplier" => &mut extras.multiplier,
            "value" => &mut extras.value,
            _ => continue,
        };
        if slot.is_none() {
            *slot = Some(value);
        }
    }
    (head, extras)
}

fn has_extra_marker(text: &str) -> bool {
    ["quantity", "name", "symbol", "multiplier", "value"]
        .iter()
        .any(|key| {
            let mut rest = text;
            while let Some(index) = rest.find(key) {
                if rest[index + key.len()..].starts_with(':') {
                    return true;
                }
                rest = &rest[index + key.len()..];
            }
            false
        })
}

/// The text the AsciiUnits parser reads: `unitsml-ruby Parser` maps the
/// Unicode minus sign to `-` before parsing and stores that as `normText`.
pub fn normalize_expression(text: &str) -> String {
    text.replace('\u{2212}', "-")
}

pub(crate) fn decode_extras(value: Option<&Value>) -> Result<RenderExtras, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(RenderExtras::default());
    };
    let object = value
        .as_object()
        .ok_or_else(|| "invalid operand.extras".to_owned())?;
    if object
        .keys()
        .any(|key| !["name", "symbol", "multiplier", "value", "quantity"].contains(&key.as_str()))
    {
        return Err("invalid operand.extras".to_owned());
    }
    let field = |key: &str| -> Result<Option<String>, String> {
        match object.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(format!("invalid operand.extras.{key}")),
        }
    };
    Ok(RenderExtras {
        name: field("name")?,
        symbol: field("symbol")?,
        multiplier: field("multiplier")?,
        value: field("value")?,
        quantity: field("quantity")?,
    })
}

pub(crate) fn decode_render_options(value: Option<&Value>) -> Result<RenderOptions, String> {
    let Some(value) = value.filter(|value| !value.is_null()) else {
        return Ok(RenderOptions::default());
    };
    let object: &Map<String, Value> = value
        .as_object()
        .ok_or_else(|| "invalid operand.options".to_owned())?;
    if object
        .keys()
        .any(|key| !["multiplier", "explicit_parenthesis", "value"].contains(&key.as_str()))
    {
        return Err("invalid operand.options".to_owned());
    }
    let text_field = |key: &str| -> Result<Option<String>, String> {
        match object.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(format!("invalid operand.options.{key}")),
        }
    };
    let explicit_parenthesis = match object.get("explicit_parenthesis") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(flag)) => Some(*flag),
        Some(_) => return Err("invalid operand.options.explicit_parenthesis".to_owned()),
    };
    Ok(RenderOptions {
        multiplier: text_field("multiplier")?,
        explicit_parenthesis,
        value: text_field("value")?,
    })
}
