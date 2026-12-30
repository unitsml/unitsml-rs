//! The UnitsML MathML node tree and its serialization through the plurimath
//! mml-rs v4 model stack (the Rust port of the `mml` gem unitsml-ruby builds
//! its documents with). No MathML text is assembled by hand here.

use super::model::{Formula, Opts};
use super::{RenderError, RenderExtras, RenderOptions};
use mml_rs::v4::models::{
    ContentToken, Mml_V4_Math, Mml_V4_Mfrac, Mml_V4_Mi, Mml_V4_Mn, Mml_V4_Mo, Mml_V4_Mrow,
    Mml_V4_Mspace, Mml_V4_Msqrt, Mml_V4_Msub, Mml_V4_Msup, Mml_V4_Mtext, NeutralHash, Presence,
};

/// The semantic MathML node tree `Formula#to_mathml` builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MathNode {
    pub method: String,
    pub value: Option<String>,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<MathNode>,
}

impl MathNode {
    pub(crate) fn mi(value: String) -> Self {
        Self {
            method: "mi".to_owned(),
            value: Some(value),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    pub(crate) fn mo(value: String) -> Self {
        Self {
            method: "mo".to_owned(),
            value: Some(value),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    pub(crate) fn mn(value: String) -> Self {
        Self {
            method: "mn".to_owned(),
            value: Some(value),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    pub(crate) fn mrow(children: Vec<MathNode>) -> Self {
        Self {
            method: "mrow".to_owned(),
            value: None,
            attrs: Vec::new(),
            children,
        }
    }
}

/// `Utility.string_to_html_entity` — hexadecimal numeric references.
pub(crate) fn string_to_html_entity(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let code = ch as u32;
        if ch == '&' {
            out.push_str("&amp;");
        } else if ch == '<' {
            out.push_str("&lt;");
        } else if ch == '>' {
            out.push_str("&gt;");
        } else if code > 127 || ch == '\u{2212}' || ch == '\u{22c5}' {
            out.push_str(&format!("&#x{code:x};"));
        } else {
            out.push(ch);
        }
    }
    out
}

/// lutaml escapes non-ASCII as lowercase hex entities when serializing the
/// mml fragments — mirror it on stored symbol content.
pub(crate) fn escape_non_ascii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if (ch as u32) > 0x7f {
            out.push_str(&format!("&#x{:x};", ch as u32));
        } else {
            out.push(ch);
        }
    }
    out
}

/// The named entities the UnitsDB symbol fields use; unknown names stay
/// verbatim.
fn named_entity(name: &str) -> Option<char> {
    match name {
        "micro" => Some('µ'),
        "nbsp" => Some(' '),
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => None,
    }
}

fn decode_numeric_entities(input: &str, hex: bool) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '&' && i + 2 < chars.len() && chars[i + 1] == '#' {
            let mut j = i + 2;
            if hex && j < chars.len() && chars[j] == 'x' {
                j += 1;
                let start = j;
                while j < chars.len() && chars[j].is_ascii_hexdigit() {
                    j += 1;
                }
                if j > start && j < chars.len() && chars[j] == ';' {
                    let digits: String = chars[start..j].iter().collect();
                    if let Some(ch) = u32::from_str_radix(&digits, 16)
                        .ok()
                        .and_then(char::from_u32)
                    {
                        out.push(ch);
                        i = j + 1;
                        continue;
                    }
                }
            } else if !hex && j < chars.len() && chars[j].is_ascii_digit() {
                let start = j;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
                if j < chars.len() && chars[j] == ';' {
                    let digits: String = chars[start..j].iter().collect();
                    if let Some(ch) = digits.parse::<u32>().ok().and_then(char::from_u32) {
                        out.push(ch);
                        i = j + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn decode_named_entities(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '&' && i + 1 < chars.len() && chars[i + 1].is_ascii_alphabetic() {
            let mut j = i + 2;
            while j < chars.len() && chars[j].is_ascii_alphanumeric() {
                j += 1;
            }
            if j < chars.len() && chars[j] == ';' {
                let name: String = chars[i + 1..j].iter().collect();
                if let Some(ch) = named_entity(&name) {
                    out.push(ch);
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub(crate) fn html_entity_to_unicode(input: &str) -> String {
    let hex = decode_numeric_entities(input, true);
    let decimal = decode_numeric_entities(&hex, false);
    decode_named_entities(&decimal)
}

pub(crate) struct Fragment {
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub inner: String,
}

fn name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == ':' || ch == '-'
}

fn word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// The stored fragments' `name="value"` attributes, scanned without
/// backtracking.
fn parse_attrs(input: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = input.chars().collect();
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && !name_char(chars[i]) {
            i += 1;
        }
        let start = i;
        while i < chars.len() && name_char(chars[i]) {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect();
        if i >= chars.len() || chars[i] != '=' {
            continue;
        }
        i += 1;
        if i >= chars.len() {
            continue;
        }
        let quote = chars[i];
        if quote != '"' && quote != '\'' {
            continue;
        }
        let Some(offset) = chars[i + 1..].iter().position(|ch| *ch == quote) else {
            break;
        };
        let value: String = chars[i + 1..i + 1 + offset].iter().collect();
        if let Some(existing) = attrs.iter_mut().find(|(key, _)| *key == name) {
            existing.1 = value;
        } else {
            attrs.push((name, value));
        }
        i = i + 1 + offset + 1;
    }
    attrs
}

/// Split a stored symbol fragment `<tag attrs>inner</tag>` into its parts.
pub(crate) fn parse_fragment(fragment: Option<&str>) -> Fragment {
    let plain = |inner: &str| Fragment {
        tag: "mi".to_owned(),
        attrs: Vec::new(),
        inner: inner.to_owned(),
    };
    let Some(fragment) = fragment else {
        return plain("");
    };
    let chars: Vec<char> = fragment.chars().collect();
    if chars.first() != Some(&'<') {
        return plain(fragment);
    }
    let mut name_end = 1;
    while name_end < chars.len() && word_char(chars[name_end]) {
        name_end += 1;
    }
    let tag: String = chars[1..name_end].iter().collect();
    if tag.is_empty() {
        return plain(fragment);
    }
    let Some(head_end) = chars
        .iter()
        .enumerate()
        .skip(name_end)
        .find(|(_, ch)| **ch == '>')
        .map(|(index, _)| index)
    else {
        return plain(fragment);
    };
    let tail = format!("</{tag}>");
    if !fragment.ends_with(&tail) {
        return plain(fragment);
    }
    let tail_chars = tail.chars().count();
    if chars.len() < tail_chars {
        return plain(fragment);
    }
    let attr_string: String = chars[name_end..head_end].iter().collect();
    let inner: String = chars[head_end + 1..chars.len() - tail_chars]
        .iter()
        .collect();
    Fragment {
        tag,
        attrs: parse_attrs(&attr_string),
        inner: escape_non_ascii(&inner),
    }
}

enum MmlContent {
    Math(Box<Mml_V4_Math>),
    Mi(Box<Mml_V4_Mi>),
    Mo(Box<Mml_V4_Mo>),
    Mn(Box<Mml_V4_Mn>),
    Mrow(Box<Mml_V4_Mrow>),
    Msup(Box<Mml_V4_Msup>),
    Msub(Box<Mml_V4_Msub>),
    Mspace(Box<Mml_V4_Mspace>),
    Mtext(Box<Mml_V4_Mtext>),
    Msqrt(Box<Mml_V4_Msqrt>),
    Mfrac(Box<Mml_V4_Mfrac>),
}

impl MmlContent {
    fn method(&self) -> &'static str {
        match self {
            MmlContent::Math(_) => "math",
            MmlContent::Mi(_) => "mi",
            MmlContent::Mo(_) => "mo",
            MmlContent::Mn(_) => "mn",
            MmlContent::Mrow(_) => "mrow",
            MmlContent::Msup(_) => "msup",
            MmlContent::Msub(_) => "msub",
            MmlContent::Mspace(_) => "mspace",
            MmlContent::Mtext(_) => "mtext",
            MmlContent::Msqrt(_) => "msqrt",
            MmlContent::Mfrac(_) => "mfrac",
        }
    }
}

fn slot<T>(presence: &mut Presence<Vec<Box<T>>>) -> &mut Vec<Box<T>> {
    if !matches!(presence, Presence::Value(_)) {
        *presence = Presence::Value(Vec::new());
    }
    match presence {
        Presence::Value(list) => list,
        _ => unreachable!(),
    }
}

fn other_attributes(attrs: &[(String, String)], declared: &[&str]) -> Option<NeutralHash> {
    let pairs: Vec<(String, String)> = attrs
        .iter()
        .filter(|(name, _)| !declared.contains(&name.as_str()))
        .cloned()
        .collect();
    if pairs.is_empty() {
        None
    } else {
        Some(NeutralHash::from_string_pairs(pairs))
    }
}

macro_rules! assign_children {
    ($model:expr, $node:expr, $tokens:expr) => {{
        for child in &$node.children {
            let built = build_mathml_node(child)?;
            let attribute = format!("{}_value", built.method());
            let index = match built {
                MmlContent::Mi(value) => {
                    let list = slot(&mut $model.mi_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Mo(value) => {
                    let list = slot(&mut $model.mo_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Mn(value) => {
                    let list = slot(&mut $model.mn_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Mrow(value) => {
                    let list = slot(&mut $model.mrow_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Msup(value) => {
                    let list = slot(&mut $model.msup_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Msub(value) => {
                    let list = slot(&mut $model.msub_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Mspace(value) => {
                    let list = slot(&mut $model.mspace_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Mtext(value) => {
                    let list = slot(&mut $model.mtext_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Msqrt(value) => {
                    let list = slot(&mut $model.msqrt_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Mfrac(value) => {
                    let list = slot(&mut $model.mfrac_value);
                    list.push(value);
                    (list.len() - 1) as u64
                }
                MmlContent::Math(_) => {
                    return Err(RenderError::Mathml(format!(
                        "<{}> cannot contain <math>",
                        $node.method
                    )))
                }
            };
            $tokens.push(ContentToken::Element { attribute, index });
        }
    }};
}

fn no_children(node: &MathNode) -> Result<(), RenderError> {
    if node.children.is_empty() {
        Ok(())
    } else {
        Err(RenderError::Mathml(format!(
            "unitsml/mathml: <{}> has no child element member",
            node.method
        )))
    }
}

fn attr_value(attrs: &[(String, String)], name: &str) -> Option<String> {
    attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

fn content_value(node: &MathNode) -> Option<Presence<Vec<String>>> {
    node.value
        .as_ref()
        .map(|value| Presence::Value(vec![html_entity_to_unicode(value)]))
}

fn build_mathml_node(node: &MathNode) -> Result<MmlContent, RenderError> {
    match node.method.as_str() {
        "math" => {
            let mut model = Mml_V4_Math::default();
            model.display =
                attr_value(&node.attrs, "display").map_or(Presence::Absent, Presence::Value);
            model.mathvariant =
                attr_value(&node.attrs, "mathvariant").map_or(Presence::Absent, Presence::Value);
            model.other_attributes =
                match other_attributes(&node.attrs, &["display", "mathvariant"]) {
                    Some(hash) => Presence::Value(hash),
                    None => Presence::Absent,
                };
            let mut tokens = Vec::new();
            assign_children!(model, node, tokens);
            if !tokens.is_empty() {
                model.__lml_content = Presence::Value(tokens);
            }
            Ok(MmlContent::Math(Box::new(model)))
        }
        "mi" => {
            let mut model = Mml_V4_Mi::default();
            model.value = content_value(node).unwrap_or(Presence::Absent);
            model.mathvariant =
                attr_value(&node.attrs, "mathvariant").map_or(Presence::Absent, Presence::Value);
            model.other_attributes = match other_attributes(&node.attrs, &["mathvariant"]) {
                Some(hash) => Presence::Value(hash),
                None => Presence::Absent,
            };
            no_children(node)?;
            Ok(MmlContent::Mi(Box::new(model)))
        }
        "mo" => {
            let mut model = Mml_V4_Mo::default();
            model.value = content_value(node).unwrap_or(Presence::Absent);
            model.mathvariant =
                attr_value(&node.attrs, "mathvariant").map_or(Presence::Absent, Presence::Value);
            model.rspace =
                attr_value(&node.attrs, "rspace").map_or(Presence::Absent, Presence::Value);
            model.other_attributes = match other_attributes(&node.attrs, &["mathvariant", "rspace"])
            {
                Some(hash) => Presence::Value(hash),
                None => Presence::Absent,
            };
            no_children(node)?;
            Ok(MmlContent::Mo(Box::new(model)))
        }
        "mn" => {
            let mut model = Mml_V4_Mn::default();
            model.value = content_value(node).unwrap_or(Presence::Absent);
            model.mathvariant =
                attr_value(&node.attrs, "mathvariant").map_or(Presence::Absent, Presence::Value);
            model.other_attributes = match other_attributes(&node.attrs, &["mathvariant"]) {
                Some(hash) => Presence::Value(hash),
                None => Presence::Absent,
            };
            no_children(node)?;
            Ok(MmlContent::Mn(Box::new(model)))
        }
        "mrow" => {
            let mut model = Mml_V4_Mrow::default();
            let mut tokens = Vec::new();
            assign_children!(model, node, tokens);
            if !tokens.is_empty() {
                model.__lml_content = Presence::Value(tokens);
            }
            Ok(MmlContent::Mrow(Box::new(model)))
        }
        "msup" => {
            let mut model = Mml_V4_Msup::default();
            let mut tokens = Vec::new();
            assign_children!(model, node, tokens);
            if !tokens.is_empty() {
                model.__lml_content = Presence::Value(tokens);
            }
            Ok(MmlContent::Msup(Box::new(model)))
        }
        "msub" => {
            let mut model = Mml_V4_Msub::default();
            let mut tokens = Vec::new();
            assign_children!(model, node, tokens);
            if !tokens.is_empty() {
                model.__lml_content = Presence::Value(tokens);
            }
            Ok(MmlContent::Msub(Box::new(model)))
        }
        "mspace" => {
            let mut model = Mml_V4_Mspace::default();
            model.width =
                attr_value(&node.attrs, "width").map_or(Presence::Absent, Presence::Value);
            model.other_attributes = match other_attributes(&node.attrs, &["width"]) {
                Some(hash) => Presence::Value(hash),
                None => Presence::Absent,
            };
            no_children(node)?;
            Ok(MmlContent::Mspace(Box::new(model)))
        }
        "mtext" => {
            let mut model = Mml_V4_Mtext::default();
            model.value = content_value(node).unwrap_or(Presence::Absent);
            model.mathvariant =
                attr_value(&node.attrs, "mathvariant").map_or(Presence::Absent, Presence::Value);
            model.other_attributes = match other_attributes(&node.attrs, &["mathvariant"]) {
                Some(hash) => Presence::Value(hash),
                None => Presence::Absent,
            };
            no_children(node)?;
            Ok(MmlContent::Mtext(Box::new(model)))
        }
        "msqrt" => {
            let mut model = Mml_V4_Msqrt::default();
            let mut tokens = Vec::new();
            assign_children!(model, node, tokens);
            if !tokens.is_empty() {
                model.__lml_content = Presence::Value(tokens);
            }
            Ok(MmlContent::Msqrt(Box::new(model)))
        }
        "mfrac" => {
            let mut model = Mml_V4_Mfrac::default();
            let mut tokens = Vec::new();
            assign_children!(model, node, tokens);
            if !tokens.is_empty() {
                model.__lml_content = Presence::Value(tokens);
            }
            Ok(MmlContent::Mfrac(Box::new(model)))
        }
        other => Err(RenderError::Mathml(format!(
            "unitsml/mathml: no generated mml v4 class for <{other}>"
        ))),
    }
}

fn with_display(node: MathNode) -> MathNode {
    if node.method != "math" {
        return MathNode {
            method: "math".to_owned(),
            value: None,
            attrs: vec![("display".to_owned(), "block".to_owned())],
            children: vec![node],
        };
    }
    let mut node = node;
    if !node.attrs.iter().any(|(key, _)| key == "display") {
        node.attrs
            .insert(0, ("display".to_owned(), "block".to_owned()));
    }
    node
}

fn document_node(mut nodes: Vec<MathNode>) -> MathNode {
    if nodes.len() == 1 {
        return with_display(nodes.pop().unwrap());
    }
    MathNode {
        method: "math".to_owned(),
        value: None,
        attrs: vec![("display".to_owned(), "block".to_owned())],
        children: nodes,
    }
}

/// The unitsml-ruby `Formula#to_mathml` string: the root `<math>` document
/// the mml stack writes for the formula's node tree.
pub(crate) fn to_mathml_string(
    formula: &Formula,
    extras: &RenderExtras,
    options: &RenderOptions,
) -> Result<String, RenderError> {
    let opts = formula.update_options(extras, options);
    to_mathml_string_with_opts(formula, &opts)
}

/// `to_mathml_string` with the formula options already resolved at the root.
pub(crate) fn to_mathml_string_with_opts(
    formula: &Formula,
    opts: &Opts,
) -> Result<String, RenderError> {
    let document = document_node(formula.to_mathml(opts));
    match build_mathml_node(&document)? {
        MmlContent::Math(math) => {
            mml_rs::v4::to_xml(&math).map_err(|error| RenderError::Mathml(error.to_string()))
        }
        _ => Err(RenderError::Mathml(
            "the MathML document root is not <math>".to_owned(),
        )),
    }
}
