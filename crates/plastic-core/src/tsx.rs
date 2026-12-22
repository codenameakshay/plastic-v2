//! Bundle-compatible literal timeline source and item-level reconciliation.
use crate::color::LutSource;
use crate::model::*;
use crate::time::{FLICKS_PER_SEC, Time};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: &'static str,
    pub line: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub props: Map<String, Value>,
    #[serde(default)]
    pub children: Vec<Element>,
    #[serde(default = "first_line")]
    pub line: usize,
}

fn first_line() -> usize {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tree {
    pub root: Element,
    pub diagnostics: Vec<Diagnostic>,
    #[serde(default, skip_serializing_if = "SourceMetadata::is_empty")]
    pub metadata: SourceMetadata,
    /// File references resolved by the caller in the target project, never by TSX props.
    #[serde(skip)]
    pub resolved_luts: BTreeMap<String, LutSource>,
}

/// Opaque project metadata carried in a versioned source comment when TSX
/// cannot represent an unsupported field as an ordinary attribute.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceMetadata {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unsupported_tracks: BTreeMap<String, BTreeMap<String, Value>>,
}

impl SourceMetadata {
    fn is_empty(&self) -> bool {
        self.unsupported_tracks.is_empty()
    }
}

#[derive(Debug)]
pub struct Applied {
    pub project: Project,
    pub ops: Vec<String>,
    pub conflicts: Vec<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub ingest: Vec<PathBuf>,
    pub pending: usize,
    pub matched: Vec<MatchedGrade>,
    deferred_framing: BTreeMap<String, String>,
}

impl Applied {
    /// Whether check needs to probe this source to calculate its framing.
    pub fn needs_framing_probe(&self, path: &Path) -> bool {
        self.deferred_framing.values().any(|id| {
            self.project.media.get(id).is_some_and(|m| m.path == path)
        })
    }

    /// Finalize framing after the caller replaces provisional media metadata.
    pub fn finish_ingested_framing(&mut self) {
        crate::layout::frame_ingested(&mut self.project, std::mem::take(&mut self.deferred_framing));
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum GradeReference {
    Media { reference: String, at: Option<f64> },
    Timeline { frame: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct GradeMatch {
    pub reference: GradeReference,
    pub strength: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MatchedGrade {
    pub item: String,
    pub distance_before: f64,
    pub distance_after: f64,
}

fn grade_match(value: &Value, dir: &Path) -> Result<GradeMatch> {
    let input = value.as_str().map(|r| json!({"reference":r}));
    let fields = input.as_ref().unwrap_or(value).as_object()
        .context("expected a media name, path, or match object")?;
    for key in fields.keys() {
        if !["reference", "at", "frame", "strength"].contains(&key.as_str()) {
            bail!("unknown field {key}");
        }
    }
    let seconds = |key: &str| -> Result<Option<f64>> {
        fields.get(key).map(|v| v.as_f64().filter(|n| *n >= 0.0)
            .with_context(|| format!("{key} must be nonnegative seconds"))).transpose()
    };
    let strength = fields.get("strength").map(|v| v.as_f64().filter(|n| (0.0..=1.0).contains(n))
        .context("strength must be between 0 and 1")).transpose()?.unwrap_or(1.0) as f32;
    let at = seconds("at")?;
    let reference = match (fields.get("reference"), seconds("frame")?) {
        (Some(v), None) => {
            let name = v.as_str().filter(|s| !s.is_empty()).context("reference must be a nonempty string")?;
            let reference = if is_path(name) { resolve_path(dir, name)?.to_string_lossy().into_owned() } else { name.into() };
            GradeReference::Media { reference, at }
        }
        (None, Some(frame)) if at.is_none() => GradeReference::Timeline { frame },
        _ => bail!("use {{reference, at?}} or {{frame}}, not both"),
    };
    Ok(GradeMatch { reference, strength })
}

/// Accepts source text or the identical tree produced by `parse` / `eval_tree`.
pub trait Source {
    fn into_tree(self) -> Result<Tree>;
}
impl Source for &str {
    fn into_tree(self) -> Result<Tree> {
        parse(self)
    }
}
impl Source for &String {
    fn into_tree(self) -> Result<Tree> {
        parse(self)
    }
}
impl Source for String {
    fn into_tree(self) -> Result<Tree> {
        parse(&self)
    }
}
impl Source for Tree {
    fn into_tree(self) -> Result<Tree> {
        Ok(self)
    }
}
impl Source for &Tree {
    fn into_tree(self) -> Result<Tree> {
        Ok(self.clone())
    }
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    line: usize,
    diagnostics: Vec<Diagnostic>,
    metadata: Option<SourceMetadata>,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }
    fn err<T>(&self, message: &str) -> Result<T> {
        bail!("line {}: {message}", self.line)
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.rest().chars().next()?;
        self.at += c.len_utf8();
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.rest().starts_with(s) {
            for _ in s.chars() {
                self.bump();
            }
            true
        } else {
            false
        }
    }
    fn need(&mut self, s: &str) -> Result<()> {
        if self.eat(s) {
            Ok(())
        } else {
            self.err(&format!("expected {s:?}"))
        }
    }
    fn space(&mut self) -> Result<()> {
        loop {
            while self.rest().starts_with(char::is_whitespace) {
                self.bump();
            }
            if self.eat("//") {
                let start = self.at;
                while !self.rest().is_empty() && !self.rest().starts_with('\n') {
                    self.bump();
                }
                let comment = &self.text[start..self.at];
                if let Some(metadata) = parse_metadata_comment(comment)? {
                    if self.metadata.is_some() {
                        return self.err("duplicate Plastic source metadata comment");
                    }
                    self.metadata = Some(metadata);
                }
            } else if self.eat("/*") {
                while !self.rest().starts_with("*/") {
                    if self.bump().is_none() {
                        return self.err("unterminated comment");
                    }
                }
                self.need("*/")?;
            } else {
                return Ok(());
            }
        }
    }
    fn ident(&mut self) -> Result<String> {
        let start = self.at;
        while self
            .rest()
            .starts_with(|c: char| c.is_ascii_alphanumeric() || "_$-".contains(c))
        {
            self.bump();
        }
        if self.at == start {
            return self.err("expected identifier");
        }
        Ok(self.text[start..self.at].into())
    }
    fn string(&mut self, jsx: bool) -> Result<String> {
        let quote = self.bump().context("expected string")?;
        let mut result = String::new();
        loop {
            let Some(c) = self.bump() else {
                return self.err("unterminated string");
            };
            if c == quote {
                break;
            }
            if c == '\r' && !jsx && quote == '`' {
                if !self.eat("\n") {
                    self.line += 1;
                }
                result.push('\n');
                continue;
            }
            if c != '\\' || jsx {
                result.push(c);
                continue;
            }
            let Some(e) = self.bump() else {
                return self.err("unterminated escape");
            };
            match e {
                'n' => result.push('\n'),
                'r' => result.push('\r'),
                't' => result.push('\t'),
                'b' => result.push('\u{8}'),
                'f' => result.push('\u{c}'),
                'v' => result.push('\u{b}'),
                '0' => result.push('\0'),
                '\n' => {}
                '\r' => {
                    if !self.eat("\n") {
                        self.line += 1;
                    }
                }
                'u' | 'x' => {
                    let brace = e == 'u' && self.eat("{");
                    let mut hex = String::new();
                    if brace {
                        while !self.rest().starts_with('}') {
                            hex.push(self.bump().context("unterminated unicode escape")?);
                        }
                        self.need("}")?;
                    } else {
                        for _ in 0..if e == 'u' { 4 } else { 2 } {
                            hex.push(self.bump().context("short escape")?);
                        }
                    }
                    let mut n = u32::from_str_radix(&hex, 16)
                        .with_context(|| format!("line {}: invalid escape", self.line))?;
                    if (0xd800..=0xdbff).contains(&n) && self.eat("\\u") {
                        let mut low = String::new();
                        for _ in 0..4 {
                            low.push(self.bump().context("short surrogate")?);
                        }
                        let low = u32::from_str_radix(&low, 16).context("invalid surrogate")?;
                        if !(0xdc00..=0xdfff).contains(&low) {
                            return self.err("invalid surrogate");
                        }
                        n = 0x10000 + ((n - 0xd800) << 10) + low - 0xdc00;
                    }
                    result.push(
                        char::from_u32(n)
                            .with_context(|| format!("line {}: invalid unicode", self.line))?,
                    );
                }
                other => result.push(other),
            }
        }
        Ok(if jsx { entities(&result) } else { result })
    }
    fn literal(&mut self, depth: usize) -> Result<Value> {
        if depth > 128 {
            return self.err("literal nesting exceeds 128");
        }
        self.space()?;
        if self.rest().starts_with(['\'', '"']) {
            return Ok(Value::String(self.string(false)?));
        }
        if self.rest().starts_with('`') {
            // A template literal without substitutions is a plain string (agents write code sources this way).
            let start = self.at;
            let text = self.string(false)?;
            let raw = &self.text[start..self.at];
            if raw
                .match_indices("${")
                .any(|(i, _)| raw[..i].bytes().rev().take_while(|&b| b == b'\\').count().is_multiple_of(2))
            {
                return self.err("template literal substitutions (${...}) are not allowed here; escape them as \\${ or use a double-quoted string");
            }
            return Ok(Value::String(text));
        }
        if self.eat("[") {
            let mut values = Vec::new();
            self.space()?;
            while !self.eat("]") {
                values.push(self.literal(depth + 1)?);
                self.space()?;
                if self.eat("]") {
                    break;
                }
                self.need(",")?;
                self.space()?;
            }
            return Ok(Value::Array(values));
        }
        if self.eat("{") {
            let mut values = Map::new();
            self.space()?;
            while !self.eat("}") {
                let key = if self.eat("[") {
                    self.space()?;
                    if !self.rest().starts_with(['\'', '"']) {
                        return self.err("expected a quoted object key");
                    }
                    let key = self.string(false)?;
                    self.space()?;
                    self.need("]")?;
                    key
                } else if self.rest().starts_with(['\'', '"']) {
                    self.string(false)?
                } else {
                    self.ident()?
                };
                self.space()?;
                self.need(":")?;
                let value = self.literal(depth + 1)?;
                if values.insert(key.clone(), value).is_some() {
                    return self.err(&format!("duplicate key {key}"));
                }
                self.space()?;
                if self.eat("}") {
                    break;
                }
                self.need(",")?;
                self.space()?;
            }
            return Ok(Value::Object(values));
        }
        for (s, v) in [
            ("true", Value::Bool(true)),
            ("false", Value::Bool(false)),
            ("null", Value::Null),
        ] {
            if self.eat(s) {
                return Ok(v);
            }
        }
        let start = self.at;
        self.eat("-");
        self.eat("+");
        while self
            .rest()
            .starts_with(|c: char| c.is_ascii_digit() || ".eE+-".contains(c))
        {
            self.bump();
        }
        let number = &self.text[start..self.at];
        if let Ok(value @ Value::Number(_)) = serde_json::from_str(number) {
            return Ok(value);
        }
        let n: f64 = number.parse().map_err(|_| {
            let found: String = self.text[start..].chars().take(24).collect();
            anyhow::anyhow!("line {}: expected a literal (string, number, array or object), not an expression: found `{found}`", self.line)
        })?;
        serde_json::Number::from_f64(n)
            .map(Value::Number)
            .with_context(|| format!("line {}: non-finite number", self.line))
    }
    fn element(&mut self, depth: usize) -> Result<Element> {
        if depth > 128 {
            return self.err("element nesting exceeds 128");
        }
        self.need("<")?;
        let line = self.line;
        let kind = self.ident()?;
        let mut props = Map::new();
        loop {
            self.space()?;
            if self.eat("/>") {
                return Ok(Element {
                    kind,
                    props,
                    children: vec![],
                    line,
                });
            }
            if self.eat(">") {
                break;
            }
            if kind == "track" && self.eat("{") {
                self.space()?;
                self.need("...")?;
                let Value::Object(attributes) = self.literal(0)? else {
                    return self.err("track spread must be an object literal");
                };
                self.space()?;
                self.need("}")?;
                for (name, value) in attributes {
                    if name != "key" && props.insert(name.clone(), value).is_some() {
                        return self.err(&format!("duplicate attribute {name}"));
                    }
                }
                continue;
            }
            let name = self.ident()?;
            self.space()?;
            let value = if !self.eat("=") {
                Value::Bool(true)
            } else {
                self.space()?;
                if self.eat("{") {
                    let v = self.literal(0)?;
                    self.space()?;
                    self.need("}")?;
                    v
                } else if self.rest().starts_with(['\'', '"']) {
                    let attr_line = self.line;
                    let s = self.string(true)?;
                    if s.contains("\\n") || s.contains("\\u") {
                        self.diagnostics.push(Diagnostic { severity: "warning", line: attr_line, message: format!("literal-escape: {name} keeps backslashes; use braces for JS escapes") });
                    }
                    Value::String(s)
                } else {
                    return self.err("expected quoted attribute or {literal}");
                }
            };
            if name != "key" && props.insert(name.clone(), value).is_some() {
                return self.err(&format!("duplicate attribute {name}"));
            }
        }
        let mut children = Vec::new();
        loop {
            self.space()?;
            if self.eat("</") {
                self.need(&kind)?;
                self.space()?;
                self.need(">")?;
                break;
            }
            if self.eat("{") {
                self.space()?;
                self.need("}")?;
                continue;
            }
            if !self.rest().starts_with('<') {
                return self.err("expected a child element or closing tag");
            }
            children.push(self.element(depth + 1)?);
        }
        Ok(Element {
            kind,
            props,
            children,
            line,
        })
    }
}

fn entities(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';') else {
            break;
        };
        let code = &rest[1..end];
        let c = match code {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => code
                .strip_prefix("#x")
                .and_then(|s| u32::from_str_radix(s, 16).ok())
                .or_else(|| code.strip_prefix('#')?.parse().ok())
                .and_then(char::from_u32),
        };
        if let Some(c) = c {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

pub fn parse(text: &str) -> Result<Tree> {
    let mut p = Parser {
        text,
        at: 0,
        line: 1,
        diagnostics: vec![],
        metadata: None,
    };
    let parsed = (|| -> Result<Element> {
        p.space()?;
        let exported = p.eat("export");
        if exported {
            p.space()?;
            p.need("default")?;
            p.space()?;
        }
        let paren = p.eat("(");
        p.space()?;
        let root = p.element(0)?;
        p.space()?;
        if paren {
            p.need(")")?;
            p.space()?;
        }
        p.eat(";");
        p.space()?;
        if !p.rest().is_empty() {
            return p.err("unexpected trailing source (use --eval for code)");
        }
        Ok(root)
    })();
    let root = match parsed {
        Ok(root) => root,
        Err(e) => {
            error(&mut p.diagnostics, p.line, format!("{e:#}"));
            return Err(SourceError {
                diagnostics: p.diagnostics,
            }
            .into());
        }
    };
    Ok(Tree {
        root,
        diagnostics: p.diagnostics,
        metadata: p.metadata.unwrap_or_default(),
        resolved_luts: BTreeMap::new(),
    })
}

fn parse_metadata_comment(comment: &str) -> Result<Option<SourceMetadata>> {
    let comment = comment.trim_start();
    let Some(versioned) = comment.strip_prefix("plastic:source-metadata:") else {
        return Ok(None);
    };
    let (version, payload) = versioned.split_once(' ').context("missing Plastic source metadata payload")?;
    ensure!(version == "v1", "unsupported Plastic source metadata version {version}");
    Ok(Some(serde_json::from_str(payload).context("invalid Plastic source metadata comment")?))
}

fn source_metadata(text: &str) -> Result<SourceMetadata> {
    let mut metadata = None;
    for line in text.lines() {
        let line = line.trim_start();
        if line.is_empty() {
            continue;
        }
        let Some(comment) = line.strip_prefix("//") else {
            // Metadata is a generated header comment. Do not interpret
            // comment-shaped text inside executable code or template strings.
            break;
        };
        if let Some(parsed) = parse_metadata_comment(comment)? {
            ensure!(metadata.is_none(), "duplicate Plastic source metadata comment");
            metadata = Some(parsed);
        }
    }
    Ok(metadata.unwrap_or_default())
}

pub fn eval_tree(repo_root: &Path, file: Option<&Path>, stdin: Option<&str>) -> Result<Tree> {
    if file.is_some() && stdin.is_some() {
        bail!("line 1: supply a file or stdin, not both");
    }
    let source = if let Some(file) = file {
        std::fs::read_to_string(file).with_context(|| format!("read TSX file {}", file.display()))?
    } else {
        stdin.unwrap_or("").to_owned()
    };
    let metadata = source_metadata(&source)?;
    let mut cmd = Command::new("node");
    cmd.arg(repo_root.join("tools/tsx-eval/eval.mjs"));
    if let Some(file) = file {
        cmd.arg(std::path::absolute(file).context("resolve TSX path")?);
    } else {
        cmd.arg("-");
    }
    let mut child = cmd
        .stdin(if file.is_some() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("line 1: start TSX evaluator")?;
    let input = source.as_bytes().to_vec();
    let pipe = child.stdin.take();
    // Drain both output pipes while feeding potentially large generator source.
    let writer = std::thread::spawn(move || -> std::io::Result<()> {
        if let Some(mut pipe) = pipe {
            pipe.write_all(&input)?;
        }
        Ok(())
    });
    let output = child
        .wait_with_output()
        .context("line 1: wait for TSX evaluator")?;
    let written = writer
        .join()
        .map_err(|_| anyhow::anyhow!("line 1: stdin writer panicked"))?;
    if !output.status.success() {
        bail!(
            "line 1: TSX evaluation failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    written.context("line 1: write evaluator stdin")?;
    let root: Element =
        serde_json::from_slice(&output.stdout).context("line 1: decode evaluated timeline tree")?;
    Ok(Tree {
        root,
        diagnostics: vec![],
        metadata,
        resolved_luts: BTreeMap::new(),
    })
}

const TRACK_ATTRS: &[&str] = &["id", "kind", "name", "visible", "muted", "locked", "solo"];

const LOOK: &[(&str, &str)] = &[
    ("transform", "look.transform"),
    ("stabilize", "look.stabilize"),
    ("autoReframe", "look.auto_reframe"),
    ("crop", "look.crop"),
    ("opacity", "look.opacity"),
    ("borderRadius", "look.radius_px"),
    ("gaussianBlur", "look.blur"),
    ("blendMode", "look.blend"),
    ("nits", "look.nits"),
    ("transitionIn", "look.transition_in"),
    ("transitionOut", "look.transition_out"),
    ("logInput", "look.fx.logInput"),
    ("keyer", "look.fx.keyer"),
    ("mask", "look.fx.mask"),
    ("secondary", "look.fx.secondary"),
    ("denoise", "look.fx.denoise"),
    ("sharpen", "look.fx.sharpen"),
    ("lensCorrection", "look.fx.lensCorrection"),
    ("directionalBlur", "look.fx.directionalBlur"),
    ("cornerPin", "look.fx.cornerPin"),
    ("dropShadow", "look.fx.dropShadow"),
    ("stroke", "look.fx.stroke"),
    ("glow", "look.fx.glow"),
    ("motionBlur", "look.fx.motionBlur"),
    ("deflicker", "look.fx.deflicker"),
    ("faceBlur", "look.fx.faceBlur"),
    ("pin", "look.fx.pin"),
    ("shake", "look.fx.shake"),
    ("echo", "look.fx.echo"),
    ("posterizeTime", "look.fx.posterizeTime"),
    ("tilt", "look.fx.tilt"),
    ("stretch", "look.fx.stretch"),
    ("trackMatte", "look.fx.trackMatte"),
];
/// Audio attributes stored under `gain.fx` with the same names.
const AUDIO_FX: [&str; 8] = ["pan", "eq", "deEsser", "duck", "volumeKeyframes", "reverb", "delay", "lowPassKeyframes"];
/// TSX keyframe property names and their stored names.
const KEY_PROPS: &[(&str, &str)] = &[
    ("gaussianBlur", "gaussian_blur"),
    ("borderRadius", "border_radius"),
    ("maskX", "mask_x"),
    ("maskY", "mask_y"),
    ("maskFeather", "mask_feather"),
    ("directionalBlur", "directional_blur"),
    ("glowIntensity", "glow_intensity"),
    ("shadowOpacity", "shadow_opacity"),
    ("cornerTlX", "corner_tl_x"),
    ("cornerTlY", "corner_tl_y"),
    ("cornerTrX", "corner_tr_x"),
    ("cornerTrY", "corner_tr_y"),
    ("cornerBrX", "corner_br_x"),
    ("cornerBrY", "corner_br_y"),
    ("cornerBlX", "corner_bl_x"),
    ("cornerBlY", "corner_bl_y"),
    ("scaleX", "scale_x"),
    ("scaleY", "scale_y"),
    ("cropLeft", "crop_left"),
    ("cropTop", "crop_top"),
    ("cropRight", "crop_right"),
    ("cropBottom", "crop_bottom"),
    ("maskW", "mask_w"),
    ("maskH", "mask_h"),
    ("maskExpand", "mask_expand"),
    ("tiltX", "tilt_x"),
    ("tiltY", "tilt_y"),
];
const TRANSITIONS: [&str; 2] = ["transitionIn", "transitionOut"];
const TRANSITION_FIELDS: [&str; 5] = ["presetId", "preset", "duration", "direction", "easing"];
const TEXT: &[(&str, &str)] = &[
    ("textContent", "text"),
    ("fontFamily", "style.font_family"),
    ("fontSize", "style.font_size"),
    ("fontWeight", "style.font_weight"),
    ("fontStyle", "style.italic"),
    ("textDecoration", "style.decoration"),
    ("color", "style.color"),
    ("textAlign", "style.align"),
    ("lineHeight", "style.line_height"),
    ("letterSpacing", "style.letter_spacing"),
    ("strokeWidth", "style.stroke_width"),
    ("strokeColor", "style.stroke_color"),
    ("shadowColor", "style.shadow_color"),
    ("shadowBlur", "style.shadow_blur"),
    ("shadowOffsetX", "style.shadow_x"),
    ("shadowOffsetY", "style.shadow_y"),
    ("backgroundColor", "style.background_color"),
    ("backgroundOpacity", "style.background_opacity"),
    ("backgroundPadding", "style.background_padding"),
    ("textLayout", "style.paragraph_width"),
    ("borderColor", "style.border_color"),
    ("borderWidth", "style.border_width"),
    ("textAnimation", "style.animation"),
    ("textAnimationOut", "style.animation_out"),
    ("captionComposition", "style.source_caption_composition"),
];
const SOURCE_MATTES: &[(&str, &str)] = &[
    ("backgroundRemoval", "look.source_mattes.background_removal"),
    ("subjectOcclusion", "look.source_mattes.subject_occlusion"),
];
const CAPTION: &[(&str, &str)] = &[
    ("captionText", "text"),
    ("captionPresetId", "style.preset"),
    ("captionPosition", "style.position"),
    ("captionHighlightColor", "style.highlight"),
    ("transform", "style.transform"),
    ("opacity", "style.opacity"),
    ("blendMode", "style.overrides.blend"),
    ("crop", "style.overrides.crop"),
    ("captionFontSize", "style.overrides.font_size"),
    ("captionFontFamily", "style.overrides.font_family"),
    ("captionFontWeight", "style.overrides.font_weight"),
    ("captionFontStyle", "style.overrides.italic"),
    ("captionTextColor", "style.overrides.text_color"),
    ("captionTextDecoration", "style.overrides.text_decoration"),
    ("captionBackgroundColor", "style.overrides.background_color"),
    (
        "captionBackgroundOpacity",
        "style.overrides.background_opacity",
    ),
    ("captionShadowColor", "style.overrides.shadow_color"),
    ("captionShadowBlur", "style.overrides.shadow_blur"),
    ("captionShadowOffsetX", "style.overrides.shadow_x"),
    ("captionShadowOffsetY", "style.overrides.shadow_y"),
    ("captionLineHeight", "style.overrides.line_height"),
    ("captionOffsetY", "style.overrides.offset_y"),
];

fn get<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |v, k| v.get(k))
}
fn put(v: &mut Value, path: &str, value: Value) {
    if let Some((first, rest)) = path.split_once('.') {
        if !v.is_object() {
            *v = json!({});
        }
        put(&mut v[first], rest, value);
    } else {
        if !v.is_object() {
            *v = json!({});
        }
        v[path] = value;
    }
}
fn merge(v: &mut Value, patch: &Value) {
    if let (Some(v), Some(patch)) = (v.as_object_mut(), patch.as_object()) {
        for (key, value) in patch {
            if let Some(old) = v.get_mut(key) {
                merge(old, value);
            } else {
                v.insert(key.clone(), value.clone());
            }
        }
    } else {
        *v = patch.clone();
    }
}
fn residual(original: &Value, decoded: &Value) -> Option<Value> {
    if original == decoded {
        return None;
    }
    if let (Some(a), Some(b)) = (original.as_object(), decoded.as_object()) {
        let mut out = Map::new();
        for (key, value) in a {
            match b.get(key) {
                Some(decoded_value) => {
                    if let Some(diff) = residual(value, decoded_value) {
                        out.insert(key.clone(), diff);
                    }
                }
                None => {
                    out.insert(key.clone(), value.clone());
                }
            }
        }
        for key in b.keys().filter(|k| !a.contains_key(*k)) {
            out.insert(key.clone(), Value::Null);
        }
        Some(Value::Object(out))
    } else {
        Some(original.clone())
    }
}
fn seconds(v: &Value) -> Value {
    Value::from(source_seconds(Time(v.as_i64().unwrap_or(0))))
}
fn source_seconds(time: Time) -> f64 {
    let mut seconds = time.secs();
    while seconds * FLICKS_PER_SEC as f64 >= i64::MAX as f64 {
        seconds = seconds.next_down();
    }
    while seconds * FLICKS_PER_SEC as f64 <= i64::MIN as f64 {
        seconds = seconds.next_up();
    }
    seconds
}
fn summed_seconds(relative: Time, start: Time) -> Value {
    let flicks = i128::from(relative.0) + i128::from(start.0);
    let seconds = i64::try_from(flicks)
        .map(|flicks| source_seconds(Time(flicks)))
        .unwrap_or(flicks as f64 / FLICKS_PER_SEC as f64);
    Value::from(seconds)
}
fn flicks(v: &Value) -> Result<Value> {
    let n = v.as_f64().context("time must be a number")? * FLICKS_PER_SEC as f64;
    if !n.is_finite() || n <= i64::MIN as f64 || n >= i64::MAX as f64 {
        bail!("time is out of range");
    }
    Ok(Value::from(n.round() as i64))
}
/// Rewrites the flicks at `pointer` as seconds, or seconds as flicks when inward.
fn retime(v: &mut Value, pointer: &str, outward: bool) -> Result<()> {
    if let Some(t) = v.pointer_mut(pointer).filter(|t| !t.is_null()) {
        *t = if outward { seconds(t) } else { flicks(t)? };
    }
    Ok(())
}
/// Keyframe lists: flicks and f32 values in JSON, seconds and short decimals in TSX.
fn keys_out(v: &Value) -> Value {
    let mut out = v.clone();
    for k in out.as_array_mut().into_iter().flatten() {
        k["time"] = seconds(&k["time"]);
        if let Some(value) = k["value"].as_f64() {
            k["value"] = json!((value as f32).to_string().parse::<f64>().unwrap_or(value));
        }
    }
    out
}
fn keys_in(v: &Value) -> Result<Value> {
    let mut out = v.clone();
    for k in out.as_array_mut().context("keyframes must be an array")? {
        ensure!(k.is_object(), "keyframe must be an object");
        ensure!(k.get("easing").or(k.get("ease")).is_none(), "speed and volume keys change linearly and take no easing; add more keys to shape the curve");
        k["time"] = flicks(&k["time"])?;
    }
    Ok(out)
}
/// One `{time, value, easing?}` key to its saved form. `shared` is the track's curve.
fn keyframe_in(key: &mut Value, shared: Option<Easing>) -> Result<()> {
    ensure!(key.is_object(), "keyframe must be an object");
    key["time"] = flicks(&key["time"])?;
    let own = match key.as_object_mut().and_then(|k| k.remove("easing")) {
        None | Some(Value::Null) => None,
        Some(easing) => Some(easing_in(&easing)?),
    };
    if let Some(ease) = own.or(shared) {
        key["ease"] = json!(ease);
    }
    Ok(())
}
fn keyframe_out(key: &mut Value) {
    key["time"] = seconds(&key["time"]);
    if let Some(ease) = key.as_object_mut().and_then(|k| k.remove("ease")) {
        key["easing"] = ease;
    }
}
fn easing_in(v: &Value) -> Result<Easing> {
    v.as_str().context("easing must be a string")?.parse().map_err(anyhow::Error::msg)
}
const GRADE_ATTRS: [&str; 4] = ["colorGrade", "colorGrading", "lutPresetId", "lutIntensity"];
fn renamed(v: &Value, pairs: &[(&str, &str)], outward: bool) -> Value {
    let mut out = v.clone();
    if let Some(obj) = out.as_object_mut() {
        for (a, b) in pairs {
            let (from, to) = if outward { (*a, *b) } else { (*b, *a) };
            if let Some(v) = obj.remove(from) {
                obj.insert(to.into(), v);
            }
        }
    }
    out
}
/// One pro-effect attribute from its TSX spelling (seconds, `colorGrade`) to the saved `look.fx` form.
pub fn effect_in(attr: &str, v: &Value) -> Result<Value> {
    internal(attr, v)
}

/// One saved `look.fx` field in its TSX spelling.
pub fn effect_out(attr: &str, v: &Value) -> Value {
    external(attr, v)
}

fn external(attr: &str, v: &Value) -> Value {
    match attr {
        "transform" => renamed(v, &[("flip_x", "flipX")], true),
        "transitionIn" | "transitionOut" => {
            let mut out = renamed(v, &[("preset", "presetId")], true);
            if let Some(d) = out.get_mut("duration").filter(|v| !v.is_null()) {
                *d = seconds(d);
            }
            out
        }
        "fontStyle" | "captionFontStyle" => {
            Value::from(if v == true { "italic" } else { "normal" })
        }
        "fontWeight" => Value::String(v.to_string()),
        "textLayout" => json!({"mode":"paragraph", "width":v}),
        "mask" | "pin" | "secondary" => {
            let mut out = v.clone();
            for pointer in ["/track/at", "/point/at", "/window/track/at"] {
                let _ = retime(&mut out, pointer, true);
            }
            for path in ["/path", "/window/path"] {
                for key in out.pointer_mut(path).and_then(Value::as_array_mut).into_iter().flatten() {
                    let _ = retime(key, "/time", true);
                }
            }
            if let Some(fields) = out.as_object_mut().filter(|_| attr == "secondary")
                && let Some(work) = fields.remove("grade")
            {
                grade_out(&work, None, fields);
            }
            out
        }
        _ => v.clone(),
    }
}
fn internal(attr: &str, v: &Value) -> Result<Value> {
    Ok(match attr {
        "transform" => {
            ensure!(v.get("flipY").is_none(), "transform.flipY does not exist; use stretch={{{{x:1, y:-1}}}} to flip top to bottom");
            renamed(v, &[("flip_x", "flipX")], false)
        }
        "transitionIn" | "transitionOut" => {
            if v.is_null() {
                return Ok(Value::Null);
            }
            let mut out = renamed(v, &[("preset", "presetId")], false);
            if out.get("preset").is_none() {
                return Ok(Value::Null);
            }
            // Unknown fields are kept in the item's `unsupported` map, so the
            // strict modeled transition receives only its own fields.
            if let Some(fields) = out.as_object_mut() {
                fields.retain(|name, _| ["preset", "duration", "direction", "easing"].contains(&name.as_str()));
            }
            if let Some(d) = out.get_mut("duration").filter(|v| !v.is_null()) {
                *d = flicks(d)?;
            }
            out
        }
        "fontStyle" | "captionFontStyle" => Value::Bool(v.as_str() == Some("italic")),
        "fontWeight" | "captionFontWeight" => match v.as_str() {
            Some("bold") => json!(700),
            Some("normal") => json!(400),
            Some(s) => json!(s.parse::<u16>().context("invalid font weight")?),
            _ => v.clone(),
        },
        "textLayout" => {
            if v["mode"] == "paragraph" {
                v["width"].clone()
            } else {
                Value::Null
            }
        }
        "mask" | "pin" | "secondary" => {
            let mut out = v.clone();
            for pointer in ["/track/at", "/point/at", "/window/track/at"] {
                retime(&mut out, pointer, false)?;
            }
            for path in ["/path", "/window/path"] {
                for key in out.pointer_mut(path).and_then(Value::as_array_mut).into_iter().flatten() {
                    retime(key, "/time", false)?;
                }
            }
            if let Some(fields) = out.as_object_mut().filter(|_| attr == "secondary") {
                // ponytail: secondary LUTs take presets only; add file loading when a grade needs one.
                let (mut work, wheels) = grade_in(fields, |file| bail!("secondary LUT file {file:?} is not supported; use a preset"))?;
                if let Some(w) = wheels {
                    work["wheels"] = w;
                }
                fields.retain(|name, _| !GRADE_ATTRS.contains(&name.as_str()));
                fields.insert("grade".into(), work);
            }
            out
        }
        _ => v.clone(),
    })
}
fn map_out(value: &Value, attrs: &mut Map<String, Value>, pairs: &[(&str, &str)]) {
    for (attr, path) in pairs {
        if let Some(v) = get(value, path).filter(|v| !v.is_null()) {
            attrs.insert((*attr).into(), external(attr, v));
        }
    }
}
fn map_in(
    attrs: &Map<String, Value>,
    value: &mut Value,
    known: &mut BTreeSet<String>,
    pairs: &[(&str, &str)],
) -> Result<()> {
    for (attr, path) in pairs {
        known.insert((*attr).into());
        if let Some(v) = attrs.get(*attr) {
            let mut v = internal(attr, v)?;
            if (*attr == "transform" || *attr == "crop") && !v.is_null() {
                let mut defaults = if *attr == "transform" {
                    serde_json::to_value(Transform::default())?
                } else {
                    serde_json::to_value(Crop::default())?
                };
                merge(&mut defaults, &v);
                v = defaults;
            }
            put(value, path, v);
        }
    }
    Ok(())
}
fn grade_out(work: &Value, wheels: Option<&Value>, attrs: &mut Map<String, Value>) {
    if let Some(sliders) = work.get("sliders") {
        attrs.insert("colorGrading".into(), sliders.clone());
    }
    let mut cg = json!({});
    if let Some(w) = wheels
        .or_else(|| work.get("wheels"))
        .filter(|v| !v.is_null())
    {
        cg["wheels"] =
            json!({"offset":w["offset"], "lift":w["lift"], "gamma":w["gamma"], "gain":w["gain"]});
        cg["saturation"] = w["saturation"].clone();
    }
    if let Some(c) = work.get("curves") {
        cg["curves"] = renamed(
            c,
            &[
                ("hue_vs_sat", "hueVsSat"),
                ("hue_vs_hue", "hueVsHue"),
                ("hue_vs_lum", "hueVsLum"),
                ("lum_vs_sat", "lumVsSat"),
            ],
            true,
        );
    }
    if let Some(l) = work.get("lut") {
        let source = &l["source"];
        if source["kind"] == "preset" {
            cg["lut"] = json!({"preset":source["name"], "intensity":l["intensity"], "stage":l["stage"]});
        } else if let Some(file) = source.get("file") {
            cg["lut"] = json!({"file":file, "intensity":l["intensity"], "stage":l["stage"]});
        }
    }
    if cg.as_object().is_some_and(|o| !o.is_empty()) {
        attrs.insert("colorGrade".into(), cg);
    }
    if let Some(p) = work.get("preset") {
        attrs.insert("lutPresetId".into(), p[0].clone());
        attrs.insert("lutIntensity".into(), p[1].clone());
    }
}
fn grade_in(
    attrs: &Map<String, Value>, lut_file: impl FnOnce(&str) -> Result<LutSource>,
) -> Result<(Value, Option<Value>)> {
    let mut work = json!({});
    if let Some(s) = attrs.get("colorGrading") {
        let s: crate::color::Sliders =
            serde_json::from_value(s.clone()).context("invalid colorGrading")?;
        work["sliders"] = serde_json::to_value(s)?;
    }
    let mut wheels = None;
    if let Some(g) = attrs.get("colorGrade").filter(|g| g.is_object()) {
        if g.get("wheels").is_some() || g.get("saturation").is_some() {
            let mut w = json!({"saturation":g.get("saturation").cloned().unwrap_or(json!(1.0))});
            for name in ["offset", "lift", "gamma", "gain"] {
                let color = &g["wheels"][name];
                w[name] = json!({
                    "r": color["r"].as_f64().unwrap_or(0.0),
                    "g": color["g"].as_f64().unwrap_or(0.0),
                    "b": color["b"].as_f64().unwrap_or(0.0),
                });
                if let Some(y) = color["y"].as_f64() {
                    w[name]["y"] = json!(y);
                }
            }
            wheels = Some(w);
        }
        if let Some(c) = g.get("curves") {
            work["curves"] = renamed(
                c,
                &[
                    ("hue_vs_sat", "hueVsSat"),
                    ("hue_vs_hue", "hueVsHue"),
                    ("hue_vs_lum", "hueVsLum"),
                    ("lum_vs_sat", "lumVsSat"),
                ],
                false,
            );
        }
        if let Some(l) = g.get("lut") {
            let source = if let Some(preset) = l.get("preset") {
                json!({"kind":"preset","name":preset})
            } else if let Some(file) = l.get("file").and_then(Value::as_str) {
                serde_json::to_value(lut_file(file)?)?
            } else {
                bail!("colorGrade.lut needs preset or file");
            };
            work["lut"] = json!({"source":source,"intensity":l.get("intensity").cloned().unwrap_or(json!(1.0)),"stage":l.get("stage").cloned().unwrap_or(json!("look"))});
        }
    }
    if let Some(p) = attrs.get("lutPresetId") {
        work["preset"] = json!([p, attrs.get("lutIntensity").cloned().unwrap_or(json!(1.0))]);
    }
    Ok((work, wheels))
}
fn gain_out(g: &Value, attrs: &mut Map<String, Value>) {
    attrs.insert("volume".into(), g["volume"].clone());
    if let Some(muted) = g.get("muted") {
        attrs.insert("muted".into(), muted.clone());
    }
    for (field, attr) in [("fade_in", "audioFadeIn"), ("fade_out", "audioFadeOut")] {
        if let Some(t) = g.get(field).filter(|v| !v.is_null()) {
            attrs.insert(attr.into(), json!({"duration":seconds(t),"easing":g.get(format!("{field}_easing")).cloned().unwrap_or(json!("ease-in-out"))}));
        }
    }
    for name in AUDIO_FX {
        if let Some(value) = g.get("fx").and_then(|fx| fx.get(name)) {
            attrs.insert(name.into(), if matches!(name, "volumeKeyframes" | "lowPassKeyframes") { keys_out(value) } else { value.clone() });
        }
    }
}
fn gain_in(attrs: &Map<String, Value>) -> Result<Value> {
    let mut g = serde_json::to_value(Gain::UNITY)?;
    if let Some(v) = attrs.get("volume") {
        g["volume"] = v.clone();
    }
    for (field, attr) in [("fade_in", "audioFadeIn"), ("fade_out", "audioFadeOut")] {
        if let Some(f) = attrs.get(attr).filter(|v| !v.is_null()) {
            if let Some(d) = f.get("duration") {
                g[field] = flicks(d)?;
            }
            if let Some(e) = f.get("easing") {
                g[format!("{field}_easing")] = e.clone();
            }
        }
    }
    for name in AUDIO_FX {
        if let Some(value) = attrs.get(name) {
            g["fx"][name] = if matches!(name, "volumeKeyframes" | "lowPassKeyframes") {
                keys_in(value).with_context(|| format!("{name}"))?
            } else {
                value.clone()
            };
        }
    }
    Ok(g)
}
fn words_out(words: &Value, start: Time) -> Value {
    Value::Array(words.as_array().into_iter().flatten().map(|w| json!({
        "word":w["text"],
        "start":summed_seconds(Time(w["start"].as_i64().unwrap_or(0)), start),
        "end":summed_seconds(Time(w["end"].as_i64().unwrap_or(0)), start)
    })).collect())
}
fn words_in(words: &Value, start: Time) -> Result<Value> {
    Ok(Value::Array(words.as_array().into_iter().flatten().map(|w| -> Result<Value> {
        let a = flicks(&w["start"])?; let b = flicks(&w["end"])?;
        Ok(json!({"text":w["word"],"start":a.as_i64().context("word start")?.checked_sub(start.0).context("word start overflow")?,"end":b.as_i64().context("word end")?.checked_sub(start.0).context("word end overflow")?}))
    }).collect::<Result<_>>()?))
}
fn fresh(used: &mut BTreeSet<String>, prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let id = format!(
            "{prefix}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        if used.insert(id.clone()) {
            return id;
        }
    }
}
fn resolve_path(dir: &Path, path: &str) -> Result<PathBuf> {
    let path = if let Some(suffix) = path.strip_prefix("~/") {
        PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?).join(suffix)
    } else {
        let path = PathBuf::from(path);
        if path.is_absolute() {
            path
        } else {
            dir.join(path)
        }
    };
    if path.exists() {
        std::fs::canonicalize(&path).with_context(|| format!("resolve {}", path.display()))
    } else {
        std::path::absolute(path).context("resolve source path")
    }
}

fn shader_template(dir: &Path, template: &str) -> Result<(String, Map<String, Value>)> {
    if let Some(id) = template.strip_prefix("preset:") {
        let preset = crate::shader_presets::get(id).with_context(|| format!("unknown bundled shader preset {id:?}"))?;
        let shader = preset.shader();
        let params = shader_params_out(&shader.params);
        return Ok((shader.source, Map::from_iter([("params".into(), params.clone()), ("defaults".into(), params)])));
    }
    let path = resolve_path(dir, template)?;
    let source = std::fs::read_to_string(&path).with_context(|| format!("read shader {}", path.display()))?;
    let manifest = path.with_file_name("shaders.json");
    let defaults = match std::fs::read_to_string(&manifest) {
        Ok(text) => {
            let metadata: Map<String, Value> = serde_json::from_str(&text)
                .with_context(|| format!("read shader manifest {}", manifest.display()))?;
            let filename = path.file_name().and_then(|s| s.to_str());
            metadata.values().find(|row| filename.is_some() && row.get("file").and_then(Value::as_str) == filename)
                .or_else(|| metadata.get(path.file_stem()?.to_str()?))
                .and_then(Value::as_object).cloned().unwrap_or_default()
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(e) => return Err(e).with_context(|| format!("read shader manifest {}", manifest.display())),
    };
    Ok((source, defaults))
}

pub(crate) fn shader_params_out(params: &BTreeMap<String, Vec<f32>>) -> Value {
    Value::Object(params.iter().map(|(name, values)| {
        (name.clone(), if let [scalar] = values.as_slice() { json!(scalar) } else { json!(values) })
    }).collect())
}

fn shader_props(dir: &Path, value: &Value) -> Result<(ShaderItem, Vec<String>, Map<String, Value>)> {
    let comp = value.as_object().context("shaderComposition must be an object")?;
    let (source, defaults) = if let Some(source) = comp.get("source").and_then(Value::as_str) {
        (source.to_owned(), Map::new())
    } else if let Some(template) = comp.get("template").and_then(Value::as_str) {
        shader_template(dir, template)?
    } else {
        bail!("shaderComposition needs source or template");
    };
    let merge = |key| -> Result<Map<String, Value>> {
        let mut merged = Map::new();
        for values in [defaults.get(key), comp.get(key)].into_iter().flatten() {
            merged.extend(values.as_object().with_context(|| format!("shader {key} must be an object"))?.clone());
        }
        Ok(merged)
    };
    let mut warnings = Vec::new();
    let mut slots = |name: &str, value: &Value| -> Result<Vec<f32>> {
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            bail!("shader param {name:?} must use letters, digits or underscores and cannot start with a digit");
        }
        if name.starts_with("gl_") || [
            "u_input", "u_layer", "u_matte", "u_hasMatte", "u_time", "u_duration", "u_progress", "u_resolution",
            "v_uv", "fragColor", "pl_amount", "pl_region", "pl_input_tex", "pl_samp", "pl_matte_tex",
            "pl_frag", "pl_user", "plastic_effect_main",
        ].contains(&name) {
            bail!("shader param {name:?} is reserved by GLSL or Plastic; rename the param in both params and source");
        }
        let number = |value: &Value| value.as_f64().map(|v| v as f32).filter(|v| v.is_finite())
            .with_context(|| format!("shader param {name:?} must contain only finite numbers"));
        match value.as_array() {
            Some(array) => {
                // The renderer still pads empty legacy vectors and truncates long ones.
                if array.is_empty() || array.len() > 4 {
                    warnings.push(format!("shader param {name:?}: use a number or an array of 2 to 4 numbers; Plastic will read this value as a vec4"));
                }
                array.iter().map(number).collect()
            }
            None => Ok(vec![number(value)?]),
        }
    };
    let params: BTreeMap<_, _> = merge("params")?.iter().map(|(name, value)| {
        Ok((name.clone(), slots(name, value)?))
    }).collect::<Result<_>>()?;
    let mut param_keys = BTreeMap::new();
    for (name, keys) in comp.get("paramKeyframes").map(|keys| keys.as_object().context("shader paramKeyframes must be an object")).transpose()?.into_iter().flatten() {
        ensure!(params.get(name).is_some_and(|v| v.len() == 1), "shader paramKeyframes {name:?} needs a param of the same name that is one number");
        let mut list = keys.clone();
        for key in list.as_array_mut().with_context(|| format!("shader paramKeyframes {name:?} must be an array of {{time, value}}"))? {
            keyframe_in(key, None)?;
        }
        param_keys.insert(name.clone(), serde_json::from_value(list).with_context(|| format!("shader paramKeyframes {name:?}"))?);
    }
    let mut default_values = merge("defaults")?;
    let bundled = comp.get("template").and_then(Value::as_str).is_some_and(|name| name.starts_with("preset:"));
    for (name, value) in &mut default_values {
        let values = slots(name, value)?;
        if params.get(name).map(Vec::len) != Some(values.len()) {
            bail!("shader default {name:?} must match a param of the same name and shape");
        }
        if bundled {
            // A printed preset default crosses the TSX number parser. Keep it
            // in the same f32 representation as the value that Reset applies.
            *value = if value.is_array() { json!(values) } else { json!(values[0]) };
        }
    }
    for key in comp.keys().filter(|key| !["source", "template", "params", "paramKeyframes", "layer", "defaults", "controls", "amount", "fadeIn", "fadeOut", "region"].contains(&key.as_str())) {
        warnings.push(format!("shader field {key:?} does not exist and has no effect; remove it"));
    }
    let (glsl, embedded) = ShaderItem::split_source(&source);
    let mut controls: Map<String, Value> = embedded.into_iter().map(|(name, fields)| {
        Ok((name, serde_json::to_value(fields)?))
    }).collect::<Result<_>>()?;
    controls.extend(merge("controls")?);
    for (name, value) in &controls {
        if !params.contains_key(name) {
            warnings.push(format!("shader-controls: control {name:?} has no matching param; add the param or remove the control"));
            continue;
        }
        let fields = value.as_object().with_context(|| format!("shader control {name:?} must be an object"))?;
        for (key, value) in fields {
            let expected = match key.as_str() {
                "label" if !value.is_string() => "text",
                "min" | "max" if !value.as_f64().is_some_and(f64::is_finite) => "a finite number",
                "step" if !value.as_f64().is_some_and(|step| step.is_finite() && step > 0.0) => "a positive number",
                "format" if !matches!(value.as_str(), Some("percent" | "seconds" | "number" | "color" | "point")) => {
                    "number, percent, seconds, color or point"
                }
                "toggle" if !value.is_boolean() => "true or false",
                "label" | "min" | "max" | "step" | "format" | "toggle" => continue,
                _ => {
                    warnings.push(format!("shader-controls: control {name:?} field {key:?} is not supported; remove it"));
                    continue;
                }
            };
            bail!("shader control {name:?} {key} must be {expected}");
        }
        if let (Some(min), Some(max)) = (fields.get("min").and_then(Value::as_f64), fields.get("max").and_then(Value::as_f64))
            && min > max
        {
            bail!("shader control {name:?} min must be less than or equal to max");
        }
    }
    for name in params.keys().filter(|name| !controls.contains_key(*name)) {
        warnings.push(format!("shader-controls: param {name:?} has no labelled control"));
    }
    let mut range = |name, default, max| -> Result<f32> {
        let Some(value) = comp.get(name) else { return Ok(default) };
        let number = value.as_f64().map(|v| v as f32).filter(|v| v.is_finite())
            .with_context(|| format!("shader {name} must be a finite number"))?;
        if number < 0.0 || number > max {
            warnings.push(if max == 1.0 {
                format!("shader {name}: use a number between 0 and 1; Plastic will clamp this value")
            } else {
                format!("shader {name}: use a non-negative number of seconds; Plastic will ignore this fade")
            });
        }
        Ok(number)
    };
    let region = match comp.get("region").map(Value::as_str) {
        None | Some(Some("all")) => ShaderRegion::All,
        Some(Some("subject")) => ShaderRegion::Subject,
        Some(Some("background")) => ShaderRegion::Background,
        _ => bail!("shader region must be all, subject or background"),
    };
    let controls = controls.into_iter().filter(|(name, _)| params.contains_key(name))
        .map(|(name, fields)| Ok((name, serde_json::from_value(fields)?)))
        .collect::<Result<_>>()?;
    let mut projection = Map::new();
    if let Some(template) = comp.get("template") {
        projection.insert("template".into(), template.clone());
    }
    if !default_values.is_empty() {
        projection.insert("defaults".into(), Value::Object(default_values));
    }
    Ok((ShaderItem {
        source: glsl.to_owned(), params, region,
        amount: range("amount", 1.0, 1.0)?,
        fade_in: range("fadeIn", 0.0, f32::MAX)?,
        fade_out: range("fadeOut", 0.0, f32::MAX)?,
        param_keys,
        layer: comp.get("layer").filter(|v| !v.is_null()).map(|v| v.as_str().map(str::to_owned).context("shader layer must be the id of an item")).transpose()?,
    }.with_controls(controls), warnings, projection))
}

/// Read the literal shader element in the CLI's preset documentation.
pub fn shader_from_preset_doc(text: &str) -> Result<ShaderItem> {
    let (_, code) = text.split_once("```tsx\n").context("preset needs a TSX block")?;
    let (code, _) = code.split_once("\n```").context("preset TSX block is not closed")?;
    let preset = parse(code)?;
    anyhow::ensure!(preset.root.kind == "shader", "preset must contain one shader");
    let composition = preset.root.props.get("shaderComposition").context("preset has no shader composition")?;
    anyhow::ensure!(composition.get("source").is_some(), "preset must contain inline shader source");
    Ok(shader_props(Path::new("."), composition)?.0)
}
/// Plain media id when the asset has no offset, loop or matte, else `{ src, in?, loop?, matte? }`.
fn assets_out(assets: &BTreeMap<String, AssetRef>) -> Value {
    let map: Map<String, Value> = assets
        .iter()
        .map(|(name, a)| {
            let value = if a.offset() == 0.0 && !a.looping() && !a.matte() {
                json!(a.media())
            } else {
                let mut o = Map::new();
                o.insert("src".into(), json!(a.media()));
                if a.offset() != 0.0 {
                    o.insert("in".into(), json!(a.offset()));
                }
                if a.looping() {
                    o.insert("loop".into(), json!(true));
                }
                if a.matte() {
                    o.insert("matte".into(), json!(true));
                }
                Value::Object(o)
            };
            (name.clone(), value)
        })
        .collect();
    Value::Object(map)
}

fn is_path(s: &str) -> bool {
    s.starts_with('/') || s.starts_with("./") || s.starts_with("../") || s.starts_with("~/")
}

fn named_media(media: &BTreeMap<String, Media>, src: &str) -> Result<Option<String>> {
    let matches: Vec<_> = media.iter().filter(|(_, m)| m.name == src).collect();
    let matches = if matches.is_empty() {
        media
            .iter()
            .filter(|(_, m)| Path::new(&m.name).file_stem().and_then(|s| s.to_str()) == Some(src))
            .collect::<Vec<_>>()
    } else {
        matches
    };
    match matches.as_slice() {
        [(id, _)] => Ok(Some((*id).clone())),
        [] => Ok(None),
        _ => bail!("ambiguous media {src:?}; use its id"),
    }
}

struct Decode<'a> {
    project: Project,
    references: &'a BTreeMap<String, Media>,
    dir: &'a Path,
    used: BTreeSet<String>,
    ingest: Vec<PathBuf>,
}
impl Decode<'_> {
    fn decode_shader(&self, id: &str, composition: &Value) -> Result<(ShaderItem, Vec<String>, Map<String, Value>)> {
        let Some(template) = composition.get("template") else {
            return shader_props(self.dir, composition);
        };
        let name = template.as_str().filter(|s| !s.is_empty()).context("shader template must name a file or bundled preset")?;
        let mut resolved = composition.clone();
        let fields = resolved.as_object_mut().context("shaderComposition must be an object")?;
        let source_override = fields.remove("source");
        let controls_override = fields.remove("controls");
        if !name.starts_with("preset:") && !resolve_path(self.dir, name)?.exists()
            && let Some(item) = self.project.tracks.iter().flat_map(|track| &track.items).find(|item| item.id == id)
            && item.unsupported.get("shaderComposition").and_then(|value| value.get("template")) == Some(template)
            && let Content::Shader(shader) = &item.content
            && fields.get("params").cloned().unwrap_or_else(|| json!({})) == shader_params_out(&shader.params)
        {
            fields.insert("source".into(), json!(shader.source));
        }
        let (shader, mut warnings, projection) = shader_props(self.dir, &resolved)?;
        let (source, controls) = shader.source_and_controls();
        if source_override.is_some_and(|v| v.as_str() != Some(source))
            || controls_override.is_some_and(|v| v != json!(controls))
        {
            warnings.push(format!("shader template {name:?} supplies source and controls; edit its params instead"));
        }
        Ok((shader, warnings, projection))
    }

    fn media_ref(&mut self, src: &str, tag: &str, end: Time) -> Result<String> {
        if self.references.contains_key(src) {
            return Ok(src.into());
        }
        if !is_path(src)
            && let Some(id) = named_media(self.references, src)?
        {
            return Ok(id);
        }
        if self.project.media.contains_key(src) {
            return Ok(src.into());
        }
        if is_path(src) {
            let path = resolve_path(self.dir, src)?;
            if !path.is_file() {
                bail!("media path does not exist: {}", path.display());
            }
            if let Some(id) = self.project.media.iter().find_map(|(id, m)| {
                (resolve_path(self.dir, &m.path.to_string_lossy()).ok().as_ref() == Some(&path))
                    .then(|| id.clone())
            }) {
                if self.ingest.contains(&path)
                    && let Some(media) = self.project.media.get_mut(&id)
                {
                    let (width, height) = (self.project.canvas.width, self.project.canvas.height);
                    let upgrade = match (&mut media.kind, tag) {
                        (MediaKind::Image { .. }, "clip") => Some(MediaKind::Video {
                            width,
                            height,
                            duration: end,
                            has_audio: true,
                        }),
                        (MediaKind::Image { .. }, "audio") => {
                            Some(MediaKind::Audio { duration: end })
                        }
                        (MediaKind::Audio { duration }, "clip") => Some(MediaKind::Video {
                            width,
                            height,
                            duration: (*duration).max(end),
                            has_audio: true,
                        }),
                        (MediaKind::Video { duration, .. }, "clip" | "audio")
                        | (MediaKind::Audio { duration }, "audio") => {
                            *duration = (*duration).max(end);
                            None
                        }
                        _ => None,
                    };
                    if let Some(kind) = upgrade {
                        media.kind = kind;
                    }
                }
                return Ok(id);
            }
            if !self.ingest.contains(&path) {
                self.ingest.push(path.clone());
            }
            let id = fresh(&mut self.used, "ingest");
            let kind = match tag {
                "clip" => MediaKind::Video {
                    width: self.project.canvas.width,
                    height: self.project.canvas.height,
                    duration: end,
                    has_audio: true,
                },
                "audio" => MediaKind::Audio { duration: end },
                "image" => MediaKind::Image {
                    width: self.project.canvas.width,
                    height: self.project.canvas.height,
                },
                _ => bail!("src path is not supported on <{tag}>"),
            };
            self.project.media.insert(
                id.clone(),
                Media {
                    name: path
                        .file_name()
                        .context("source has no filename")?
                        .to_string_lossy()
                        .into_owned(),
                    path,
                    kind,
                },
            );
            return Ok(id);
        }
        named_media(&self.project.media, src)?.with_context(|| format!("unknown media {src:?}"))
    }
    fn code_media(&mut self, attrs: &Map<String, Value>, id: &str) -> Result<String> {
        // An explicit media reference is an identity for source-only code items;
        // do not replace a nonblank referenced graphic with a blank composition.
        if !attrs.contains_key("codeComposition")
            && let Some(src) = attrs.get("src").and_then(Value::as_str)
        {
            let media = self.media_ref(src, "code", Time::ZERO)?;
            if self
                .project
                .media
                .get(&media)
                .is_some_and(|m| matches!(&m.kind, MediaKind::Code { .. }))
            {
                return Ok(media);
            }
        }
        let comp = attrs.get("codeComposition").cloned().unwrap_or(json!({"source":"","width":self.project.canvas.width,"height":self.project.canvas.height}));
        let (source, template_size) = if let Some(template) = comp.get("template") {
            let template = template.as_str().filter(|s| !s.is_empty()).context("code template must name a file")?;
            let props = comp.get("props").cloned().unwrap_or_else(|| json!({}));
            ensure!(props.is_object(), "props for code template {template:?} must be an object");
            let path = resolve_path(self.dir, template)?;
            match std::fs::read_to_string(&path) {
                Ok(raw) => {
                    let size = raw.lines().find_map(|line| {
                        let (w, h) = line.trim().strip_prefix("//")?.trim_start()
                            .strip_prefix("size:")?.split_once('x')?;
                        Some((w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?))
                    });
                    (raw.replace("__PROPS__", &props.to_string()), size)
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    let stored = self.project.tracks.iter().flat_map(|t| &t.items)
                        .find(|item| item.id == id
                            && item.unsupported.get("codeComposition") == Some(&json!({"template":template,"props":props})));
                    let media = stored.and_then(|item| match &item.content {
                        Content::Code { media, .. } => self.project.media.get(media),
                        _ => None,
                    });
                    match media.map(|m| &m.kind) {
                        Some(MediaKind::Code { source, width, height, .. }) => (source.clone(), Some((*width, *height))),
                        _ => return Err(err).with_context(|| format!("read code template {}", path.display())),
                    }
                }
                Err(err) => return Err(err).with_context(|| format!("read code template {}", path.display())),
            }
        } else if let Some(source) = comp.get("source").and_then(Value::as_str) {
            (source.to_owned(), None)
        } else {
            bail!("codeComposition needs source or template");
        };
        let mut assets = BTreeMap::new();
        if let Some(obj) = comp.get("assets").and_then(Value::as_object) {
            for (name, value) in obj {
                let src = value
                    .as_str()
                    .or_else(|| value.get("src").and_then(Value::as_str))
                    .or_else(|| value.get("mediaItemId").and_then(Value::as_str))
                    .or_else(|| value.get("media").and_then(Value::as_str))
                    .with_context(|| format!("code asset {name} needs a media id: write `{name}: \"<media id>\"` or `{name}: {{src: \"<media id>\", in: 0, loop: false}}`"))?;
                let offset = value.get("in").map_or(Ok(0.0), |v| v.as_f64().context("code asset `in` must be a number"))?;
                if !offset.is_finite() || offset < 0.0 {
                    bail!("code asset {name}: `in` must be a non-negative number of seconds");
                }
                let looping = value.get("loop").map_or(Ok(false), |v| v.as_bool().context("code asset `loop` must be a boolean"))?;
                let matte = value.get("matte").map_or(Ok(false), |v| v.as_bool().context("code asset `matte` must be a boolean"))?;
                let media = self.media_ref(src, "image", Time::ZERO)?;
                assets.insert(name.clone(), AssetRef::new(media, offset, looping).with_matte(matte));
            }
        }
        let dim = |key: &str, default: u32| -> Result<u32> {
            match comp.get(key) {
                Some(v) => u32::try_from(v.as_u64().filter(|&n| n > 0).context("code size must be a positive integer")?)
                    .context("code size out of range"),
                None => {
                    ensure!(default > 0, "code size must be a positive integer");
                    Ok(default)
                }
            }
        };
        let (width, height) = template_size.unwrap_or((self.project.canvas.width, self.project.canvas.height));
        let kind = MediaKind::Code {
            source,
            width: dim("width", width)?,
            height: dim("height", height)?,
            assets,
        };
        if let Some(src) = attrs.get("src").and_then(Value::as_str) {
            let media = self.media_ref(src, "code", Time::ZERO)?;
            if self
                .project
                .media
                .get(&media)
                .is_some_and(|m| m.kind == kind)
            {
                return Ok(media);
            }
        }
        if let Some((media, _)) = self.project.media.iter().find(|(_, m)| m.kind == kind) {
            return Ok(media.clone());
        }
        let media = fresh(&mut self.used, "code");
        self.project.media.insert(
            media.clone(),
            Media {
                name: format!("{id}.tsx"),
                path: PathBuf::new(),
                kind,
            },
        );
        Ok(media)
    }
    fn item(
        &mut self, el: &Element, diagnostics: &mut Vec<Diagnostic>,
        lut_file: impl FnOnce(&str) -> Result<LutSource>,
    ) -> Result<Item> {
        let a = &el.props;
        if !el.children.is_empty() {
            bail!("item elements cannot have children");
        }
        if a.get("src").is_some_and(|src| !src.is_string()) {
            bail!("src must be a string");
        }
        let id = match a.get("id") {
            Some(v) => v
                .as_str()
                .filter(|s| !s.is_empty())
                .context("id must be a nonempty string")?
                .to_string(),
            None => fresh(&mut self.used, "item"),
        };
        // Seconds written as `439/24` rounded to 6 decimals land a few flicks past the frame, so the item would
        // still draw there. Snap to the frame when within a microsecond.
        let raw_start: Time = serde_json::from_value(flicks(a.get("start").context("start is required")?)?)?;
        let raw_end: Time = serde_json::from_value(flicks(a.get("end").context("end is required")?)?)?;
        if raw_start < Time::ZERO || raw_end <= raw_start {
            bail!("start/end must form a positive, nonnegative span");
        }
        let snap = |t: Time| t.snap_to_frame(self.project.canvas.fps, FLICKS_PER_SEC / 1_000_000);
        let (snapped_start, snapped_end) = (snap(raw_start), snap(raw_end));
        let (start, end) = if snapped_start < snapped_end { (snapped_start, snapped_end) } else { (raw_start, raw_end) };
        let src_in: Time = serde_json::from_value(flicks(a.get("in").unwrap_or(&json!(0)))?)?;
        let src_out = a.get("out").map(flicks).transpose()?;
        let pending = a.get("pending") == Some(&json!(true));
        let look = Look::default();
        let layout = if el.kind == "adjustment" { crate::layout::decode(a)? } else { None };
        let layout_keys = layout.as_ref().map(|(_, keys)| *keys);
        let content = match el.kind.as_str() {
            "clip" | "image" | "audio" => {
                let media = if let Some(src) = a.get("src").and_then(Value::as_str) {
                    self.media_ref(src, &el.kind, end)?
                } else {
                    let media = fresh(&mut self.used, "placeholder");
                    let kind = match el.kind.as_str() {
                        "clip" => MediaKind::Video {
                            width: self.project.canvas.width,
                            height: self.project.canvas.height,
                            duration: end,
                            has_audio: false,
                        },
                        "audio" => MediaKind::Audio { duration: end },
                        _ => MediaKind::Image {
                            width: self.project.canvas.width,
                            height: self.project.canvas.height,
                        },
                    };
                    self.project.media.insert(
                        media.clone(),
                        Media {
                            name: format!("{id} (unfilled)"),
                            path: PathBuf::new(),
                            kind,
                        },
                    );
                    media
                };
                match el.kind.as_str() {
                    "clip" => Content::Video {
                        media,
                        src_in,
                        audio: Some(Gain::UNITY),
                        audio_source: match a.get("audioSrc") {
                            None | Some(Value::Null) => None,
                            Some(src) => Some(self.media_ref(src.as_str().context("audioSrc must be a string or null")?, "audio", end)?),
                        },
                        look,
                        speed: Speed::default(),
                    },
                    "audio" => Content::Audio {
                        media,
                        src_in,
                        gain: Gain::UNITY,
                        speed: Speed::default(),
                    },
                    _ => Content::Image { media, look },
                }
            }
            "code" => Content::Code {
                media: self.code_media(a, &id)?,
                src_in,
                look,
            },
            "text" => Content::Text {
                text: String::new(),
                style: TextStyle::default(),
                look,
            },
            "caption" => Content::Caption {
                text: String::new(),
                style: CaptionStyle {
                    preset: "butter-serif".into(),
                    position: None,
                    transform: None,
                    opacity: 1.0,
                    segments: vec![],
                    highlight: String::new(),
                    overrides: CaptionOverrides::default(),
                },
                words: vec![],
            },
            "adjustment" if layout.is_some() => layout.unwrap().0,
            "adjustment" => Content::Adjustment {
                grade: Box::default(),
                effects: vec![],
            },
            "shader" => Content::Shader(Box::new(ShaderItem {
                source: String::new(),
                params: BTreeMap::new(),
                amount: 1.0,
                fade_in: 0.0,
                fade_out: 0.0,
                region: ShaderRegion::All,
                param_keys: Default::default(), layer: None,
            })),
            other => bail!("unknown element <{other}>"),
        };
        let has_look = matches!(
            &content,
            Content::Video { .. }
                | Content::Image { .. }
                | Content::Code { .. }
                | Content::Text { .. }
        );
        let mut v = serde_json::to_value(Item {
            id,
            name: a.get("name").and_then(Value::as_str).unwrap_or("").into(),
            start,
            end,
            content,
            hidden: pending || a.get("hidden") == Some(&json!(true)),
            z_index: 0.0,
            unsupported: BTreeMap::new(),
        })?;
        let mut known: BTreeSet<String> = [
            "id", "name", "start", "end", "src", "pending", "hidden", "zIndex",
            "plastic", "key",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();
        if matches!(el.kind.as_str(), "clip" | "audio" | "code") {
            known.insert("in".into());
        }
        if matches!(el.kind.as_str(), "clip" | "audio") {
            known.insert("out".into());
        }
        if let Some(z) = a.get("zIndex") {
            v["z_index"] = z.clone();
        }
        if has_look {
            map_in(a, &mut v, &mut known, LOOK)?;
            if let Some(anchor) = v["look"]["transform"].as_object_mut().and_then(|t| t.remove("anchor")) {
                v["look"]["anchor"] = anchor;
            }
            let matte_fields = match el.kind.as_str() {
                "clip" => SOURCE_MATTES,
                "image" => &SOURCE_MATTES[..1],
                _ => &[],
            };
            for &(field, _) in matte_fields {
                if let Some(value) = a.get(field) {
                    crate::matte::authored_range(value).with_context(|| format!("invalid {field}"))?;
                }
            }
            map_in(a, &mut v, &mut known, matte_fields)?;
            known.insert("keyframeTracks".into());
            if let Some(tracks) = a.get("keyframeTracks") {
                let mut tracks = tracks.clone();
                for t in tracks
                    .as_array_mut()
                    .context("keyframeTracks must be an array")?
                {
                    if !t.is_object() {
                        bail!("keyframe track must be an object");
                    }
                    let track_ease = match t.as_object_mut().and_then(|o| o.remove("easing")) {
                        None | Some(Value::Null) => Easing::Linear,
                        Some(easing) => easing_in(&easing)?,
                    };
                    // Tracks store only the two original curves; any other one goes on its keys.
                    t["ease_in_out"] = json!(track_ease == Easing::EaseInOut);
                    let key_ease = (!matches!(track_ease, Easing::Linear | Easing::EaseInOut)).then_some(track_ease);
                    let prop = match t["property"].as_str() {
                        Some(s) => KEY_PROPS.iter().find(|(tsx, _)| *tsx == s).map_or(s, |(_, stored)| *stored),
                        None => bail!("keyframe property missing"),
                    };
                    t["property"] = json!(prop);
                    for k in t["keyframes"]
                        .as_array_mut()
                        .context("keyframes must be an array")?
                    {
                        keyframe_in(k, key_ease)?;
                    }
                }
                v["look"]["keyframes"] = tracks;
            }
        }
        if has_look || (el.kind == "adjustment" && layout_keys.is_none()) {
            for attr in ["colorGrade", "colorGrading", "lutPresetId", "lutIntensity"] {
                known.insert(attr.into());
            }
            let (mut work, wheels) = grade_in(a, lut_file)?;
            if has_look {
                if let Some(w) = wheels {
                    v["look"]["grade"] = w;
                }
                v["look"]["color"] = work;
            } else {
                if let Some(w) = wheels {
                    work["wheels"] = w;
                }
                v["grade"] = work;
            }
        }
        let mut shader_projection = Map::new();
        match el.kind.as_str() {
            "text" => map_in(a, &mut v, &mut known, TEXT)?,
            "caption" => {
                map_in(a, &mut v, &mut known, CAPTION)?;
                known.extend(["captionSegments".into(), "captionWordTimings".into()]);
                if let Some(timings) = a.get("captionWordTimings") {
                    v["words"] = words_in(timings, start)?;
                }
                if let Some(segments) = a.get("captionSegments").and_then(Value::as_array) {
                    let mut out = Vec::new();
                    let mut words = Vec::new();
                    let mut text = Vec::new();
                    let mut ids = Vec::new();
                    for s in segments {
                        let begin = flicks(&s["startTime"])?;
                        let finish = flicks(&s["endTime"])?;
                        let w = words_in(&s["wordTimings"], start)?;
                        words.extend(w.as_array().into_iter().flatten().cloned());
                        text.push(s["text"].as_str().unwrap_or("").to_string());
                        ids.push(s.get("id").map(|id| id.as_str().context("caption segment id must be a string")).transpose()?);
                        out.push(json!({"text":s["text"],"start":begin.as_i64().context("segment start")?.checked_sub(start.0).context("segment start overflow")?,"end":finish.as_i64().context("segment end")?.checked_sub(start.0).context("segment end overflow")?,"words":w}));
                    }
                    v["style"]["segments"] = json!(out);
                    if ids.iter().any(Option::is_some) {
                        v["style"]["overrides"]["source_segment_ids"] = json!(ids);
                    }
                    if a.get("captionText")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .is_empty()
                    {
                        v["text"] = json!(text.join(" "));
                    }
                    if !a.contains_key("captionWordTimings") {
                        v["words"] = json!(words);
                    }
                }
            }
            "clip" | "audio" => {
                if el.kind == "clip" {
                    known.insert("audioSrc".into());
                }
                known.extend(
                    [
                        "volume",
                        "muted",
                        "audioFadeIn",
                        "audioFadeOut",
                        "playbackSpeed",
                        "playbackDirection",
                        "speedRamp",
                        "speedInterpolation",
                    ]
                    .into_iter()
                    .chain(AUDIO_FX)
                    .map(str::to_string),
                );
                let mut gain = gain_in(a)?;
                // Preserve the old projection of videos with no audio. An
                // authored gain is separate from mute and survives unmuting.
                let muted_clip_without_gain = el.kind == "clip"
                    && a.get("muted") == Some(&Value::Bool(true))
                    && !["volume", "audioFadeIn", "audioFadeOut"].iter().chain(&AUDIO_FX).any(|k| a.contains_key(*k));
                if let Some(muted) = a.get("muted") {
                    ensure!(muted.is_boolean(), "muted must be a boolean");
                    gain["muted"] = muted.clone();
                }
                v[if el.kind == "clip" { "audio" } else { "gain" }] =
                    if muted_clip_without_gain {
                        Value::Null
                    } else {
                        gain
                    };
                let mut speed = serde_json::to_value(Speed::default())?;
                if let Some(rate) = a.get("playbackSpeed") {
                    speed["rate"] = rate.clone();
                }
                speed["reverse"] =
                    json!(a.get("playbackDirection").and_then(Value::as_str) == Some("reverse"));
                if let Some(source_end) = src_out {
                    speed["source_end"] = source_end;
                }
                if let Some(ramp) = a.get("speedRamp") {
                    speed["ramp"] = keys_in(ramp)?;
                }
                if let Some(mode) = a.get("speedInterpolation") {
                    speed["interpolation"] = mode.clone();
                }
                v["speed"] = speed;
            }
            "adjustment" => {
                if let Some(keys) = layout_keys {
                    known.extend(keys.iter().map(|key| (*key).to_owned()));
                } else {
                    match a.get("adjustmentKind").and_then(Value::as_str) {
                        Some("lut") | None => {
                            // LUT mode is the default and does not run effects.
                        }
                        Some("effect") => {
                            known.insert("effects".into());
                            if let Some(e) = a.get("effects") {
                                v["effects"] = e.clone();
                                if e.as_array().is_some_and(|list| !list.is_empty()) {
                                    known.insert("adjustmentKind".into());
                                }
                            }
                        }
                        Some(other) => diagnostics.push(Diagnostic {
                            severity: "warning",
                            line: el.line,
                            message: format!("unsupported adjustmentKind {other:?}; its effects do not render"),
                        }),
                    }
                }
            }
            "code" => {
                known.insert("codeComposition".into());
            }
            "shader" => {
                known.insert("shaderComposition".into());
                if let Some(c) = a.get("shaderComposition") {
                    let (shader, warnings, projection) = self.decode_shader(v["id"].as_str().context("shader item id")?, c)?;
                    shader_projection = projection;
                    if let Value::Object(shader) = serde_json::to_value(shader)? {
                        v.as_object_mut().context("serialize shader item")?.extend(shader);
                    }
                    diagnostics.extend(warnings.into_iter().map(|message| Diagnostic { severity: "warning", line: el.line, message }));
                }
            }
            _ => {}
        }
        let mut unsupported: Map<String, Value> = a
            .iter()
            .filter(|(key, _)| !known.contains(*key))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !shader_projection.is_empty() {
            unsupported.insert("shaderComposition".into(), Value::Object(shader_projection));
        }
        if el.kind == "code"
            && let Some(comp) = a.get("codeComposition")
            && let Some(template) = comp.get("template")
        {
            unsupported.insert("codeComposition".into(), json!({
                "template": template,
                "props": comp.get("props").cloned().unwrap_or_else(|| json!({})),
            }));
        }
        if has_look {
            for key in TRANSITIONS {
                let Some(raw) = a.get(key).and_then(Value::as_object) else { continue };
                // the reference editor selects a preset with presetId, not the type field
                // in the shared transition shape. Unknown fields stay in TSX
                // but cannot replace values from the editable transition.
                let modeled = raw.contains_key("presetId") || raw.contains_key("preset");
                let extras: Map<_, _> = raw.iter()
                    .filter(|(name, _)| !modeled || !TRANSITION_FIELDS.contains(&name.as_str()))
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect();
                if !extras.is_empty() || !modeled {
                    unsupported.insert(key.into(), Value::Object(extras));
                }
            }
        }
        if !unsupported.is_empty() {
            v["unsupported"] = Value::Object(unsupported);
        }
        if let Some(patch) = a.get("plastic") {
            if !patch.is_object() {
                bail!("plastic must be an object");
            }
            merge(&mut v, patch);
        }
        if el.kind != "clip" && v.pointer("/look/stabilize").is_some_and(|value| !value.is_null()) {
            bail!("stabilize is only supported for video clips");
        }
        let mut item: Item = serde_json::from_value(v).context("invalid item attributes")?;
        let duration = item.end - item.start;
        if let Content::Video { src_in, speed, .. } | Content::Audio { src_in, speed, .. } = &mut item.content {
            speed.settle(*src_in, duration);
        }
        if item.id.is_empty() {
            bail!("id must be a nonempty string after applying plastic fields");
        }
        if pending {
            item.hidden = true;
            item.unsupported.insert("pending".into(), json!(true));
        }
        Ok(item)
    }
}

fn attrs_out(p: &Project, item: &Item) -> Map<String, Value> {
    let v = serde_json::to_value(item).unwrap_or(Value::Null);
    let mut a = Map::new();
    a.insert("id".into(), json!(item.id));
    a.insert("name".into(), json!(item.name));
    let end = source_seconds(item.end);
    let start = source_seconds(item.start);
    // Very short spans at large timestamps can collapse in f64 seconds. Print
    // a valid nearby span; the residual patch below retains the exact flicks.
    a.insert(
        "start".into(),
        json!(if start < end { start } else { end.next_down() }),
    );
    a.insert("end".into(), json!(end));
    let pending = item.unsupported.get("pending") == Some(&json!(true));
    if pending {
        a.insert("pending".into(), json!(true));
    }
    if item.hidden && !pending {
        a.insert("hidden".into(), json!(true));
    }
    if item.z_index != 0.0 {
        a.insert("zIndex".into(), json!(item.z_index));
    }
    if let Some(id) = item.content.media() {
        let src = p
            .media
            .get(id)
            .filter(|m| {
                !m.name.is_empty()
                    && !is_path(&m.name)
                    && !p.media.contains_key(&m.name)
                    && p.media
                        .values()
                        .filter(|other| other.name == m.name)
                        .count()
                        == 1
            })
            .map_or(id, |m| m.name.as_str());
        a.insert("src".into(), json!(src));
    }
    if let Some(src_in) = v.get("src_in") {
        a.insert("in".into(), seconds(src_in));
    }
    if let Some(look) = v.get("look") {
        map_out(&v, &mut a, LOOK);
        if let Some(anchor) = look.get("anchor")
            && let Some(transform) = a.get_mut("transform")
        {
            transform["anchor"] = anchor.clone();
        }
        map_out(&v, &mut a, SOURCE_MATTES);
        grade_out(&look["color"], look.get("grade"), &mut a);
        if let Some(tracks) = look
            .get("keyframes")
            .and_then(Value::as_array)
            .filter(|v| !v.is_empty())
        {
            let tracks: Vec<_> = tracks
                .iter()
                .map(|t| {
                    let mut t = t.clone();
                    t["easing"] = json!(if t["ease_in_out"] == true {
                        "ease-in-out"
                    } else {
                        "linear"
                    });
                    if let Some(o) = t.as_object_mut() {
                        o.remove("ease_in_out");
                    }
                    let stored = t["property"].as_str().unwrap_or("");
                    t["property"] = json!(KEY_PROPS.iter().find(|(_, s)| *s == stored).map_or(stored, |(tsx, _)| *tsx));
                    if let Some(ks) = t["keyframes"].as_array_mut() {
                        let shared = ks.first().and_then(|k| k.get("ease")).cloned()
                            .filter(|ease| ks.iter().all(|k| k.get("ease") == Some(ease)));
                        for k in ks {
                            keyframe_out(k);
                            if shared.is_some() && let Some(k) = k.as_object_mut() {
                                k.remove("easing");
                            }
                        }
                        if let Some(ease) = shared {
                            t["easing"] = ease;
                        }
                    }
                    t
                })
                .collect();
            a.insert("keyframeTracks".into(), json!(tracks));
        }
    }
    match &item.content {
        Content::Text { .. } => map_out(&v, &mut a, TEXT),
        Content::Caption { style, words, .. } => {
            map_out(&v, &mut a, CAPTION);
            if !words.is_empty() {
                a.insert(
                    "captionWordTimings".into(),
                    words_out(&v["words"], item.start),
                );
            }
            if !style.segments.is_empty() {
                let ids = style.overrides.source_segment_ids.as_deref().unwrap_or_default();
                let mut used: BTreeSet<_> = ids.iter().flatten().cloned().collect();
                let segments: Vec<_> = style.segments.iter().enumerate().map(|(index, s)| {
                    let id = ids.get(index).and_then(Option::as_ref).cloned().unwrap_or_else(|| {
                        let mut id = format!("s{index}");
                        while !used.insert(id.clone()) {
                            id.push('~');
                        }
                        id
                    });
                    json!({"id":id,"text":s.text,"startTime":summed_seconds(s.start,item.start),"endTime":summed_seconds(s.end,item.start),"wordTimings":words_out(&serde_json::to_value(&s.words).unwrap_or(Value::Null),item.start)})
                }).collect();
                a.insert("captionSegments".into(), json!(segments));
            }
        }
        Content::Video { audio, audio_source, .. } => {
            if let Some(id) = audio_source {
                a.insert("audioSrc".into(), json!(id));
            }
            if audio.is_some() {
                gain_out(&v["audio"], &mut a);
            } else {
                a.insert("muted".into(), json!(true));
            }
        }
        Content::Audio { .. } => gain_out(&v["gain"], &mut a),
        Content::Code { media, .. } => {
            if let Some(Media {
                kind:
                    MediaKind::Code {
                        source,
                        width,
                        height,
                        assets,
                    },
                ..
            }) = p.media.get(media)
            {
                let mut composition = json!({"width":width,"height":height,"assets":assets_out(assets)});
                if item.inert_source_attribute("codeComposition")
                    && let Some(fields) = item.unsupported.get("codeComposition").and_then(Value::as_object)
                {
                    composition.as_object_mut().unwrap().extend(fields.clone());
                } else {
                    composition["source"] = json!(source);
                }
                a.insert("codeComposition".into(), composition);
            }
        }
        Content::Adjustment { effects, .. } => {
            grade_out(&v["grade"], None, &mut a);
            if !effects.is_empty() {
                a.insert("adjustmentKind".into(), json!("effect"));
                a.insert("effects".into(), json!(effects));
            }
        }
        Content::LayoutSwitch { preset, slots } => {
            a.insert("adjustmentKind".into(), json!("layout"));
            a.insert("layoutPresetId".into(), json!(preset));
            a.insert("layoutSlots".into(), json!(slots));
        }
        Content::LayoutZoom { zoom } => {
            a.insert("adjustmentKind".into(), json!("zoom"));
            a.insert("zoomScale".into(), json!(zoom.scale));
            a.insert("zoomCenterX".into(), json!(zoom.center_x));
            a.insert("zoomCenterY".into(), json!(zoom.center_y));
            a.insert("zoomEaseDuration".into(), json!(zoom.ease_duration));
        }
        Content::Shader(shader) => {
            let (source, controls) = shader.source_and_controls();
            let mut composition = json!({
                "source": source, "params": shader_params_out(&shader.params), "amount": shader.amount,
                "fadeIn": shader.fade_in, "fadeOut": shader.fade_out, "region": shader.region,
            });
            if !controls.is_empty() {
                composition["controls"] = json!(controls);
            }
            if let Some(layer) = &shader.layer {
                composition["layer"] = json!(layer);
            }
            if !shader.param_keys.is_empty() {
                let mut keys = json!(shader.param_keys);
                keys.as_object_mut().into_iter().flat_map(|map| map.values_mut()).flat_map(|list| list.as_array_mut().into_iter().flatten()).for_each(keyframe_out);
                composition["paramKeyframes"] = keys;
            }
            if item.inert_source_attribute("shaderComposition")
                && let Some(fields) = item.unsupported.get("shaderComposition").and_then(Value::as_object)
            {
                if fields.contains_key("template") {
                    let printed = composition.as_object_mut().unwrap();
                    printed.remove("source");
                    printed.remove("controls");
                }
                composition.as_object_mut().unwrap().extend(fields.clone());
            }
            a.insert("shaderComposition".into(), composition);
        }
        Content::Image { .. } => {}
    }
    if let Some(speed) = v.get("speed") {
        a.insert("playbackSpeed".into(), speed["rate"].clone());
        a.insert(
            "playbackDirection".into(),
            json!(if speed["reverse"] == true {
                "reverse"
            } else {
                "forward"
            }),
        );
        if let Some(out) = speed.get("source_end").filter(|v| !v.is_null()) {
            a.insert("out".into(), seconds(out));
        }
        if let Some(ramp) = speed.get("ramp") {
            a.insert("speedRamp".into(), keys_out(ramp));
        }
        if let Some(mode) = speed.get("interpolation") {
            a.insert("speedInterpolation".into(), mode.clone());
        }
    }
    for (key, value) in &item.unsupported {
        // Older Plastic projects can use a native behind-subject title.
        // Keep that extension in the residual patch, not the inert TSX field.
        if key == "captionComposition" && matches!(item.content, Content::Text { .. }) {
            continue;
        }
        if TRANSITIONS.contains(&key.as_str())
            && let Some(fields) = value.as_object()
            && let Some(modeled) = a.get_mut(key).and_then(Value::as_object_mut)
        {
            for (name, value) in fields {
                if !TRANSITION_FIELDS.contains(&name.as_str()) {
                    modeled.insert(name.clone(), value.clone());
                }
            }
            continue;
        }
        if !["pending", "plastic", "key"].contains(&key.as_str())
            && !(key == crate::model::COLOR_LABEL_KEY && value.is_null())
            && (key != "keyframeTracks" || item.inert_source_attribute(key))
            && !a.contains_key(key)
            && key.starts_with(|c: char| c.is_ascii_alphabetic() || "_$".contains(c))
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_$-".contains(c))
        {
            a.insert(key.clone(), value.clone());
        }
    }
    a
}
fn tag(item: &Item) -> &'static str {
    match item.content {
        Content::Video { .. } => "clip",
        Content::Image { .. } => "image",
        Content::Audio { .. } => "audio",
        Content::Text { .. } => "text",
        Content::Caption { .. } => "caption",
        Content::Code { .. } => "code",
        Content::Adjustment { .. } | Content::LayoutSwitch { .. } | Content::LayoutZoom { .. } => "adjustment",
        Content::Shader(_) => "shader",
    }
}
fn aspect(canvas: Canvas) -> String {
    fn gcd(a: u32, b: u32) -> u32 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    let d = gcd(canvas.width, canvas.height).max(1);
    format!("{}:{}", canvas.width / d, canvas.height / d)
}
fn attr_text(name: &str, value: &Value) -> String {
    if value == true {
        return name.into();
    }
    if let Some(s) = value
        .as_str()
        .filter(|s| !s.contains(['\\', '\n', '\r', '"', '<', '&']))
    {
        format!("{name}=\"{s}\"")
    } else {
        format!("{name}={{{value}}}")
    }
}

fn write_track_literal(out: &mut String, value: &Value) {
    match value {
        Value::Array(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_track_literal(out, value);
            }
            out.push(']');
        }
        Value::Object(fields) => {
            out.push('{');
            for (index, (key, value)) in fields.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                if key == "__proto__" {
                    // A computed key is an own property when evaluated as JSX.
                    out.push_str("[\"__proto__\"]:");
                } else {
                    let _ = write!(out, "{}:", json!(key));
                }
                write_track_literal(out, value);
            }
            out.push('}');
        }
        _ => { let _ = write!(out, "{value}"); }
    }
}

pub fn print(p: &Project, rev: &str) -> String {
    let mut out = format!(
        "// Plastic timeline for {}. Source projection.\n// Comments are not kept. Attribute values are literals; use braces for escapes.\n// `pending` marks a placeholder; filling it keeps its id.\n// plastic:rev {}\n//\n// {} · {}s · {} tracks · {} items\n//\n// media (src takes the name, or the id when a name repeats):\n",
        json!(p.name),
        rev.replace(['\n', '\r'], " "),
        aspect(p.canvas),
        p.duration().secs(),
        p.tracks.len(),
        p.item_count()
    );
    for (id, m) in &p.media {
        let details = match &m.kind {
            MediaKind::Video {
                width,
                height,
                duration,
                ..
            } => format!("{}s {width}x{height} video", duration.secs()),
            MediaKind::Audio { duration } => format!("{}s audio", duration.secs()),
            MediaKind::Image { width, height } => format!("{width}x{height} image"),
            MediaKind::Code { width, height, .. } => format!("{width}x{height} code"),
        };
        let _ = writeln!(out, "//   {}  {details}  {}", json!(m.name), json!(id));
    }
    let mut metadata = SourceMetadata::default();
    for track in &p.tracks {
        let collisions: BTreeMap<_, _> = track.unsupported.iter()
            .filter(|(key, _)| TRACK_ATTRS.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        if !collisions.is_empty() {
            metadata.unsupported_tracks.insert(track.id.clone(), collisions);
        }
    }
    out.push_str("//\n// diagnostics: none\n");
    if !metadata.is_empty() {
        let encoded = serde_json::to_string(&metadata).expect("source metadata is serializable");
        let _ = writeln!(out, "// plastic:source-metadata:v1 {encoded}");
    }
    out.push('\n');
    out.push_str("export default (\n");
    let _ = writeln!(
        out,
        "  <timeline aspect=\"{}\" markers={{{}}}>",
        aspect(p.canvas),
        json!(p.markers)
    );
    let mut decode = Decode {
        project: p.clone(),
        references: &p.media,
        dir: Path::new("."),
        used: p.media.keys().cloned().collect(),
        ingest: vec![],
    };
    for track in &p.tracks {
        let kind = serde_json::to_value(track.kind).unwrap_or(Value::Null);
        let _ = write!(
            out,
            "    <track {} {} {} visible={{{}}} muted={{{}}}{}{}",
            attr_text("id", &json!(track.id)),
            attr_text("kind", &kind),
            attr_text("name", &json!(track.name)),
            track.visible,
            track.muted,
            if track.locked { " locked={true}" } else { "" },
            if track.solo { " solo={true}" } else { "" },
        );
        let mut quoted_keys = Map::new();
        for (key, value) in &track.unsupported {
            if TRACK_ATTRS.contains(&key.as_str()) {
                // Native TSX attributes cannot also carry an unsupported value.
                continue;
            }
            if key != "__proto__"
                && key.starts_with(|c: char| c.is_ascii_alphabetic() || "_$".contains(c))
                && key.chars().all(|c| c.is_ascii_alphanumeric() || "_$-".contains(c))
            {
                if value.is_array() || value.is_object() {
                    let _ = write!(out, " {key}={{");
                    write_track_literal(&mut out, value);
                    out.push('}');
                } else {
                    let _ = write!(out, " {}", attr_text(key, value));
                }
            } else {
                quoted_keys.insert(key.clone(), value.clone());
            }
        }
        if !quoted_keys.is_empty() {
            out.push_str(" {...");
            write_track_literal(&mut out, &Value::Object(quoted_keys));
            out.push('}');
        }
        out.push_str(">\n");
        for item in &track.items {
            let mut attrs = attrs_out(p, item);
            let element = Element {
                kind: tag(item).into(),
                props: attrs.clone(),
                children: vec![],
                line: 1,
            };
            let lut = match &item.content {
                Content::Video { look, .. } | Content::Image { look, .. } |
                Content::Code { look, .. } | Content::Text { look, .. } => look.color.lut.as_ref(),
                Content::Adjustment { grade, .. } => grade.lut.as_ref(),
                _ => None,
            };
            // Compare against the saved samples, not a file on disk.
            if let Ok(decoded) = decode.item(&element, &mut Vec::new(), |_| {
                lut.map(|lut| lut.source.clone()).context("missing saved LUT")
            }) {
                let original = serde_json::to_value(without_cleared_color_label(item)).unwrap_or(Value::Null);
                let decoded = serde_json::to_value(decoded).unwrap_or(Value::Null);
                if let Some(extra) = residual(&original, &decoded) {
                    attrs.insert("plastic".into(), extra);
                }
            }
            let _ = writeln!(out, "      <{}", tag(item));
            for key in ["id", "name", "start", "end", "in", "out", "src"] {
                if let Some(value) = attrs.remove(key) {
                    let _ = writeln!(out, "        {}", attr_text(key, &value));
                }
            }
            for (name, value) in attrs {
                let _ = writeln!(out, "        {}", attr_text(&name, &value));
            }
            out.push_str("      />\n");
        }
        out.push_str("    </track>\n");
    }
    out.push_str("  </timeline>\n);\n");
    out
}

#[derive(Debug)]
pub struct SourceError {
    pub diagnostics: Vec<Diagnostic>,
}
impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for d in &self.diagnostics {
            writeln!(f, "line {}: {}: {}", d.line, d.severity, d.message)?;
        }
        Ok(())
    }
}
impl std::error::Error for SourceError {}
fn error(diagnostics: &mut Vec<Diagnostic>, line: usize, message: impl Into<String>) {
    diagnostics.push(Diagnostic {
        severity: "error",
        line,
        message: message.into(),
    });
}
fn same_track_meta(a: &Track, b: &Track) -> bool {
    a.name == b.name && a.kind == b.kind && a.visible == b.visible
        && a.muted == b.muted && a.locked == b.locked && a.solo == b.solo
        && a.unsupported == b.unsupported
}
fn merge_track_field<T: PartialEq + Clone>(
    base: &T,
    current: &T,
    file: &T,
    prefer_file: bool,
) -> (T, bool, bool) {
    if file == base || file == current {
        (current.clone(), false, false)
    } else if current == base {
        (file.clone(), true, false)
    } else if prefer_file {
        (file.clone(), true, true)
    } else {
        (current.clone(), false, true)
    }
}
fn indexed(p: &Project) -> BTreeMap<&str, (&str, &Item)> {
    p.tracks
        .iter()
        .flat_map(|t| {
            t.items
                .iter()
                .map(move |i| (i.id.as_str(), (t.id.as_str(), i)))
        })
        .collect()
}
fn same_item(
    a: Option<(&str, &Item)>,
    ap: &Project,
    b: Option<(&str, &Item)>,
    bp: &Project,
) -> bool {
    let (Some((at, ai)), Some((bt, bi))) = (a, b) else {
        return a.is_none() && b.is_none();
    };
    if at != bt {
        return false;
    }
    if let (Content::Code { media: am, .. }, Content::Code { media: bm, .. }) =
        (&ai.content, &bi.content)
    {
        if ap.media.get(am).map(|m| &m.kind) != bp.media.get(bm).map(|m| &m.kind) {
            return false;
        }
        let mut normalized = without_cleared_color_label(ai);
        if let Content::Code { media, .. } = &mut normalized.content {
            *media = bm.clone();
        }
        normalized == without_cleared_color_label(bi)
    } else {
        ai == bi || (has_cleared_color_label(ai) || has_cleared_color_label(bi))
            && without_cleared_color_label(ai) == without_cleared_color_label(bi)
    }
}
fn has_cleared_color_label(item: &Item) -> bool {
    item.unsupported.get(crate::model::COLOR_LABEL_KEY).is_some_and(Value::is_null)
}
/// A null colour label is the same as an absent label and is omitted from TSX.
fn without_cleared_color_label(item: &Item) -> Item {
    let mut item = item.clone();
    if has_cleared_color_label(&item) {
        item.unsupported.remove(crate::model::COLOR_LABEL_KEY);
    }
    item
}

pub fn apply(
    base: Option<&Project>,
    current: &Project,
    source: impl Source,
    dir: &Path,
    prefer_file: bool,
) -> Result<Applied> {
    apply_with_grade_match(base, current, source, dir, prefer_file, |_, _, _| {
        bail!("colorGrade.match requires a render-backed source resolver")
    })
}

/// Reconcile and fit on an in-memory candidate. The caller can check it
/// without saving, or publish it under the same revision guard as other edits.
pub fn apply_with_grade_match(
    base: Option<&Project>,
    current: &Project,
    source: impl Source,
    dir: &Path,
    prefer_file: bool,
    mut fit: impl FnMut(&mut Project, &str, &GradeMatch) -> Result<MatchedGrade>,
) -> Result<Applied> {
    let tree = source.into_tree()?;
    let base = base.unwrap_or(current);
    let mut diagnostics = tree.diagnostics;
    let source_metadata = tree.metadata;
    if tree.root.kind != "timeline" {
        error(&mut diagnostics, tree.root.line, "root must be <timeline>");
    }
    for key in tree.root.props.keys() {
        if !["aspect", "markers"].contains(&key.as_str()) {
            error(
                &mut diagnostics,
                tree.root.line,
                if ["fps", "width", "height"].contains(&key.as_str()) {
                    format!("unsupported timeline attribute {key}; set the canvas with `plastic project canvas <project> --width W --height H --fps F`")
                } else {
                    format!("unsupported timeline attribute {key}")
                },
            );
        }
    }
    let used = current
        .media
        .keys()
        .chain(base.media.keys())
        .cloned()
        .chain(current.tracks.iter().chain(&base.tracks).flat_map(|t| {
            std::iter::once(t.id.clone()).chain(t.items.iter().map(|i| i.id.clone()))
        }))
        .collect();
    let mut decode = Decode {
        project: current.clone(),
        references: &base.media,
        dir,
        used,
        ingest: vec![],
    };
    // Decode the file's references in its pinned revision, not a GUI-edited code asset.
    for (id, media) in &base.media {
        decode.project.media.insert(id.clone(), media.clone());
    }
    let mut tracks = Vec::new();
    let marker_attribute = tree.root.props.get("markers").map(|value| {
        if let Some(values) = value.as_array() {
            for (index, marker) in values.iter().enumerate() {
                let Some(fields) = marker.as_object() else {
                    error(
                        &mut diagnostics,
                        tree.root.line,
                        format!("markers[{index}] must be an object"),
                    );
                    continue;
                };
                for key in fields.keys() {
                    if !["id", "at", "name"].contains(&key.as_str()) {
                        error(
                            &mut diagnostics,
                            tree.root.line,
                            format!("markers[{index}] has unsupported field {key}"),
                        );
                    }
                }
            }
        } else {
            error(
                &mut diagnostics,
                tree.root.line,
                "markers must be an array of model marker objects",
            );
        }
        match serde_json::from_value::<Vec<Marker>>(value.clone()) {
            Ok(markers) => {
                let mut ids = BTreeSet::new();
                for marker in &markers {
                    if marker.id.is_empty()
                        || marker.at < Time::ZERO
                        || !ids.insert(&marker.id)
                    {
                        error(
                            &mut diagnostics,
                            tree.root.line,
                            format!(
                                "marker {} needs a unique id and nonnegative time",
                                marker.id
                            ),
                        );
                    }
                }
                Some(markers)
            }
            Err(e) => {
                error(
                    &mut diagnostics,
                    tree.root.line,
                    format!("markers must be an array of model markers: {e}. Write each `at` as seconds in a string, such as \"18.22s\"; a bare number is flicks"),
                );
                None
            }
        }
    });
    let mut ids = BTreeSet::new();
    let mut track_ids = BTreeSet::new();
    let mut lines = BTreeMap::new();
    let mut matches = BTreeMap::new();
    let mut implicit_framing = BTreeSet::new();
    for (index, t) in tree.root.children.iter().enumerate() {
        if t.kind != "track" {
            error(
                &mut diagnostics,
                t.line,
                format!("expected <track>, got <{}>", t.kind),
            );
            continue;
        }
        for key in ["visible", "muted", "locked", "solo"] {
            if t.props.get(key).is_some_and(|value| !value.is_boolean()) {
                error(&mut diagnostics, t.line, format!("track {key} must be boolean"));
            }
        }
        let kind: TrackKind =
            match serde_json::from_value(t.props.get("kind").cloned().unwrap_or(json!("video"))) {
                Ok(kind) => kind,
                Err(e) => {
                    error(
                        &mut diagnostics,
                        t.line,
                        format!("unsupported track kind: {e}"),
                    );
                    continue;
                }
            };
        let name = match t.props.get("name") {
            Some(Value::String(name)) => name.clone(),
            Some(_) => {
                error(&mut diagnostics, t.line, "track name must be a string");
                String::new()
            }
            None => String::new(),
        };
        let id = match t.props.get("id") {
            Some(v) => match v.as_str().filter(|s| !s.is_empty()) {
                Some(s) => s.to_owned(),
                None => {
                    error(&mut diagnostics, t.line, "track id must be nonempty string");
                    continue;
                }
            },
            None => base
                .tracks
                .get(index)
                .filter(|b| b.kind == kind && b.name == name)
                .map(|t| t.id.clone())
                .unwrap_or_else(|| fresh(&mut decode.used, "track")),
        };
        if !track_ids.insert(id.clone()) {
            error(&mut diagnostics, t.line, format!("duplicate track id {id}"));
        }
        let mut items = Vec::new();
        for el in &t.children {
            match decode.item(el, &mut diagnostics, |file| {
                if let Some(source) = tree.resolved_luts.get(file) {
                    return Ok(source.clone());
                }
                let path = resolve_path(dir, file)?;
                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("read LUT {}", path.display()))?;
                Ok(crate::color::parse_cube(&text)?.source)
            }) {
                Ok(item) => {
                    if !ids.insert(item.id.clone()) {
                        error(
                            &mut diagnostics,
                            el.line,
                            format!("duplicate item id {}", item.id),
                        );
                    }
                    if !kind.accepts(&item.content) {
                        error(
                            &mut diagnostics,
                            el.line,
                            format!("<{}> has wrong kind for track {id}", el.kind),
                        );
                    }
                    lines.insert(item.id.clone(), el.line);
                    if !el.props.contains_key("transform")
                        && el.props.get("plastic").and_then(|p| p.pointer("/look/transform")).is_none()
                    {
                        implicit_framing.insert(item.id.clone());
                    }
                    if let Some(value) = el.props.get("colorGrade").and_then(|g| g.get("match")) {
                        let request = if item.hidden || !matches!(item.content,
                            Content::Video { .. } | Content::Image { .. } | Content::Adjustment { .. })
                        {
                            Err(anyhow::anyhow!("requires a visible clip, image or color adjustment"))
                        } else {
                            grade_match(value, dir)
                        };
                        match request {
                            Ok(request) => { matches.insert(item.id.clone(), request); }
                            Err(e) => error(&mut diagnostics, el.line, format!("colorGrade.match: {e:#}")),
                        }
                    }
                    items.push(item);
                }
                Err(e) => error(&mut diagnostics, el.line, format!("{e:#}")),
            }
        }
        tracks.push(Track {
            id,
            name,
            kind,
            visible: t.props.get("visible") != Some(&json!(false)),
            muted: t.props.get("muted") == Some(&json!(true)),
            locked: t.props.get("locked") == Some(&json!(true)),
            solo: t.props.get("solo") == Some(&json!(true)),
            unsupported: t.props.iter()
                .filter(|(key, _)| !TRACK_ATTRS.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            items,
        });
    }
    if diagnostics.iter().any(|d| d.severity == "error") {
        return Err(SourceError { diagnostics }.into());
    }
    for track in &mut tracks {
        if let Some(fields) = source_metadata.unsupported_tracks.get(&track.id) {
            track.unsupported.extend(fields.clone());
        }
    }
    let mut file_project = base.clone();
    file_project.tracks = tracks;
    file_project.markers = marker_attribute
        .flatten()
        .unwrap_or_else(|| base.markers.clone());
    file_project.media = decode.project.media.clone();
    if let Some(a) = tree.root.props.get("aspect") {
        let aspect = a.as_str().context("line 1: aspect must be a string")?;
        if aspect != self::aspect(base.canvas) {
            let (width, height) = match aspect {
                "16:9" => (1920, 1080),
                "9:16" => (1080, 1920),
                "1:1" => (1080, 1080),
                "4:5" => (1080, 1350),
                "4:3" => (1440, 1080),
                "3:4" => (1080, 1440),
                _ => bail!("line {}: unsupported aspect {aspect}", tree.root.line),
            };
            file_project.canvas.width = width;
            file_project.canvas.height = height;
        }
    }
    let mut deferred_framing =
        crate::layout::frame_source(base, &mut file_project, &implicit_framing, &decode.ingest);
    let b = indexed(base);
    let c = indexed(current);
    let f = indexed(&file_project);
    let mut result = current.clone();
    let mut ops = Vec::new();
    let mut conflicts = Vec::new();
    let mut fit_ids = BTreeSet::new();
    // Merge marker fields atomically by id, just like item-level edits. Keep
    // current order and append markers introduced by the source in source order.
    let marker_map = |project: &Project| {
        project
            .markers
            .iter()
            .map(|m| (m.id.clone(), m.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let (bm, cm, fm) = (marker_map(base), marker_map(current), marker_map(&file_project));
    let marker_ids: BTreeSet<_> = bm
        .keys()
        .chain(cm.keys())
        .chain(fm.keys())
        .cloned()
        .collect();
    let mut chosen = BTreeMap::new();
    for id in marker_ids {
        let (b, c, f) = (bm.get(&id), cm.get(&id), fm.get(&id));
        if f == b || f == c {
            if let Some(marker) = c {
                chosen.insert(id, marker.clone());
            }
        } else {
            let conflict = c != b;
            if conflict {
                conflicts.push(format!("marker {id}"));
            }
            if !conflict || prefer_file {
                if let Some(marker) = f {
                    chosen.insert(id.clone(), marker.clone());
                }
                let operation = if f.is_some() {
                    if c.is_some() { "update" } else { "add" }
                } else {
                    "remove"
                };
                ops.push(format!("{operation}Marker {id}"));
            } else if let Some(marker) = c {
                chosen.insert(id, marker.clone());
            }
        }
    }
    let mut marker_order: Vec<String> = current.markers.iter().map(|m| m.id.clone()).collect();
    for marker in &file_project.markers {
        if !marker_order.contains(&marker.id) {
            marker_order.push(marker.id.clone());
        }
    }
    result.markers = marker_order
        .iter()
        .filter_map(|id| chosen.remove(id))
        .collect();
    let file_aspect = (file_project.canvas.width, file_project.canvas.height);
    let base_aspect = (base.canvas.width, base.canvas.height);
    let current_aspect = (current.canvas.width, current.canvas.height);
    if file_aspect != base_aspect && file_aspect != current_aspect {
        if current_aspect != base_aspect {
            conflicts.push("timeline aspect".into());
        }
        if prefer_file || current_aspect == base_aspect {
            result.canvas.width = file_project.canvas.width;
            result.canvas.height = file_project.canvas.height;
            ops.push("setAspect".into());
        }
    }
    for ft in &file_project.tracks {
        let bt = base.tracks.iter().find(|t| t.id == ft.id);
        if let Some(ct) = result.tracks.iter_mut().find(|t| t.id == ft.id) {
            if let Some(bt) = bt {
                let mut changed = false;
                let mut conflict = false;
                macro_rules! field {
                    ($name:ident) => {{
                        let (value, applied, collided) =
                            merge_track_field(&bt.$name, &ct.$name, &ft.$name, prefer_file);
                        if applied {
                            ct.$name = value;
                            changed = true;
                        }
                        conflict |= collided;
                    }};
                }
                field!(name);
                field!(kind);
                field!(visible);
                field!(muted);
                field!(locked);
                field!(solo);
                for key in bt.unsupported.keys().chain(ft.unsupported.keys()).collect::<BTreeSet<_>>() {
                    let (value, applied, collided) = merge_track_field(
                        &bt.unsupported.get(key), &ct.unsupported.get(key), &ft.unsupported.get(key), prefer_file,
                    );
                    if applied {
                        if let Some(value) = value.cloned() {
                            ct.unsupported.insert(key.clone(), value);
                        } else {
                            ct.unsupported.remove(key);
                        }
                        changed = true;
                    }
                    conflict |= collided;
                }
                if conflict {
                    conflicts.push(format!("track {}", ft.id));
                }
                if changed {
                    ops.push(format!("updateTrack {}", ft.id));
                }
            } else if !same_track_meta(ct, ft) {
                conflicts.push(format!("track {}", ft.id));
                if prefer_file {
                    ct.name = ft.name.clone();
                    ct.kind = ft.kind;
                    ct.visible = ft.visible;
                    ct.muted = ft.muted;
                    ct.locked = ft.locked;
                    ct.solo = ft.solo;
                    ct.unsupported.clone_from(&ft.unsupported);
                    ops.push(format!("updateTrack {}", ft.id));
                }
            }
        } else if bt.is_none_or(|bt| !same_track_meta(bt, ft)) {
            if bt.is_some() {
                conflicts.push(format!("track {}", ft.id));
                if !prefer_file {
                    continue;
                }
            }
            let mut track = ft.clone();
            track.items.clear();
            result.tracks.push(track);
            ops.push(format!("addTrack {}", ft.id));
        }
    }
    let all: Vec<_> = b
        .keys()
        .copied()
        .filter(|id| !f.contains_key(id))
        .chain(
            file_project
                .tracks
                .iter()
                .flat_map(|t| t.items.iter().map(|i| i.id.as_str())),
        )
        .collect();
    for id in all {
        let bv = b.get(id).copied();
        let fv = f.get(id).copied();
        let cv = c.get(id).copied();
        if !matches.contains_key(id)
            && (same_item(fv, &file_project, bv, base) || same_item(fv, &file_project, cv, current)) {
            continue;
        }
        let conflict = !same_item(cv, current, bv, base);
        if conflict {
            conflicts.push(id.to_string());
            if !prefer_file {
                continue;
            }
        }
        if bv.is_none()
            && cv.is_none()
            && let Some((track, _)) = fv
            && base.tracks.iter().any(|t| t.id == track)
            && !current.tracks.iter().any(|t| t.id == track)
        {
            let conflict = format!("track {track}");
            if !conflicts.contains(&conflict) {
                conflicts.push(conflict);
            }
            if !prefer_file {
                continue;
            }
        }
        if let Some((track, item)) = fv {
            let mut item = item.clone();
            // A file-winning edit restores the pinned code, without overwriting a
            // shared media record that the editor changed for other items.
            if let Content::Code { media, .. } = &mut item.content
                && let Some(wanted) = file_project.media.get(media)
                && result
                    .media
                    .get(media)
                    .is_some_and(|m| m.kind != wanted.kind)
            {
                if let Some((id, _)) = result.media.iter().find(|(_, m)| m.kind == wanted.kind) {
                    *media = id.clone();
                } else {
                    *media = fresh(&mut decode.used, "code");
                    result.media.insert(media.clone(), wanted.clone());
                }
            }
            if !result.tracks.iter().any(|t| t.id == track)
                && let Some(t) = file_project.tracks.iter().find(|t| t.id == track)
            {
                let mut t = t.clone();
                t.items.clear();
                result.tracks.push(t);
                ops.push(format!("addTrack {track}"));
            }
            let old_pos = result
                .tracks
                .iter()
                .find(|t| t.id == track)
                .and_then(|t| t.items.iter().position(|i| i.id == id));
            for t in &mut result.tracks {
                t.items.retain(|i| i.id != id);
            }
            if let Some(t) = result.tracks.iter_mut().find(|t| t.id == track) {
                let file_items = file_project
                    .tracks
                    .iter()
                    .find(|t| t.id == track)
                    .map(|t| t.items.as_slice())
                    .unwrap_or(&[]);
                let file_pos = file_items
                    .iter()
                    .position(|i| i.id == id)
                    .unwrap_or(file_items.len());
                let next = file_items
                    .iter()
                    .skip(file_pos + 1)
                    .find_map(|i| t.items.iter().position(|current| current.id == i.id));
                let previous = file_items.iter().take(file_pos).rev().find_map(|i| {
                    t.items
                        .iter()
                        .position(|current| current.id == i.id)
                        .map(|at| at + 1)
                });
                t.items.insert(
                    old_pos
                        .or(next)
                        .or(previous)
                        .unwrap_or(t.items.len())
                        .min(t.items.len()),
                    item,
                );
            }
            ops.push(format!(
                "{} {id}",
                if cv.is_some() {
                    "updateItem"
                } else {
                    "addItem"
                }
            ));
            if matches.contains_key(id) {
                fit_ids.insert(id);
            }
        } else {
            for t in &mut result.tracks {
                t.items.retain(|i| i.id != id);
            }
            ops.push(format!("removeItem {id}"));
        }
    }
    // Existing item order is a source edit too. Apply the file's ordering to
    // file-owned items while keeping editor-only items in their established slots.
    for ft in &file_project.tracks {
        let Some(bt) = base.tracks.iter().find(|t| t.id == ft.id) else {
            continue;
        };
        let Some(ct) = current.tracks.iter().find(|t| t.id == ft.id) else {
            continue;
        };
        let Some(rt) = result.tracks.iter_mut().find(|t| t.id == ft.id) else {
            continue;
        };
        let ids = |track: &Track| track.items.iter().map(|item| item.id.clone()).collect::<Vec<_>>();
        let (base_ids, current_ids, file_ids) = (ids(bt), ids(ct), ids(ft));
        let shared: BTreeSet<_> = base_ids.iter()
            .filter(|id| file_ids.contains(id) && current_ids.contains(id))
            .cloned()
            .collect();
        let filter_shared = |items: &[String]| items.iter().filter(|id| shared.contains(*id)).cloned().collect::<Vec<_>>();
        let (base_shared, current_shared, file_shared) = (
            filter_shared(&base_ids), filter_shared(&current_ids), filter_shared(&file_ids),
        );
        if file_shared == base_shared || file_shared == current_shared {
            continue;
        }
        let conflict = current_shared != base_shared;
        if conflict {
            conflicts.push(format!("item order {}", ft.id));
        }
        if !conflict || prefer_file {
            let file_owned: BTreeSet<_> = file_ids.iter().cloned().collect();
            let mut ordered = file_ids.iter()
                .filter_map(|id| rt.items.iter().find(|item| item.id == *id).cloned())
                .collect::<Vec<_>>()
                .into_iter();
            for item in &mut rt.items {
                if file_owned.contains(&item.id) {
                    *item = ordered.next().unwrap();
                }
            }
            ops.push(format!("reorderItems {}", ft.id));
        }
    }
    for bt in &base.tracks {
        if !track_ids.contains(&bt.id)
            && result
                .tracks
                .iter()
                .any(|t| t.id == bt.id && t.items.is_empty())
        {
            let ct = result.tracks.iter().find(|t| t.id == bt.id).unwrap();
            if !same_track_meta(ct, bt) {
                conflicts.push(format!("track {}", bt.id));
                if !prefer_file {
                    continue;
                }
            }
            result.tracks.retain(|t| t.id != bt.id);
            ops.push(format!("removeTrack {}", bt.id));
        }
    }
    let previous: Vec<_> = result.tracks.iter().map(|t| t.id.clone()).collect();
    let shared: BTreeSet<_> = base
        .tracks
        .iter()
        .filter(|t| track_ids.contains(&t.id) && current.tracks.iter().any(|ct| ct.id == t.id))
        .map(|t| t.id.as_str())
        .collect();
    let order = |p: &Project| {
        p.tracks
            .iter()
            .filter(|t| shared.contains(t.id.as_str()))
            .map(|t| t.id.clone())
            .collect::<Vec<_>>()
    };
    let (base_order, file_order, current_order) =
        (order(base), order(&file_project), order(current));
    if file_order != base_order && file_order != current_order {
        let conflict = current_order != base_order;
        if conflict {
            conflicts.push("track order".into());
        }
        if !conflict || prefer_file {
            let mut ordered: Vec<_> = result
                .tracks
                .iter()
                .filter(|t| shared.contains(t.id.as_str()))
                .cloned()
                .collect();
            ordered.sort_by_key(|t| file_order.iter().position(|id| *id == t.id));
            let mut ordered = ordered.into_iter();
            for track in &mut result.tracks {
                if shared.contains(track.id.as_str()) {
                    *track = ordered.next().unwrap();
                }
            }
        }
    }
    // Position newly introduced tracks using file neighbours, without moving
    // current-only tracks away from their established stacking slots.
    for (index, track) in file_project.tracks.iter().enumerate().rev() {
        if current.tracks.iter().any(|t| t.id == track.id) {
            continue;
        }
        if let Some(at) = result.tracks.iter().position(|t| t.id == track.id) {
            let track = result.tracks.remove(at);
            let next = file_project
                .tracks
                .iter()
                .skip(index + 1)
                .find_map(|f| result.tracks.iter().position(|t| t.id == f.id));
            let previous = file_project.tracks.iter().take(index).rev().find_map(|f| {
                result
                    .tracks
                    .iter()
                    .position(|t| t.id == f.id)
                    .map(|at| at + 1)
            });
            result
                .tracks
                .insert(next.or(previous).unwrap_or(result.tracks.len()), track);
        }
    }
    if result.tracks.iter().map(|t| &t.id).ne(previous.iter()) {
        ops.push("reorderTracks".into());
    }
    // Only media used by accepted item changes is introduced; rejected file edits stay inert.
    let referenced: BTreeSet<_> = result
        .tracks
        .iter()
        .flat_map(|t| {
            t.items
                .iter()
                .flat_map(|i| i.content.media_sources().map(str::to_owned))
        })
        .collect();
    let mut needed = referenced.clone();
    for id in &referenced {
        // Pull transitive assets only for a code record accepted from the
        // source. Existing current records may intentionally have had an asset
        // removed; an unchanged stale source must not restore it.
        if !result.media.contains_key(id)
            && let Some(Media {
            kind: MediaKind::Code { assets, .. },
            ..
        }) = decode.project.media.get(id)
        {
            needed.extend(assets.values().map(|a| a.media().to_string()));
        }
    }
    for id in &needed {
        if !result.media.contains_key(id)
            && let Some(m) = decode.project.media.get(id)
        {
            result.media.insert(id.clone(), m.clone());
        }
    }
    let ingest: Vec<PathBuf> = decode
        .ingest
        .into_iter()
        .filter(|path| {
            result
                .media
                .iter()
                .any(|(id, m)| needed.contains(id) && m.path == *path)
        })
        .collect();
    deferred_framing.retain(|_, media| needed.contains(media));
    for track in current.tracks.iter().filter(|t| t.locked && t.kind == TrackKind::Layout) {
        if result.tracks.iter().find(|t| t.id == track.id).is_none_or(|t| t.items != track.items) {
            error(&mut diagnostics, tree.root.line, format!("Layout track {} is locked; unlock it before editing its items", track.id));
        }
    }
    for problem in result.problems() {
        let line = lines
            .iter()
            .find(|(id, _)| problem.contains(id.as_str()))
            .map_or(tree.root.line, |(_, line)| *line);
        error(&mut diagnostics, line, problem);
    }
    for item in result.tracks.iter().flat_map(|t| &t.items) {
        let (media, src_in, rate) = match &item.content {
            Content::Video {
                media,
                src_in,
                speed,
                ..
            }
            | Content::Audio {
                media,
                src_in,
                speed,
                ..
            } => (media, *src_in, f64::from(speed.rate)),
            _ => continue,
        };
        if let Some(Media {
            kind: MediaKind::Video { duration, .. } | MediaKind::Audio { duration },
            path,
            ..
        }) = result.media.get(media)
            // Files not in the project yet are probed after this check; until then their length is a guess.
            && !ingest.contains(path)
            && src_in.secs() + (item.end.secs() - item.start.secs()) * rate
                > duration.secs() + 0.000_001
        {
            diagnostics.push(Diagnostic {
                severity: "warning",
                line: lines.get(&item.id).copied().unwrap_or(1),
                message: format!(
                    "source-overrun: item {} runs past its source; the last video frame holds",
                    item.id
                ),
            });
        }
    }
    for item in result.tracks.iter().flat_map(|t| &t.items) {
        for message in item.dead_settings(&result) {
            diagnostics.push(Diagnostic { severity: "warning", line: lines.get(&item.id).copied().unwrap_or(1), message });
        }
    }
    diagnostics.extend(crate::plan::z_inversions(&result).iter().map(|z| Diagnostic {
        severity: "warning",
        line: lines.get(&z.under.1.id).copied().unwrap_or(1),
        message: z.message(),
    }));
    if diagnostics.iter().any(|d| d.severity == "error") {
        return Err(SourceError { diagnostics }.into());
    }
    let mut matched = Vec::new();
    let fit_order: Vec<_> = result.tracks.iter().rev().flat_map(|t| &t.items)
        .filter(|i| fit_ids.contains(i.id.as_str())).map(|i| i.id.clone()).collect();
    for id in fit_order {
        match fit(&mut result, &id, &matches[&id]) {
            Ok(measurement) => matched.push(measurement),
            Err(e) => error(&mut diagnostics, lines[&id], format!("colorGrade.match: {e:#}")),
        }
    }
    if diagnostics.iter().any(|d| d.severity == "error") {
        return Err(SourceError { diagnostics }.into());
    }
    let pending = result
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .filter(|i| i.unsupported.get("pending") == Some(&json!(true)))
        .count();
    Ok(Applied {
        project: result,
        ops,
        conflicts,
        diagnostics,
        ingest,
        pending,
        matched,
        deferred_framing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.local/fixtures")
            .join(format!("My Agents Have Agents{}", crate::format_ids::BUNDLE_EXT))
    }
    const MAH4: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.local/work/mah4.plastic");
    fn empty() -> Project {
        Project {
            id: "p".into(),
            name: "Test".into(),
            canvas: Canvas {
                width: 1920,
                height: 1080,
                fps: 60,
                sample_rate: 48000,
            },
            media: BTreeMap::new(),
            tracks: vec![],
            provenance: None, markers: Default::default(), }
    }
    fn all_kinds() -> Project {
        let mut p = empty();
        for (id, kind) in [
            (
                "v",
                MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(20000),
                    has_audio: true,
                },
            ),
            (
                "i",
                MediaKind::Image {
                    width: 800,
                    height: 600,
                },
            ),
            (
                "a",
                MediaKind::Audio {
                    duration: Time::from_millis(20000),
                },
            ),
            (
                "c",
                MediaKind::Code {
                    source: "export default () => <div>Hello</div>".into(),
                    width: 640,
                    height: 360,
                    assets: BTreeMap::from([("image".into(), "i".into())]),
                },
            ),
        ] {
            p.media.insert(
                id.into(),
                Media {
                    name: format!("{id}.media"),
                    path: PathBuf::from(format!("/media/{id}")),
                    kind,
                },
            );
        }
        let mut look = Look {
            stabilize: Some(crate::stabilize::Stabilize {
                mode: crate::stabilize::StabilizeMode::Smooth,
                strength: 0.75,
                zoom: crate::stabilize::StabilizeZoom::Auto,
                max_zoom: 2.0,
                model: crate::stabilize::StabilizeModel::Perspective,
                rolling_shutter: Some(0.8),
            }),
            matte: Some(MatteRef {
                media: "v".into(),
                first: Time(17),
                invert: true,
            }),
            ..Look::default()
        };
        look.transform = Transform {
            x: 12.,
            y: -43.,
            scale: 0.76,
            rotation: 3.,
            flip_x: true,
        };
        look.opacity = 0.8;
        look.blur = 12.;
        look.radius_px = 9.;
        look.blend = BlendMode::Screen;
        look.grade = Some(Grade {
            offset: Rgb::new(0.1, 0.2, 0.3),
            lift: Rgb::default(),
            gamma: Rgb::default(),
            gain: Rgb::default(),
            saturation: 1.2,
        });
        look.color = ColorWork {
            sliders: Some(crate::color::Sliders {
                exposure: 1.,
                ..Default::default()
            }),
            curves: Some(crate::color::Curves {
                hue_vs_sat: vec![[0., 0.], [1., 0.]],
                ..Default::default()
            }),
            lut: Some(crate::color::Lut {
                source: crate::color::LutSource::Cube {
                    size: 1,
                    data: vec![[0.2, 0.4, 0.6]],
                    file: None,
                },
                intensity: 0.5,
                stage: crate::color::LutStage::Input,
            }),
            ..Default::default()
        };
        look.keyframes = vec![KeyframeTrack {
            property: KeyProp::GaussianBlur,
            keyframes: vec![Keyframe {
                time: Time(21),
                value: 4.,
                ease: None,
            }],
            ease_in_out: true,
            repeat: None,
        }];
        look.keyframes.extend([KeyProp::MaskX, KeyProp::MaskY, KeyProp::MaskFeather, KeyProp::DirectionalBlur,
            KeyProp::Sharpen, KeyProp::GlowIntensity, KeyProp::ShadowOpacity, KeyProp::ScaleX, KeyProp::ScaleY,
            KeyProp::CropLeft, KeyProp::CropTop, KeyProp::CropRight, KeyProp::CropBottom, KeyProp::MaskW, KeyProp::MaskH,
            KeyProp::MaskExpand, KeyProp::TiltX, KeyProp::TiltY].into_iter().chain(KeyProp::CORNERS).map(|property| KeyframeTrack {
            property,
            keyframes: vec![Keyframe { time: Time::from_millis(250), value: 0.5, ease: None }],
            ease_in_out: false,
            repeat: None,
        }));
        look.transition_in = Some(Transition {
            preset: "push".into(),
            duration: Some(Time(100)),
            direction: Some("left".into()),
            easing: Some(Easing::EaseOut),
        });
        look.transition_out = Some(Transition { preset: "morph-cut".into(), duration: Some(Time::from_millis(400)), direction: None, easing: None });
        let point = crate::fx::PointRef { at: Time::from_millis(3200), x: 0.51, y: 0.4, size: 0.08 };
        let ellipse = crate::fx::Shape::Ellipse { x: 0.5, y: 0.45, w: 0.4, h: 0.5 };
        look.fx = crate::fx::ClipFx {
            log_input: Some(crate::fx::LogInput::AppleLog),
            keyer: Some(crate::fx::Key::Chroma { color: "#00b140".into(), tolerance: 0.25, softness: 0.08, spill: 0.6 }),
            mask: Some(crate::fx::Mask { shape: ellipse.clone(), feather: 24., expand: 0., invert: false, track: Some(point), path: Vec::new() }),
            secondary: Some(Box::new(crate::fx::Secondary {
                qualifier: Some(crate::fx::Hsl { hue: [0., 30.], saturation: [0.2, 1.], luma: [0., 1.], softness: 0.1, invert: false }),
                window: Some(crate::fx::Mask { shape: crate::fx::Shape::Polygon { points: vec![[0.1, 0.1], [0.9, 0.1], [0.5, 0.9]] },
                    feather: 4., expand: 2., invert: true, track: Some(point), path: Vec::new() }),
                grade: ColorWork { sliders: Some(crate::color::Sliders { saturation: -100., ..Default::default() }), ..Default::default() },
            })),
            denoise: Some(crate::fx::Amount { amount: 0.4 }),
            sharpen: Some(crate::fx::Sharpen { amount: 0.6, radius: 1.5 }),
            lens_correction: Some(crate::fx::Lens { k1: -0.18, k2: 0.02 }),
            directional_blur: Some(crate::fx::DirBlur { amount: 12., angle: 90. }),
            corner_pin: Some(crate::fx::CornerPin { corners: [[-500., -300.], [520., -260.], [480., 310.], [-510., 280.]] }),
            drop_shadow: Some(crate::fx::Shadow { color: "#000".into(), opacity: 0.6, distance: 12., angle: 135., blur: 18. }),
            stroke: Some(crate::fx::Stroke { color: "#fff".into(), width: 4. }),
            glow: Some(crate::fx::Glow { color: "#ffd27a".into(), radius: 20., intensity: 0.8 }),
            motion_blur: None,
            deflicker: Some(crate::fx::Amount { amount: 1. }),
            face_blur: Some(crate::fx::FaceBlur { amount: 30., expand: 1.3, style: crate::fx::FaceBlurStyle::Blur }),
            pin: Some(crate::fx::Pin { clip: "x0".into(), point: crate::fx::PointRef { at: Time::from_millis(2000), x: 0.62, y: 0.33, size: 0.06 }, offset: [0., -80.] }),
            shake: Some(crate::fx::Shake { amount: 30., frequency: 9., rotation: 2., decay: 0.5, seed: 3., offset: 0. }),
            echo: Some(crate::fx::Echo { count: 3, delay: 0.1, decay: 0.5, mode: crate::fx::EchoMode::Behind }),
            posterize_time: Some(crate::fx::PosterizeTime { fps: 12. }),
            tilt: None,
            stretch: Some(crate::fx::Stretch { x: 1.5, y: -1. }),
            track_matte: Some(crate::fx::TrackMatte { item: "x0".into(), mode: crate::fx::MatteMode::Luma, invert: true }),
        };
        let audio_fx = crate::fx::AudioFx {
            pan: -0.3,
            eq: crate::fx::Capped::new(&[
                crate::fx::Band { kind: crate::fx::BandKind::HighPass, freq: 80., gain_db: 0., q: std::f64::consts::FRAC_1_SQRT_2 },
                crate::fx::Band { kind: crate::fx::BandKind::Peak, freq: 3000., gain_db: 3., q: 1. },
            ]).unwrap(),
            de_esser: Some(crate::fx::DeEss { amount: 0.5, freq: 6500. }),
            duck: Some(crate::fx::Duck { amount_db: -12., threshold_db: -35., attack: 0.15, release: 0.4 }),
            volume_keyframes: Some(crate::fx::Keys::new(&[Keyframe { time: Time::ZERO, value: 100., ease: None }, Keyframe { time: Time::from_millis(1000), value: 40., ease: None }]).unwrap()),
            reverb: Some(crate::fx::Reverb { mix: 0.35, decay: 1.8, pre_delay: 0.02 }),
            delay: Some(crate::fx::Delay { time: 0.25, feedback: 0.4, mix: 0.3 }),
            low_pass_keyframes: Some(crate::fx::Keys::new(&[Keyframe { time: Time::ZERO, value: 300., ease: None }, Keyframe { time: Time::from_millis(1000), value: 18000., ease: None }]).unwrap()),
        };
        let mut video_speed = Speed {
            reverse: true,
            ramp: Some(crate::fx::Keys::new(&[Keyframe { time: Time::ZERO, value: 0.5, ease: None }, Keyframe { time: Time::from_millis(4000), value: 3.5, ease: None }]).unwrap()),
            interpolation: crate::fx::Interpolation::Flow,
            ..Speed::default()
        };
        video_speed.settle(Time(234), Time::from_millis(4000));
        let mut audio_speed = Speed {
            ramp: Some(crate::fx::Keys::new(&[Keyframe { time: Time::ZERO, value: 1., ease: None }, Keyframe { time: Time::from_millis(1200), value: 0.25, ease: None },
                Keyframe { time: Time::from_millis(2000), value: 1., ease: None }]).unwrap()),
            ..Speed::default()
        };
        audio_speed.settle(Time::ZERO, Time::from_millis(4000));
        let mut non_video_look = look.clone();
        non_video_look.stabilize = None;
        non_video_look.fx.corner_pin = None;
        non_video_look.fx.motion_blur = Some(crate::fx::MotionBlur { shutter: 0.5 });
        let mut text_look = non_video_look.clone();
        text_look.fx = crate::fx::ClipFx { keyer: None, log_input: None, drop_shadow: None, stroke: None, mask: Some(crate::fx::Mask {
            shape: ellipse, feather: 0., expand: 0., invert: false, track: None, path: Vec::new() }), ..text_look.fx };
        let contents = vec![
            Content::Video {
                media: "v".into(),
                src_in: Time(234),
                audio_source: None,
                audio: Some(Gain {
                    volume: 75,
                    muted: None,
                    fade_in: Some(Time(15)),
                    fade_out: Some(Time::from_millis(300)),
                    fade_in_easing: Easing::EaseIn,
                    fade_out_easing: Easing::Linear,
                    fx: audio_fx,
                }),
                look: look.clone(),
                speed: video_speed,
            },
            Content::Image {
                media: "i".into(),
                look: non_video_look.clone(),
            },
            Content::Code {
                media: "c".into(),
                src_in: Time(123),
                look: non_video_look.clone(),
            },
            Content::Audio {
                media: "a".into(),
                src_in: Time::ZERO,
                gain: Gain { fx: audio_fx, ..Gain::UNITY },
                speed: audio_speed,
            },
            Content::Text {
                text: "Hello & <world>\n\"quoted\"".into(),
                style: TextStyle {
                    italic: true,
                    font_size: 72.,
                    animation: Some(TextAnimation {
                        preset: "rise".into(),
                        time: 0.2,
                        delay: 0.1,
                        duration: Some(0.3),
                        extras: Default::default(),
                    }),
                    paragraph_width: Some(750.),
                    ..Default::default()
                },
                look: text_look,
            },
            Content::Caption {
                text: "Word".into(),
                style: CaptionStyle {
                    preset: "classic".into(),
                    position: Some(CaptionPosition::Bottom),
                    transform: Some(Transform::default()),
                    opacity: 0.7,
                    segments: vec![CaptionSegment {
                        text: "Word".into(),
                        start: Time::ZERO,
                        end: Time::from_millis(800),
                        words: vec![Word {
                            text: "Word".into(),
                            start: Time(1),
                            end: Time(100),
                        }],
                    }],
                    highlight: "#abcdef".into(),
                    overrides: CaptionOverrides {
                        italic: Some(false),
                        font_weight: Some(700),
                        ..Default::default()
                    },
                },
                words: vec![Word {
                    text: "Word".into(),
                    start: Time(11),
                    end: Time(201),
                }],
            },
            Content::Adjustment {
                grade: Box::new(ColorWork {
                    preset: Some(("warm".into(), 0.6)),
                    ..Default::default()
                }),
                effects: vec![json!({"id":"grain","type":"grain","amount":0.2})],
            },
            Content::Shader(Box::new(ShaderItem {
                source: "void main() { fragColor = vec4(1.0); }".into(),
                params: BTreeMap::from([("strength".into(), vec![0.5])]),
                amount: 0.8,
                fade_in: 0.2,
                fade_out: 0.3,
                region: ShaderRegion::Subject,
                param_keys: Default::default(), layer: None,
            })),
        ];
        for (index, content) in contents.into_iter().enumerate() {
            let kind = content.track_kind();
            p.tracks.push(Track {
                unsupported: Default::default(),
                id: format!("t{index}"),
                name: format!("Track {index}"),
                kind,
                visible: index != 3,
                muted: index == 2,
                items: vec![Item {
                    id: format!("x{index}"),
                    name: format!("Item {index}"),
                    start: Time::from_millis(500),
                    end: Time::from_millis(4500),
                    content,
                    hidden: false,
                    z_index: 0.25,
                    unsupported: BTreeMap::from([(
                        "futureAttr".into(),
                        json!({"a":[true,null,3]}),
                    )]),
                }], locked: Default::default(), solo: Default::default(), });
        }
        p
    }
    fn titles() -> Project {
        let p = empty();
        apply(None,&p,r#"<timeline aspect="16:9"><track id="titles" name="Titles"><text id="x" start={0} end={2} textContent="X"/><text id="y" start={2} end={4} textContent="Y"/></track></timeline>"#,Path::new("."),true).unwrap().project
    }
    fn text(item: &Item) -> &str {
        if let Content::Text { text, .. } = &item.content {
            text
        } else {
            panic!("not text")
        }
    }
    #[test]
    fn new_motion_fields_survive_a_cut_a_print_and_an_apply() {
        let base: Project = serde_json::from_value(json!({"id": "p", "name": "p",
            "canvas": {"width": 64, "height": 36, "fps": 30, "sample_rate": 48000},
            "media": {"still": {"name": "still", "path": "still.png", "type": "image", "width": 64, "height": 36}}, "tracks": []})).unwrap();
        let points = "points:[[0,0],[1,0],[1,1]]";
        let path = format!("shape:{{type:\"polygon\",{points}}},path:[{{time:0,{points}}},{{time:1.5,{points}}}]");
        let source = format!(r#"<timeline aspect="16:9">
            <track id="s"><shader id="fx" start={{0}} end={{2}} shaderComposition={{{{source:"void main() {{ fragColor = vec4(level); }}",layer:"pic",params:{{level:0.1}},
                paramKeyframes:{{level:[{{time:0,value:0.1,easing:"back-out"}},{{time:1.5,value:0.7}}]}}}}}} /></track>
            <track id="a"><image id="pic" src="still" start={{0}} end={{2}} mask={{{{{path}}}}} secondary={{{{window:{{{path}}},colorGrade:{{saturation:0}}}}}}
                shake={{{{amount:30,decay:0.5}}}} posterizeTime={{{{fps:12}}}} stretch={{{{x:0.7,y:-1}}}}
                keyframeTracks={{[{{property:"x",easing:"cubic-bezier(0.3,-0.2,0.1,1.4)",keyframes:[{{time:0,value:0.1}},{{time:1.5,value:80}}]}},
                    {{property:"cropLeft",loop:"ping-pong",keyframes:[{{time:0,value:0,easing:"hold"}},{{time:0.3,value:12.5}}]}}]}} /></track></timeline>"#);
        let mut p = apply(None, &base, source.as_str(), Path::new("."), true).unwrap().project;
        for id in ["pic", "fx"] {
            crate::ops::apply(&mut p, &crate::ops::Op::Split { item: id.into(), at: Time::from_millis(700) }).unwrap();
        }
        let window = |p: &Project, id: &str| {
            let (t, i) = crate::ops::find(p, id).unwrap();
            let Content::Image { look, .. } = &p.tracks[t].items[i].content else { unreachable!() };
            look.fx.secondary.as_ref().unwrap().window.as_ref().unwrap().path[1].time
        };
        assert_eq!((window(&p, "pic"), window(&p, "pic~2")), (Time::from_millis(1500), Time::from_millis(800)));
        let printed = print(&p, "r");
        let again = apply(Some(&p), &p, printed.as_str(), Path::new("."), true).unwrap();
        assert_eq!(again.ops, Vec::<String>::new(), "{printed}");
        assert_eq!(again.project, p);
    }

    #[test]
    fn tsx_roundtrip_every_kind_and_residual_fields() {
        let p = all_kinds();
        let source = print(&p, "r");
        assert!(source.contains("// plastic:rev r"));
        assert!(source.contains("plastic={{\"look\""));
        assert!(source.contains("textContent={\"Hello & <world>\\n\\\"quoted\\\"\"}"));
        let applied = apply(Some(&p), &p, &source, Path::new("."), true).unwrap();
        assert_eq!(applied.project, p);
        assert_eq!(applied.ops, Vec::<String>::new());
        let mut blank = p.clone();
        blank.tracks.clear();
        let from_scratch = apply(None, &blank, &source, Path::new("."), true).unwrap();
        assert_eq!(from_scratch.project, p);
        assert_eq!(from_scratch.project.item_count(), 8);
    }

    #[test]
    fn tsx_pro_effects_print_as_attributes_without_a_residual_patch() {
        let p = all_kinds();
        assert_eq!(p.problems(), Vec::<String>::new());
        let source = print(&p, "r");
        for attr in ["logInput=\"apple-log\"", "keyer={{", "mask={{", "secondary={{", "\"colorGrading\":{", "denoise={{", "sharpen={{",
            "lensCorrection={{", "directionalBlur={{", "cornerPin={{", "dropShadow={{", "stroke={{", "glow={{", "motionBlur={{",
            "deflicker={{", "faceBlur={{", "pin={{", "\"rollingShutter\":0.8", "\"model\":\"perspective\"", "speedRamp={[",
            "speedInterpolation=\"flow\"", "\"presetId\":\"morph-cut\"", "pan={-0.3}", "eq={[", "deEsser={{", "duck={{",
            "volumeKeyframes={[", "reverb={{", "delay={{", "lowPassKeyframes={[", "\"property\":\"maskFeather\"", "\"property\":\"cornerTlX\"", "\"property\":\"cornerBlY\"", "\"at\":3.2", "{\"time\":1.2,\"value\":0.25}"] {
            assert!(source.contains(attr), "{attr} missing from\n{source}");
        }
        for stored in ["\"fx\"", "\"ramp\"", "\"interpolation\"", "mask_feather", "corner_tl_x"] {
            assert!(!source.contains(stored), "{stored} leaked into\n{source}");
        }
        assert_eq!(apply(Some(&p), &p, &source, Path::new("."), true).unwrap().project, p);
    }

    #[test]
    fn tsx_stabilize_literal_roundtrips_and_is_video_only() {
        let p = all_kinds();
        let source = print(&p, "r");
        assert!(source.contains("stabilize={{"));
        assert!(source.contains("\"maxZoom\":2.0"));
        assert_eq!(apply(Some(&p), &p, &source, Path::new("."), true).unwrap().project, p);

        let non_video = r#"<timeline><track name="Titles"><text id="x" start={0} end={1} textContent="title" stabilize={{mode:"lock"}} /></track></timeline>"#;
        let error = apply(None, &empty(), non_video, Path::new("."), true).unwrap_err();
        assert!(format!("{error:#}").contains("only supported for video"), "{error:#}");
    }

    #[test]
    fn tsx_keeps_direct_unknown_attributes_separate_from_native_look_extensions() {
        let mut p = all_kinds();
        let item = &mut p.tracks[0].items[0];
        item.unsupported.insert("futureSourceAttribute".into(), json!({"enabled":true,"curve":[null,{"point":[0.2,0.8]}]}));
        let Content::Video { look, .. } = &mut item.content else { panic!("first item should be video") };
        look.extensions.insert("futureNativeLook".into(), json!({"mode":"cinematic","nested":[null,{"strength":0.4}]}));
        look.extensions.insert("futureNativeCurve".into(), json!({"points":[[0.0,0.0],[0.5,0.75],[1.0,1.0]]}));

        let source = print(&p, "r");
        assert!(source.contains("futureSourceAttribute"));
        assert!(source.contains("futureNativeLook"));
        let applied = apply(Some(&p), &p, &source, Path::new("."), true).unwrap();
        assert_eq!(applied.project, p);

        let printed_again = print(&applied.project, "r");
        let applied_again = apply(Some(&applied.project), &applied.project, &printed_again, Path::new("."), true).unwrap();
        assert_eq!(applied_again.project, p);

        let Content::Video { look, speed, .. } = &applied_again.project.tracks[0].items[0].content else { panic!("first item should be video") };
        assert_eq!(look.extensions["futureNativeLook"], json!({"mode":"cinematic","nested":[null,{"strength":0.4}]}));
        assert_eq!(look.extensions["futureNativeCurve"], json!({"points":[[0.0,0.0],[0.5,0.75],[1.0,1.0]]}));
        assert_eq!(applied_again.project.tracks[0].items[0].unsupported["futureSourceAttribute"], json!({"enabled":true,"curve":[null,{"point":[0.2,0.8]}]}));
        assert_eq!(look.radius_px, 9.0);
        assert_eq!(look.grade.as_ref().unwrap().saturation, 1.2);
        assert_eq!(look.color.sliders.as_ref().unwrap().exposure, 1.0);
        assert_eq!((speed.rate, speed.reverse), (2.0, true));
    }

    #[test]
    fn tsx_item_nits_roundtrips_and_must_be_positive() {
        let source = r#"<timeline><track name="Titles"><text id="cap" start={0} end={1} textContent="hi" nits={1000} /></track></timeline>"#;
        let p = apply(None, &empty(), source, Path::new("."), true).unwrap().project;
        let Content::Text { look, .. } = &p.tracks[0].items[0].content else { panic!("text expected") };
        assert_eq!(look.nits, Some(1000.0));
        let printed = print(&p, "r");
        assert!(printed.contains("nits={1000"), "{printed}");
        assert!(!printed.contains("\"nits\""), "nits leaked into a residual patch:\n{printed}");
        assert_eq!(apply(Some(&p), &p, &printed, Path::new("."), true).unwrap().project, p);
        assert_eq!(print(&p, "r"), printed);
        for bad in ["nits={0}", "nits={-5}"] {
            let error = apply(None, &empty(), source.replace("nits={1000}", bad), Path::new("."), true).unwrap_err();
            assert!(format!("{error:#}").contains("nits must be a finite number above 0"), "{error:#}");
        }
        // Captions have no look: `nits` stays an unrendered attribute, as the docs say.
        let caption = r#"<timeline><track name="Captions" kind="caption"><caption id="c" start={0} end={1} captionText="hi" nits={1000} /></track></timeline>"#;
        let p = apply(None, &empty(), caption, Path::new("."), true).unwrap().project;
        assert_eq!(p.tracks[0].items[0].unsupported.get("nits"), Some(&json!(1000)));
    }

    #[test]
    fn code_composition_dimensions_must_be_positive() {
        let project = empty();
        let source = r#"<timeline><track name="Graphics"><code start={0} end={1}
          codeComposition={{source: "export default () => null", width: 0, height: 16}} />
          </track></timeline>"#;
        let error = apply(None, &project, source, Path::new("."), true).unwrap_err();
        assert!(error.to_string().contains("code size must be a positive integer"), "{error}");
        let source = source.replace("width: 0", "width: 1");
        assert_eq!(apply(None, &project, &source, Path::new("."), true).unwrap().project.item_count(), 1);
    }

    #[test]
    fn shader_legacy_parameters_and_timing_survive_print_and_apply() {
        let project = empty();
        let source = r#"<timeline><track name="FX"><shader start={0} end={1}
          shaderComposition={{source: "void main() { fragColor = vec4(_gain); }",
            params: {_gain: [0.5], legacyEmpty: [], legacyLong: [1, 2, 3, 4, 5]},
            amount: 1.25, fadeIn: -0.5}} /></track></timeline>"#;
        let authored = apply(None, &project, source, Path::new("."), true).unwrap();
        let Content::Shader(shader) = &authored.project.tracks[0].items[0].content else { panic!("expected a shader") };
        assert_eq!(shader.params["_gain"], [0.5]);
        assert!(shader.params["legacyEmpty"].is_empty());
        assert_eq!(shader.params["legacyLong"], [1., 2., 3., 4., 5.]);
        assert_eq!((shader.amount, shader.fade_in), (1.25, -0.5));
        assert!(authored.diagnostics.iter().any(|d| d.message.contains("amount") && d.message.contains("0 and 1")));
        let printed = print(&authored.project, "r");
        let applied = apply(Some(&authored.project), &authored.project, &printed, Path::new("."), true).unwrap();
        assert_eq!(applied.project, authored.project);
        assert!(applied.ops.is_empty());
    }

    #[test]
    fn shader_controls_explain_the_invalid_field_and_range() {
        let project = empty();
        let source = r#"<timeline><track name="FX"><shader start={0} end={1}
          shaderComposition={{source: "void main() { fragColor = vec4(gain); }",
            params: {gain: 0.5}, controls: {gain: {min: 1, max: 0}}}} /></track></timeline>"#;
        let error = apply(None, &project, source, Path::new("."), true).unwrap_err();
        assert!(error.to_string().contains("control \"gain\" min must be less than or equal to max"), "{error}");
        let source = source.replace("min: 1, max: 0", "step: 0");
        let error = apply(None, &project, &source, Path::new("."), true).unwrap_err();
        assert!(error.to_string().contains("control \"gain\" step must be a positive number"), "{error}");
    }

    #[test]
    fn shader_template_applies_manifest_params_and_validates_controls() {
        let dir = std::env::temp_dir().join(fresh(&mut BTreeSet::new(), "plastic-shader-template"));
        std::fs::create_dir(&dir).unwrap();
        let shader = "void main() { fragColor = vec4(tint * strength, 1.); }";
        std::fs::write(dir.join("tint.glsl"), shader).unwrap();
        std::fs::write(dir.join("shaders.json"), r#"{
          "custom-name": {
            "file": "tint.glsl",
            "params": { "tint": [1, 0, 0], "strength": 0.25 },
            "controls": { "tint": { "label": "Tint", "format": "color" } }
          }
        }"#).unwrap();
        let project = empty();
        let source = r#"<timeline><track name="FX"><shader name="Tint" start={1} end={4}
          shaderComposition={{template: "tint.glsl", params: {strength: 0.5},
            amount: 0.75, fadeIn: 1, fadeOut: 0.5, region: "background"}} /></track></timeline>"#;
        let applied = apply(None, &project, source, &dir, true).unwrap();
        let Content::Shader(effect) = &applied.project.tracks[0].items[0].content else { panic!("expected a shader") };
        let (glsl, controls) = effect.source_and_controls();
        assert_eq!(glsl, shader);
        assert_eq!(serde_json::to_value(controls).unwrap(), json!({"tint":{"label":"Tint","format":"color"}}));
        assert_eq!(effect.params, BTreeMap::from([("strength".to_string(), vec![0.5]), ("tint".to_string(), vec![1., 0., 0.])]));
        assert_eq!((effect.amount, effect.fade_in, effect.fade_out, effect.region), (0.75, 1., 0.5, ShaderRegion::Background));
        assert_eq!(applied.diagnostics.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(), [
            "shader-controls: param \"strength\" has no labelled control",
        ]);
        std::fs::write(dir.join("shaders.json"), r#"{
          "tint": {
            "params": { "tint": [1, 0, 0], "strength": 0.25 },
            "controls": { "strength": { "step": -1 } }
          }
        }"#).unwrap();
        let error = apply(None, &project, source, &dir, true).unwrap_err();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(error.to_string().contains("shader control \"strength\" step must be a positive number"), "{error}");
    }

    #[test]
    fn shader_controls_survive_json_and_tsx_roundtrip() {
        let source = r#"<timeline><track name="FX"><shader start={0} end={1}
          shaderComposition={{source: "void main() { fragColor = vec4(gain); }",
            params: {gain: 0.5}, controls: {gain: {label: "Gain", min: 0.25, max: 1, step: 0.05, format: "percent"}}}} /></track></timeline>"#;
        let authored = apply(None, &empty(), source, Path::new("."), true).unwrap().project;
        let reopened: Project = serde_json::from_slice(&serde_json::to_vec(&authored).unwrap()).unwrap();
        let printed = print(&reopened, "r");
        assert!(!printed.contains("@plastic-shader-controls"));
        let applied = apply(Some(&reopened), &reopened, &printed, Path::new("."), true).unwrap();
        let Content::Shader(effect) = &applied.project.tracks[0].items[0].content else { panic!("expected a shader") };
        let (glsl, controls) = effect.source_and_controls();
        assert_eq!(glsl, "void main() { fragColor = vec4(gain); }");
        assert_eq!(json!(controls), json!({"gain":{"label":"Gain","min":0.25,"max":1.0,"step":0.05,"format":"percent"}}));
        assert_eq!(effect.params["gain"], [0.5]);
    }

    #[test]
    fn shader_defaults_keep_exact_float_through_json_and_tsx_roundtrip() {
        let source = r#"<timeline><track name="FX"><shader start={0} end={1}
          shaderComposition={{source: "void main() { fragColor = vec4(colorA, 1.0); }",
            params: {colorA: [0.2, 0.4, 0.973]}, defaults: {colorA: [0.2, 0.4, 0.973]}}} /></track></timeline>"#;
        let mut authored = apply(None, &empty(), source, Path::new("."), true).unwrap().project;
        let expected = json!(0.973_f32);
        authored.tracks[0].items[0].unsupported.insert("shaderComposition".into(), json!({
            "defaults": {"colorA": [0.2, 0.4, expected]},
        }));

        let reopened: Project = serde_json::from_slice(&serde_json::to_vec(&authored).unwrap()).unwrap();
        let printed = print(&reopened, "float");
        let round_tripped = apply(Some(&reopened), &reopened, &printed, Path::new("."), true).unwrap().project;

        assert_eq!(round_tripped.tracks[0].items[0].unsupported["shaderComposition"]["defaults"]["colorA"][2], expected);
    }

    #[test]
    fn shader_controls_already_in_glsl_survive_tsx_and_cannot_affect_the_program() {
        let glsl = "void main() { fragColor = vec4(gain); }";
        let label = "Gain */\n u_matte";
        let source = format!("{glsl}\n// @plastic-shader-controls {}", json!({"gain":{"label":label}}));
        let tsx = format!("<timeline><track name=\"FX\"><shader start={{0}} end={{1}} shaderComposition={{{}}} /></track></timeline>",
            json!({"source":source,"params":{"gain":0.5}}));
        let authored = apply(None, &empty(), &tsx, Path::new("."), true).unwrap().project;
        let Content::Shader(effect) = &authored.tracks[0].items[0].content else { panic!("expected a shader") };
        let (source, controls) = effect.source_and_controls();
        assert_eq!(source, glsl);
        assert_eq!(controls.get("gain").and_then(|c| c.label.as_deref()), Some(label));
        let comment = effect.source.lines().nth(1).unwrap();
        assert!(!comment.contains("*/") && !comment.contains("u_matte"), "{comment}");
        assert_eq!(effect.source.lines().count(), 2);
        let printed = print(&authored, "r");
        assert_eq!(apply(None, &authored, &printed, Path::new("."), true).unwrap().project, authored);
    }

    #[test]
    fn shader_control_marker_does_not_remove_uncommented_glsl_from_tsx() {
        let glsl = "void main() {}\n// @plastic-shader-controls {\n  \"gain\": {}\n}";
        let tsx = format!("<timeline><track name=\"FX\"><shader start={{0}} end={{1}} shaderComposition={{{}}} /></track></timeline>",
            json!({"source":glsl,"params":{"gain":0.5}}));
        let authored = apply(None, &empty(), &tsx, Path::new("."), true).unwrap().project;
        let Content::Shader(effect) = &authored.tracks[0].items[0].content else { panic!("expected a shader") };
        assert_eq!(effect.source_and_controls().0, glsl);
    }

    #[test]
    fn tsx_roundtrips_markers_and_merges_disjoint_marker_edits() {
        let mut base = titles();
        base.markers = vec![
            Marker {
                id: "intro".into(),
                at: Time::from_millis(500),
                name: "Intro".into(),
            },
            Marker {
                id: "outro".into(),
                at: Time::from_millis(3500),
                name: "Outro".into(),
            },
        ];
        let source = print(&base, "r");
        let roundtrip = apply(Some(&base), &base, &source, Path::new("."), true).unwrap();
        assert_eq!(roundtrip.project.markers, base.markers);
        assert!(roundtrip.ops.is_empty());

        let mut current = base.clone();
        current.markers[0].name = "Editor intro".into();
        let edited_source = source.replace("\"name\":\"Outro\"", "\"name\":\"File outro\"");
        let merged = apply(Some(&base), &current, edited_source, Path::new("."), true).unwrap();
        assert_eq!(merged.project.markers[0].name, "Editor intro");
        assert_eq!(merged.project.markers[1].name, "File outro");
        assert!(merged.conflicts.is_empty());

        let conflicting = current.clone();
        let edited = source.replace("\"name\":\"Intro\"", "\"name\":\"File intro\"");
        let preferred = apply(Some(&base), &conflicting, edited, Path::new("."), true).unwrap();
        assert_eq!(preferred.conflicts, ["marker intro"]);
        assert_eq!(preferred.project.markers[0].name, "File intro");
        let preferred_editor = apply(
            Some(&base),
            &conflicting,
            source.replace("\"name\":\"Intro\"", "\"name\":\"File intro\""),
            Path::new("."),
            false,
        )
        .unwrap();
        assert_eq!(preferred_editor.conflicts, ["marker intro"]);
        assert_eq!(preferred_editor.project.markers[0].name, "Editor intro");
    }

    #[test]
    fn tsx_marker_at_takes_the_documented_seconds_string_and_names_it_on_error() {
        let base = titles();
        let with = |markers: &str| print(&base, "r").replace("markers={[]}", &format!("markers={{{markers}}}"));
        let applied = apply(Some(&base), &base, with(r#"[{"id":"m1","at":"18.22s","name":"gap-ok"}]"#), Path::new("."), true).unwrap();
        assert_eq!(applied.project.markers[0].at, Time::from_millis(18_220));
        let err = apply(Some(&base), &base, with(r#"[{"id":"m1","at":18.22,"name":"gap-ok"}]"#), Path::new("."), true)
            .expect_err("a fractional number is not a time").to_string();
        assert!(err.contains("\"18.22s\""), "{err}");
    }

    #[test]
    fn tsx_source_without_markers_attribute_preserves_base_and_roundtrips_exact_flicks() {
        let mut base = titles();
        base.markers = vec![Marker {
            id: "late".into(),
            at: Time(i64::MAX - 1),
            name: "Near limit".into(),
        }];
        let old_source = r#"<timeline><track id="titles" name="Titles"><text id="x" start={0} end={2} textContent="X"/><text id="y" start={2} end={4} textContent="Y"/></track></timeline>"#;
        let old_noop = apply(Some(&base), &base, old_source, Path::new("."), true).unwrap();
        assert_eq!(old_noop.project.markers, base.markers);
        let mut current = base.clone();
        current.markers[0].name = "Editor name".into();
        let preserved = apply(Some(&base), &current, old_source, Path::new("."), true).unwrap();
        assert_eq!(preserved.project.markers, current.markers);

        let exact_source = print(&base, "r");
        let exact = apply(Some(&base), &base, exact_source, Path::new("."), true).unwrap();
        assert_eq!(exact.project.markers, base.markers);

        let mut empty_markers = parse(&print(&base, "r")).unwrap();
        empty_markers.root.props.insert("markers".into(), json!([]));
        let removed = apply(Some(&base), &base, empty_markers, Path::new("."), true).unwrap();
        assert!(removed.project.markers.is_empty());
        assert_eq!(removed.ops, ["removeMarker late"]);
    }

    #[test]
    fn tsx_track_flag_edits_merge_independently() {
        let base = titles();
        let mut current = base.clone();
        current.tracks[0].locked = true;
        let mut file = base.clone();
        file.tracks[0].solo = true;
        let merged = apply(
            Some(&base),
            &current,
            print(&file, "r"),
            Path::new("."),
            true,
        )
        .unwrap();
        assert!(merged.project.tracks[0].locked);
        assert!(merged.project.tracks[0].solo);
        assert!(merged.conflicts.is_empty());

    }

    #[test]
    fn tsx_rejects_unknown_timeline_attributes_and_non_string_track_names() {
        for source in [
            r#"<timeline future={true}/>"#,
            r#"<timeline><track name={42}/></timeline>"#,
        ] {
            assert!(apply(None, &empty(), source, Path::new("."), true).is_err());
        }
        let mut tree = parse(r#"<timeline><track id="t"/></timeline>"#).unwrap();
        tree.root.props.insert(
            "markers".into(),
            json!([{"id":"m", "at":0, "name":"Intro", "future":true}]),
        );
        let err = apply(None, &empty(), tree, Path::new("."), true).unwrap_err();
        assert!(err.to_string().contains("unsupported field future"));
    }

    #[test]
    fn tsx_markers_must_be_objects_not_positional_struct_arrays() {
        let err = apply(
            None,
            &empty(),
            r#"<timeline markers={[ ["m", 0, "Intro"] ]}/>"#,
            Path::new("."),
            true,
        )
        .unwrap_err();
        assert!(err.to_string().contains("markers[0] must be an object"));
    }

    #[test]
    fn tsx_rejects_invalid_builtin_track_flags_but_keeps_unknown_attributes() {
        let invalid = r#"<timeline><track id="v" locked="yes"/></timeline>"#;
        let err = apply(None, &empty(), invalid, Path::new("."), true).unwrap_err();
        assert!(err.to_string().contains("track locked must be boolean"));

        let authored = r#"<timeline><track id="v" locked={true} futureFlag="yes"/></timeline>"#;
        let applied = apply(None, &empty(), authored, Path::new("."), true).unwrap();
        assert!(applied.project.tracks[0].locked);
        let printed = parse(&print(&applied.project, "r")).unwrap();
        assert_eq!(printed.root.children[0].props["futureFlag"], json!("yes"));
    }

    #[test]
    fn tsx_track_kind_collision_round_trips_without_clobbering_native_kind() {
        let mut project = empty();
        project.tracks.push(Track {
            id: "video".into(),
            name: "Video".into(),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            unsupported: BTreeMap::from([("kind".into(), json!("future-track-kind"))]),
            items: vec![],
        });

        let source = print(&project, "fixture");
        assert!(source.contains("plastic:source-metadata:v1"), "{source}");
        assert!(source.contains("kind=\"video\""), "{source}");
        let reopened = apply(Some(&project), &project, &source, Path::new("."), true).unwrap().project;
        assert_eq!(reopened.tracks[0].kind, TrackKind::Video);
        assert_eq!(reopened.tracks[0].unsupported, project.tracks[0].unsupported);
    }

    #[test]
    fn tsx_track_metadata_survives_eval_from_header_comment() {
        let mut project = empty();
        project.tracks.push(Track {
            id: "video".into(), name: "Video".into(), kind: TrackKind::Video,
            visible: true, muted: false, locked: false, solo: false,
            unsupported: BTreeMap::from([("kind".into(), json!({"future": [1, {"ok": true}]}))]),
            items: vec![],
        });
        let source = print(&project, "fixture");
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let from_stdin = eval_tree(&repo, None, Some(&source)).unwrap();
        assert_eq!(apply(Some(&project), &project, from_stdin, Path::new("."), true).unwrap().project, project);

        let dir = std::env::temp_dir().join(fresh(&mut BTreeSet::new(), "tsx-track-metadata"));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("track.tsx");
        std::fs::write(&file, &source).unwrap();
        let from_file = eval_tree(&repo, Some(&file), None).unwrap();
        assert_eq!(apply(Some(&project), &project, from_file, Path::new("."), true).unwrap().project, project);
        let template_comment = "const note = `\\n// plastic:source-metadata:v2 {}\\n`; export default <timeline/>;";
        let plain = eval_tree(&repo, None, Some(template_comment)).unwrap();
        assert!(plain.metadata.unsupported_tracks.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tsx_source_metadata_rejects_unknown_versions() {
        let error = parse("// plastic:source-metadata:v2 {}\n<timeline/>").unwrap_err();
        assert!(error.to_string().contains("unsupported Plastic source metadata version v2"));
    }

    #[test]
    fn tsx_track_legacy_unknown_values_and_invalid_names_remain_lossless() {
        let mut project = empty();
        project.tracks.push(Track {
            id: "video".into(),
            name: "Video".into(),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            unsupported: BTreeMap::from([
                ("plasticTrack".into(), json!({"legacy":"object"})),
                ("future-flag".into(), json!("legacy-string")),
                ("__proto__".into(), json!({"safe":true})),
            ]),
            items: vec![],
        });

        let source = print(&project, "fixture");
        assert!(!source.contains("plastic:source-metadata"), "{source}");
        let reopened = apply(Some(&project), &project, &source, Path::new("."), true).unwrap().project;
        assert_eq!(reopened.tracks[0].unsupported, project.tracks[0].unsupported);
    }

    #[test]
    fn tsx_roundtrip_code_object_asset() {
        let mut p = all_kinds();
        let MediaKind::Code { assets, .. } = &mut p.media.get_mut("c").unwrap().kind else { panic!() };
        assets.insert("clip".into(), AssetRef::new("v", 12.5, true));
        let source = print(&p, "r");
        assert!(source.contains(r#"\"clip\":{\"in\":12.5,\"loop\":true,\"src\":\"v\"}"#) || source.contains("12.5"), "{source}");
        let applied = apply(Some(&p), &p, &source, Path::new("."), true).unwrap();
        assert_eq!(applied.project, p);
        assert_eq!(applied.ops, Vec::<String>::new());
        let mut blank = p.clone();
        blank.tracks.clear();
        assert_eq!(apply(None, &blank, &source, Path::new("."), true).unwrap().project, p);
    }
    #[test]
    fn tsx_roundtrip_matted_asset() {
        let mut p = all_kinds();
        let MediaKind::Code { assets, .. } = &mut p.media.get_mut("c").unwrap().kind else { panic!() };
        assets.insert("walker".into(), AssetRef::new("v", 0.0, false).with_matte(true));
        let source = print(&p, "r");
        let applied = apply(Some(&p), &p, &source, Path::new("."), true).unwrap();
        let MediaKind::Code { assets, .. } = &applied.project.media["c"].kind else { panic!() };
        assert!(assets["walker"].matte(), "{source}");
        assert_eq!(applied.project, p);
    }
    #[test]
    #[ignore = "local 42.5-minute project; run with --include-ignored"]
    fn tsx_roundtrip_mah4() {
        if !Path::new(MAH4).join("project.json").exists() {
            eprintln!("missing local mah4 fixture");
            return;
        }
        let p = Project::load(Path::new(MAH4)).unwrap();
        assert_eq!(p.item_count(), 5111);
        let applied = apply(Some(&p), &p, print(&p, "r"), Path::new(MAH4), true).unwrap();
        assert_eq!(applied.project, p);
        assert_eq!(applied.ops, Vec::<String>::new());
    }
    #[test]
    fn tsx_edit_delete_and_add_are_item_scoped() {
        let p = titles();
        let source = print(&p, "r");
        let applied = apply(
            Some(&p),
            &p,
            source.replace("textContent=\"Y\"", "textContent=\"Edited\""),
            Path::new("."),
            true,
        )
        .unwrap();
        assert_eq!(applied.ops, ["updateItem y"]);
        assert_eq!(applied.project.tracks[0].items[0], p.tracks[0].items[0]);
        assert_eq!(text(&applied.project.tracks[0].items[1]), "Edited");
        let mut tree = parse(&source).unwrap();
        tree.root.children[0].children.remove(1);
        let removed = apply(Some(&p), &p, tree, Path::new("."), true).unwrap();
        assert_eq!(removed.ops, ["removeItem y"]);
        assert_eq!(removed.project.item_count(), 1);
        let source = source.replace(
            "    </track>",
            r#"<text start={4} end={5} textContent="New"/>    </track>"#,
        );
        let added = apply(Some(&p), &p, source, Path::new("."), true).unwrap();
        assert_eq!(added.ops.len(), 1);
        assert_eq!(added.project.item_count(), 3);
        assert_eq!(text(&added.project.tracks[0].items[2]), "New");
        assert!(!["x", "y", ""].contains(&added.project.tracks[0].items[2].id.as_str()));
    }
    #[test]
    fn tsx_three_way_preserves_editor_and_resolves_conflicts() {
        let b = titles();
        let mut c = b.clone();
        c.tracks[0].items[0].start = Time::from_millis(500);
        let source = print(&b, "r").replace("textContent=\"Y\"", "textContent=\"File\"");
        let merged = apply(Some(&b), &c, &source, Path::new("."), true).unwrap();
        assert_eq!(
            merged.project.tracks[0].items[0].start,
            Time::from_millis(500)
        );
        assert_eq!(text(&merged.project.tracks[0].items[1]), "File");
        assert_eq!(merged.ops, ["updateItem y"]);
        assert!(merged.conflicts.is_empty());
        c.tracks[0].items[1].end = Time::from_millis(4500);
        let file = apply(Some(&b), &c, &source, Path::new("."), true).unwrap();
        assert_eq!(file.conflicts, ["y"]);
        assert_eq!(file.project.tracks[0].items[1].end, Time::from_millis(4000));
        assert_eq!(text(&file.project.tracks[0].items[1]), "File");
        let editor = apply(Some(&b), &c, &source, Path::new("."), false).unwrap();
        assert_eq!(editor.conflicts, ["y"]);
        assert_eq!(editor.project, c);
        assert_eq!(editor.ops.len(), 0);
    }
    #[test]
    fn tsx_pending_fill_keeps_id_and_clears_hidden() {
        let p = empty();
        let pending=apply(None,&p,r#"<timeline><track><code name="Lower third" start={0.5} end={4} pending /></track></timeline>"#,Path::new("."),true).unwrap();
        assert_eq!(pending.pending, 1);
        let item = &pending.project.tracks[0].items[0];
        assert!(item.hidden);
        assert_eq!(item.unsupported["pending"], true);
        let source = print(&pending.project, "r");
        assert!(source.contains("        pending\n"));
        let mut tree = parse(&source.replace("        pending\n", "")).unwrap();
        tree.root.children[0].children[0].props.insert("codeComposition".into(),json!({"source":"export default () => <div>Lower third</div>","width":1920,"height":1080}));
        let filled = apply(
            Some(&pending.project),
            &pending.project,
            tree,
            Path::new("."),
            true,
        )
        .unwrap();
        assert_eq!(filled.pending, 0);
        assert_eq!(filled.ops, [format!("updateItem {}", item.id)]);
        assert!(!filled.project.tracks[0].items[0].hidden);
        assert_eq!(filled.project.tracks[0].items[0].id, item.id);
        let media = filled.project.tracks[0].items[0].content.media().unwrap();
        let MediaKind::Code { source, .. } = &filled.project.media[media].kind else {
            panic!()
        };
        assert_eq!(source, "export default () => <div>Lower third</div>");
    }
    #[test]
    #[ignore = "real bundle; run with --include-ignored"]
    fn tsx_bundle_fixture_5111_items() {
        let dir = fixture();
        if !dir.join("timeline.tsx").exists() {
            eprintln!("missing the reference editor fixture");
            return;
        }
        let mut p = crate::bundle::import_bundle(&dir).unwrap().project;
        p.tracks.clear();
        let source = std::fs::read_to_string(dir.join("timeline.tsx")).unwrap();
        let tree = parse(&source).unwrap();
        let applied = apply(None, &p, tree, &dir, true).unwrap();
        assert_eq!(applied.project.item_count(), 5111);
        assert_eq!(applied.project.tracks.len(), 8);
        assert_eq!(applied.project.problems(), Vec::<String>::new());
        let first = &applied.project.tracks[0].items[0];
        let Content::Caption { words, .. } = &first.content else {
            panic!()
        };
        assert_eq!(words[0].text, "I");
        assert_eq!(words[0].end, Time::from_millis(150));
    }
    #[test]
    fn tsx_errors_are_atomic_and_line_numbered() {
        let p = titles();
        let original = p.clone();
        let err =
            parse("<timeline>\n<track><text start={a+1} end={2}/></track></timeline>").unwrap_err();
        assert!(err.to_string().contains("line 2"));
        let err=apply(None,&p,"<timeline>\n<track><potato start={0} end={1}/><clip start={0} end={2} src=\"missing.mp4\"/></track></timeline>",Path::new("."),true).unwrap_err();
        assert!(err.to_string().contains("line 2"));
        assert!(err.to_string().contains("unknown element <potato>"));
        assert!(err.to_string().contains("unknown media"));
        assert_eq!(
            err.downcast_ref::<SourceError>().unwrap().diagnostics.len(),
            2
        );
        assert_eq!(p, original);
    }
    #[test]
    fn zindex_that_hides_a_higher_track_overlay_warns_on_its_line() {
        let source = r#"<timeline>
          <track><text id="halftone" start={0} end={6} textContent="H"/></track>
          <track><text id="g1" start={0} end={3} zIndex={1} textContent="1"/><text id="g2" start={3} end={6} zIndex={2} textContent="2"/></track>
        </timeline>"#;
        let a = apply(None, &empty(), source, Path::new("."), true).unwrap();
        let z: Vec<_> = a.diagnostics.iter().filter(|d| d.message.starts_with("z-order")).collect();
        assert_eq!(z.len(), 2, "{:?}", a.diagnostics);
        assert!(z.iter().all(|d| d.severity == "warning" && d.line == 2));
        assert!(z[0].message.contains("g1") && z[0].message.contains("halftone") && z[0].message.contains("0.000–3.000s"), "{}", z[0].message);
    }
    #[test]
    fn tsx_escapes_comments_entities_and_literal_forms() {
        let p = empty();
        let source = r#"// comment
        export default (<timeline><track>{/* comment */}<text start={0} end={1} textContent="a\nb\u201c" future={{single:'ok', nested:[true,false,null,-1,2.5,],}}/><text start={1} end={2} textContent={"a\nb\u201c\uD83D\uDE00"}/><text start={2} end={3} textContent="A &amp; B &lt; C &#x1f600;"/></track></timeline>);"#;
        let a = apply(None, &p, source, Path::new("."), true).unwrap();
        assert_eq!(a.diagnostics.len(), 1);
        assert_eq!(a.diagnostics[0].severity, "warning");
        assert_eq!(a.diagnostics[0].line, 2);
        assert!(a.diagnostics[0].message.contains("literal-escape"));
        assert_eq!(text(&a.project.tracks[0].items[0]), "a\\nb\\u201c");
        assert_eq!(text(&a.project.tracks[0].items[1]), "a\nb“😀");
        assert_eq!(text(&a.project.tracks[0].items[2]), "A & B < C 😀");
        assert_eq!(
            a.project.tracks[0].items[0].unsupported["future"],
            json!({"single":"ok","nested":[true,false,null,-1,2.5]})
        );
    }
    #[test]
    fn tsx_code_asset_error_names_the_keys_it_reads() {
        let source = r#"export default (<timeline><track><code start={0} end={1} codeComposition={{source: "export default () => null", width: 8, height: 8, assets: {walker: {clip: "x"}}}} /></track></timeline>);"#;
        let error = format!("{:#}", apply(None, &empty(), source, Path::new("."), true).unwrap_err());
        assert!(error.contains("code asset walker needs a media id") && error.contains("src:"), "{error}");
    }
    #[test]
    fn tsx_template_literals_without_substitutions_are_strings() {
        let p = empty();
        let source = "export default (<timeline><track><text start={0} end={1} textContent={`two\nlines`} future={{code:`a \\${b} \\` c`}}/></track></timeline>);";
        let a = apply(None, &p, source, Path::new("."), true).unwrap();
        assert_eq!(text(&a.project.tracks[0].items[0]), "two\nlines");
        assert_eq!(a.project.tracks[0].items[0].unsupported["future"], json!({"code": "a ${b} ` c"}));
        let source = "export default (<timeline><track><text start={0} end={1} textContent={`a ${b}`}/></track></timeline>);";
        let error = apply(None, &p, source, Path::new("."), true).unwrap_err().to_string();
        assert!(error.contains("template literal substitutions"), "{error}");
        let source = "export default (<timeline><track><text start={0} end={1} future={{x: width * 2}}/></track></timeline>);";
        let error = apply(None, &p, source, Path::new("."), true).unwrap_err().to_string();
        assert!(error.contains("found `width * 2}}"), "{error}");
    }
    #[test]
    fn tsx_template_literal_backslash_parity_before_interpolation() {
        let p = empty();
        let rejected = r#"export default (<timeline><track><text start={0} end={1} textContent={`a\\${x}`}/></track></timeline>);"#;
        let error = apply(None, &p, rejected, Path::new("."), true).unwrap_err().to_string();
        assert!(error.contains("template literal substitutions"), "{error}");
        let accepted = r#"export default (<timeline><track><text start={0} end={1} textContent={`a\\\${x}`}/></track></timeline>);"#;
        let applied = apply(None, &p, accepted, Path::new("."), true).unwrap();
        assert_eq!(text(&applied.project.tracks[0].items[0]), r"a\${x}");
    }
    #[test]
    fn tsx_template_literal_crlf_normalization_and_line_continuations() {
        let source = "<timeline>\r\n<track><text start={0} end={1} textContent={`a\r\nb\\\r\nc`}/>\r\n<text id=\"after\" start={1} end={2} textContent={\"x\\\r\ny\"}/></track></timeline>";
        let tree = parse(source).unwrap();
        assert_eq!(tree.root.children[0].children[1].line, 5);
        let applied = apply(None, &empty(), tree, Path::new("."), true).unwrap();
        assert_eq!(text(&applied.project.tracks[0].items[0]), "a\nbc");
        assert_eq!(text(&applied.project.tracks[0].items[1]), "xy");

        let bare_cr = "<timeline>\n<track><text start={0} end={1} textContent={`a\rb\\\rc`}/>\n<text id=\"after\" start={1} end={2} textContent=\"ok\"/></track></timeline>";
        let tree = parse(bare_cr).unwrap();
        assert_eq!(tree.root.children[0].children[1].line, 5);
        let applied = apply(None, &empty(), tree, Path::new("."), true).unwrap();
        assert_eq!(text(&applied.project.tracks[0].items[0]), "a\nbc");
    }
    #[test]
    fn tsx_expression_fallback_reports_full_unparsed_snippet() {
        let p = empty();
        for (expr, expected) in [
            ("end - 1", "found `end - 1}"),
            ("1+2", "found `1+2}"),
            ("-width", "found `-width}"),
        ] {
            let source = format!(
                "export default (<timeline><track><text start={{{expr}}} end={{4}} textContent=\"x\"/></track></timeline>);"
            );
            let error = apply(None, &p, source, Path::new("."), true).unwrap_err().to_string();
            assert!(error.contains(expected), "expr={expr}, error={error}");
        }
    }
    #[test]
    fn tsx_code_asset_media_key_resolves_offset_and_loop() {
        let mut p = empty();
        p.media.insert(
            "v1".into(),
            Media {
                name: "clip.mp4".into(),
                path: PathBuf::from("/media/clip.mp4"),
                kind: MediaKind::Video {
                    width: 1920,
                    height: 1080,
                    duration: Time::from_millis(10_000),
                    has_audio: true,
                },
            },
        );
        let source = r#"export default (<timeline><track><code id="g" start={0} end={2} codeComposition={{source: "export default () => null", width: 8, height: 8, assets: {walker: {media: "v1", in: 1.5, loop: true}}}} /></track></timeline>);"#;
        let a = apply(None, &p, source, Path::new("."), true).unwrap();
        let media_id = a.project.tracks[0].items[0].content.media().unwrap();
        let MediaKind::Code { assets, .. } = &a.project.media[media_id].kind else {
            panic!("expected code media");
        };
        assert_eq!(assets.get("walker"), Some(&AssetRef::new("v1", 1.5, true)));
        assert_eq!(a.project.problems(), Vec::<String>::new());
    }
    #[test]
    fn tsx_provisional_code_asset_upgrades_when_lower_track_clips_same_new_file() {
        let dir = std::env::temp_dir().join(fresh(&mut BTreeSet::new(), "plastic-tsx-code-clip"));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("new.mp4");
        std::fs::write(&file, b"provisional").unwrap();
        let source = r#"export default (<timeline>
          <track id="gfx"><code id="g" start={0} end={2} codeComposition={{source: "export default () => null", width: 8, height: 8, assets: {bg: {media: "./new.mp4"}}}} /></track>
          <track id="vid"><clip id="c1" start={0} end={2} src="./new.mp4" /><clip id="c2" start={2} end={6} src="./new.mp4" /></track>
        </timeline>);"#;
        let a = apply(None, &empty(), source, &dir, true).unwrap();
        assert_eq!(a.project.problems(), Vec::<String>::new());
        assert_eq!(a.ingest, [std::fs::canonicalize(&file).unwrap()]);
        let clip_media = a.project.tracks[1].items[0].content.media().unwrap();
        assert_eq!(a.project.tracks[1].items[1].content.media(), Some(clip_media));
        assert!(matches!(
            a.project.media[clip_media].kind,
            MediaKind::Video { duration, has_audio: true, .. } if duration == Time::from_millis(6000)
        ));
        assert!(!a.diagnostics.iter().any(|d| d.message.contains("source-overrun")));

        let mut probed = empty();
        probed.media.insert(
            "existing-img".into(),
            Media {
                name: "new.mp4".into(),
                path: std::fs::canonicalize(&file).unwrap(),
                kind: MediaKind::Image { width: 32, height: 32 },
            },
        );
        let err = apply(
            None,
            &probed,
            r#"<timeline><track><clip id="c1" start={0} end={2} src="./new.mp4"/></track></timeline>"#,
            &dir,
            true,
        )
        .unwrap_err();
        assert!(err.to_string().contains("wrong media kind"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn tsx_eval_map_adds_five_titles_from_stdin_and_file() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = r#"const names: string[] = ['A','B','C','D','E']; console.log('generator log'); export default <timeline><track>{names.map((name, i) => <text key={i} start={i} end={i+1} textContent={name}/>)}</track></timeline>;"#;
        let tree = eval_tree(&repo, None, Some(source)).unwrap();
        let a = apply(None, &empty(), tree, Path::new("."), true).unwrap();
        assert_eq!(a.project.item_count(), 5);
        assert_eq!(
            a.ops.iter().filter(|op| op.starts_with("addItem")).count(),
            5
        );
        assert_eq!(
            a.project.tracks[0]
                .items
                .iter()
                .map(text)
                .collect::<Vec<_>>(),
            ["A", "B", "C", "D", "E"]
        );
        assert_eq!(a.project.tracks[0].items[4].start, Time::from_millis(4000));
        assert!(!a.project.tracks[0].items[0].unsupported.contains_key("key"));
        let dir = std::env::temp_dir().join(format!(
            "plastic-tsx-eval-{}",
            fresh(&mut BTreeSet::new(), "test")
        ));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("generator.tsx");
        std::fs::write(&file, source).unwrap();
        let from_file = apply(
            None,
            &empty(),
            eval_tree(&repo, Some(&file), None).unwrap(),
            &dir,
            true,
        )
        .unwrap();
        assert_eq!(from_file.project.item_count(), 5);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(
            eval_tree(&repo, None, Some("throw new Error('broken generator')"))
                .unwrap_err()
                .to_string()
                .contains("broken generator")
        );
    }

    #[test]
    fn tsx_id_replacement_deletion_conflicts_and_concurrent_adds() {
        let b = titles();
        let mut c = b.clone();
        c.tracks[0].items[0].start = Time::from_millis(500);
        let mut tree = parse(&print(&b, "r")).unwrap();
        tree.root.children[0].children[0]
            .props
            .insert("id".into(), json!("replacement"));
        let replaced = apply(Some(&b), &c, &tree, Path::new("."), true).unwrap();
        assert_eq!(replaced.conflicts, ["x"]);
        assert_eq!(replaced.ops, ["removeItem x", "addItem replacement"]);
        assert_eq!(
            replaced.project.tracks[0]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            ["replacement", "y"]
        );
        let kept = apply(Some(&b), &c, &tree, Path::new("."), false).unwrap();
        assert_eq!(kept.conflicts, ["x"]);
        assert_eq!(kept.project.item_count(), 3);
        assert_eq!(
            kept.project.tracks[0].items[0].start,
            Time::from_millis(500)
        );
        let mut gui_added = c.tracks[0].items[0].clone();
        gui_added.id = "gui-add".into();
        c.tracks[0].items.push(gui_added);
        let same = apply(Some(&b), &c, print(&b, "r"), Path::new("."), true).unwrap();
        assert_eq!(same.project, c);
        assert_eq!(same.ops.len(), 0);
    }
    #[test]
    fn tsx_media_names_stems_ambiguity_and_paths_without_copying() {
        let mut p = empty();
        p.media.insert(
            "image-id".into(),
            Media {
                name: "photo.png".into(),
                path: "/existing/photo.png".into(),
                kind: MediaKind::Image {
                    width: 32,
                    height: 16,
                },
            },
        );
        for src in ["image-id", "photo.png", "photo"] {
            let source = format!(
                "<timeline><track><image start={{0}} end={{1}} src=\"{src}\"/></track></timeline>"
            );
            let a = apply(None, &p, source, Path::new("."), true).unwrap();
            assert_eq!(
                a.project.tracks[0].items[0].content.media(),
                Some("image-id")
            );
            assert!(a.ingest.is_empty());
        }
        p.media.insert("other".into(), p.media["image-id"].clone());
        let e = apply(
            None,
            &p,
            r#"<timeline><track><image start={0} end={1} src="photo.png"/></track></timeline>"#,
            Path::new("."),
            true,
        )
        .unwrap_err();
        assert!(e.to_string().contains("ambiguous media"));
        assert!(e.to_string().contains("line 1"));
        let dir = std::env::temp_dir().join(fresh(&mut BTreeSet::new(), "plastic-tsx-path"));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("photo.png");
        std::fs::write(&file, b"read-only source sentinel").unwrap();
        let source = r#"<timeline><track><image start={0} end={1} src="./photo.png"/><image start={1} end={2} src="./photo.png"/></track></timeline>"#;
        let a = apply(None, &empty(), source, &dir, true).unwrap();
        assert_eq!(a.ingest, [std::fs::canonicalize(&file).unwrap()]);
        assert_eq!(a.project.media.len(), 1);
        assert_eq!(a.project.item_count(), 2);
        assert_eq!(std::fs::read(&file).unwrap(), b"read-only source sentinel");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(a.project.problems(), Vec::<String>::new());
        let absolute = format!(
            "<timeline><track><image start={{0}} end={{1}} src={{{}}}/></track></timeline>",
            json!(file)
        );
        let a = apply(None, &empty(), absolute, &dir, true).unwrap();
        assert_eq!(a.ingest.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn tsx_partial_transforms_reserved_unsupported_and_warning_errors() {
        let p = empty();
        let source = r#"<timeline><track><text start={0} end={1} textContent="Partial" transform={{x:10}} crop={{left:5}}/></track></timeline>"#;
        let a = apply(None, &p, source, Path::new("."), true).unwrap();
        let Content::Text { look, .. } = &a.project.tracks[0].items[0].content else {
            panic!()
        };
        assert_eq!(look.transform.x, 10.);
        assert_eq!(look.transform.scale, 1.);
        assert_eq!(look.crop.left, 5.);
        let shear = r#"<timeline><track><text start={0} end={1} textContent="Partial" transform={{x:10,shear_x:2}}/></track></timeline>"#;
        assert!(apply(None, &empty(), shear, Path::new("."), true).is_err());
        let residual_patch = r#"<timeline><track><text start={0} end={1} textContent="Partial" plastic={{look:{transform:{shear_x:2}}}}/></track></timeline>"#;
        assert!(apply(None, &empty(), residual_patch, Path::new("."), true).is_err());
        let mut p = a.project;
        p.tracks[0].items[0].unsupported = BTreeMap::from([
            ("plastic".into(), json!({"future":true})),
            ("key".into(), json!(3)),
            ("colorGrade.lut".into(), json!({"file":"missing.cube"})),
        ]);
        let a = apply(Some(&p), &p, print(&p, "r"), Path::new("."), true).unwrap();
        assert_eq!(a.project, p);
        assert_eq!(a.ops.len(), 0);
        let err=parse(r#"<timeline><track><text start={0} end={1} textContent="a\nb"/><text start={x}/></track></timeline>"#).unwrap_err();
        let diagnostics = &err.downcast_ref::<SourceError>().unwrap().diagnostics;
        assert_eq!(diagnostics.len(), 2);
        assert_eq!(diagnostics[0].severity, "warning");
        assert_eq!(diagnostics[1].severity, "error");
    }

    #[test]
    fn tsx_code_media_edits_are_item_conflicts_and_do_not_mutate_shared_assets() {
        let b = all_kinds();
        let mut c = b.clone();
        let MediaKind::Code { source, .. } = &mut c.media.get_mut("c").unwrap().kind else {
            panic!()
        };
        *source = "export default () => <div>Editor</div>".into();
        let unchanged = apply(Some(&b), &c, print(&b, "r"), Path::new("."), true).unwrap();
        assert_eq!(unchanged.project, c);
        assert_eq!(unchanged.ops.len(), 0);
        let mut tree = parse(&print(&b, "r")).unwrap();
        tree.root.children[2].children[0].props["codeComposition"]["source"] =
            json!("export default () => <div>File</div>");
        let file = apply(Some(&b), &c, &tree, Path::new("."), true).unwrap();
        assert_eq!(file.conflicts, ["x2"]);
        assert_eq!(file.ops, ["updateItem x2"]);
        assert_eq!(file.project.media["c"], c.media["c"]);
        let id = file.project.tracks[2].items[0].content.media().unwrap();
        let MediaKind::Code { source, .. } = &file.project.media[id].kind else {
            panic!()
        };
        assert_eq!(source, "export default () => <div>File</div>");
        let editor = apply(Some(&b), &c, &tree, Path::new("."), false).unwrap();
        assert_eq!(editor.conflicts, ["x2"]);
        assert_eq!(editor.project, c);
        assert_eq!(editor.ops.len(), 0);
    }
    #[test]
    fn tsx_rejected_item_edit_does_not_resurrect_deleted_track() {
        let base = titles();
        let mut current = base.clone();
        current.tracks.clear();
        let source = print(&base, "r").replace("textContent=\"X\"", "textContent=\"File\"");
        let applied = apply(Some(&base), &current, source, Path::new("."), false).unwrap();
        assert_eq!(applied.conflicts, ["x"]);
        assert_eq!(applied.project, current);
        assert!(applied.ops.is_empty());
    }

    #[test]
    fn tsx_file_winner_restores_pinned_code_on_an_item_only_edit() {
        let base = all_kinds();
        let mut current = base.clone();
        let MediaKind::Code { source, .. } = &mut current.media.get_mut("c").unwrap().kind else {
            panic!()
        };
        *source = "export default () => <div>Editor</div>".into();
        let mut tree = parse(&print(&base, "r")).unwrap();
        tree.root.children[2].children[0]
            .props
            .insert("name".into(), json!("File name"));
        let applied = apply(Some(&base), &current, &tree, Path::new("."), true).unwrap();
        assert_eq!(applied.conflicts, ["x2"]);
        let id = applied.project.tracks[2].items[0].content.media().unwrap();
        assert_eq!(applied.project.media[id].kind, base.media["c"].kind);
        assert_eq!(applied.project.media["c"], current.media["c"]);
        let retried = apply(Some(&base), &applied.project, tree, Path::new("."), true).unwrap();
        assert_eq!(retried.project, applied.project);
        assert!(retried.ops.is_empty());
    }

    #[test]
    fn tsx_pathlike_media_names_roundtrip_by_id() {
        for name in [
            "./missing.png",
            "../missing.png",
            "~/missing.png",
            "/missing.png",
        ] {
            let mut project = all_kinds();
            project.media.get_mut("i").unwrap().name = name.into();
            let applied = apply(
                Some(&project),
                &project,
                print(&project, "r"),
                Path::new("."),
                true,
            )
            .unwrap();
            assert_eq!(applied.project, project);
            assert!(applied.ops.is_empty());
        }
    }

    #[test]
    fn tsx_new_editor_media_id_does_not_shadow_pinned_media_name() {
        let base = all_kinds();
        let mut current = base.clone();
        let mut added = current.media["i"].clone();
        added.path = "/new/editor-image.png".into();
        added.name = "new-image.png".into();
        current.media.insert("i.media".into(), added);
        let applied = apply(
            Some(&base),
            &current,
            print(&base, "r"),
            Path::new("."),
            true,
        )
        .unwrap();
        assert_eq!(
            applied.project.tracks[1].items[0].content.media(),
            Some("i")
        );
        assert_eq!(applied.project, current);
        assert!(applied.ops.is_empty());
    }

    #[test]
    fn tsx_canvas_attribute_error_names_the_canvas_command() {
        let err = apply(None, &empty(), "<timeline fps={24}><track></track></timeline>".to_string(), Path::new("."), true)
            .expect_err("fps is rejected")
            .to_string();
        assert!(err.contains("plastic project canvas"), "{err}");
    }

    #[test]
    fn tsx_malformed_keyframes_return_diagnostics_without_panicking() {
        for value in ["[1]", r#"[{property:'x',keyframes:[1]}]"#] {
            let source = format!(
                "<timeline><track><text id=\"x\" start={{0}} end={{1}} keyframeTracks={{{value}}}/></track></timeline>"
            );
            let outcome =
                std::panic::catch_unwind(|| apply(None, &empty(), source, Path::new("."), true));
            assert!(outcome.is_ok(), "malformed keyframes panicked: {value}");
            assert!(outcome.unwrap().is_err());
        }
    }

    #[test]
    fn tsx_concurrent_track_additions_preserve_editor_stacking() {
        let mut base = titles();
        let mut bottom = base.tracks[0].clone();
        bottom.id = "bottom".into();
        bottom.items.clear();
        base.tracks.push(bottom.clone());
        let mut current = base.clone();
        let mut editor = bottom.clone();
        editor.id = "editor".into();
        current.tracks.insert(1, editor);
        let mut file = base.clone();
        bottom.id = "file".into();
        file.tracks.push(bottom);
        let applied = apply(
            Some(&base),
            &current,
            print(&file, "r"),
            Path::new("."),
            true,
        )
        .unwrap();
        assert_eq!(
            applied
                .project
                .tracks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["titles", "editor", "bottom", "file"]
        );
    }

    #[test]
    fn tsx_multiple_new_tracks_follow_file_neighbour_order() {
        let base = titles();
        let mut current = base.clone();
        let mut editor = base.tracks[0].clone();
        editor.id = "editor".into();
        editor.items.clear();
        current.tracks.insert(0, editor.clone());
        let mut file = base.clone();
        for id in ["new2", "new1"] {
            let mut track = editor.clone();
            track.id = id.into();
            file.tracks.insert(0, track);
        }
        let applied = apply(
            Some(&base),
            &current,
            print(&file, "r"),
            Path::new("."),
            true,
        )
        .unwrap();
        assert_eq!(
            applied
                .project
                .tracks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["editor", "new1", "new2", "titles"]
        );
    }

    #[test]
    fn tsx_track_metadata_conflicts_honor_editor_preference() {
        let mut base = titles();
        base.tracks[0].items.clear();
        let mut current = base.clone();
        current.tracks[0].name = "Editor".into();
        let deleted = apply(Some(&base), &current, "<timeline/>", Path::new("."), false).unwrap();
        assert_eq!(deleted.project, current);
        assert_eq!(deleted.conflicts, ["track titles"]);
        let mut file = base.clone();
        file.tracks[0].name = "File".into();
        let empty_base = empty();
        let collided = apply(
            Some(&empty_base),
            &current,
            print(&file, "r"),
            Path::new("."),
            false,
        )
        .unwrap();
        assert_eq!(collided.project, current);
        assert_eq!(collided.conflicts, ["track titles"]);
    }

    #[test]
    fn tsx_track_order_conflicts_honor_editor_preference() {
        let mut base = titles();
        base.tracks[0].items.clear();
        for id in ["middle", "bottom"] {
            let mut track = base.tracks[0].clone();
            track.id = id.into();
            base.tracks.push(track);
        }
        let mut current = base.clone();
        current.tracks.swap(0, 1);
        let mut file = base.clone();
        file.tracks.swap(1, 2);
        let applied = apply(
            Some(&base),
            &current,
            print(&file, "r"),
            Path::new("."),
            false,
        )
        .unwrap();
        assert_eq!(applied.project, current);
        assert_eq!(applied.conflicts, ["track order"]);
    }

    #[test]
    fn tsx_print_preserves_large_times_and_unsupported_attributes() {
        let mut project = titles();
        project.tracks[0].items.truncate(1);
        let item = &mut project.tracks[0].items[0];
        item.start = Time(i64::MAX - 2);
        item.end = Time(i64::MAX - 1);
        item.unsupported = BTreeMap::from([
            ("future".into(), json!({"nested":[null,true,4]})),
            ("textContent".into(), json!({"reserved":true})),
            ("dotted.key".into(), json!("value")),
        ]);
        assert!(project.problems().is_empty());
        let applied = apply(
            Some(&project),
            &project,
            print(&project, "r"),
            Path::new("."),
            true,
        )
        .unwrap();
        assert_eq!(applied.project, project);
        assert!(applied.ops.is_empty());
    }

    #[test]
    fn tsx_color_label_round_trips_and_null_clears_it() {
        let mut project = titles();
        project.tracks[0].items.truncate(1);
        project.tracks[0].items[0].unsupported.insert("colorLabel".into(), json!("red"));
        assert!(project.tracks[0].items[0].inert_source_attribute("colorLabel"));
        let source = print(&project, "r");
        assert!(source.contains("colorLabel=\"red\""));
        let applied = apply(Some(&project), &project, source, Path::new("."), true).unwrap();
        assert_eq!(applied.project, project);
        assert_eq!(applied.project.tracks[0].items[0].color_label(), Some("red"));

        project.tracks[0].items[0].unsupported.insert("colorLabel".into(), Value::Null);
        let source = print(&project, "r");
        assert!(!source.contains("colorLabel"));
        let applied = apply(Some(&project), &project, source, Path::new("."), true).unwrap();
        assert!(applied.ops.is_empty());
        assert_eq!(applied.project.tracks[0].items[0].color_label(), None);
    }

    #[test]
    fn tsx_print_does_not_overflow_when_caption_word_times_are_invalid() {
        let mut project = titles();
        project.tracks[0].kind = TrackKind::Caption;
        project.tracks[0].items = vec![serde_json::from_value(json!({
            "id":"caption","name":"Caption","start":i64::MAX - 2,"end":i64::MAX,
            "type":"caption","text":"overflow","words":[{"text":"overflow","start":0,"end":3}],
            "style":{"preset":"word-pop","highlight":"#ffffff","segments":[{"text":"overflow","start":0,"end":3,"words":[{"text":"overflow","start":0,"end":3}]}]}
        })).unwrap()];

        assert!(project
            .problems()
            .iter()
            .any(|p| p.contains("caption word time overflows")));
        let source = print(&project, "r");
        assert!(source.contains("captionWordTimings"));
        assert!(source.contains("overflow"));
    }

    #[test]
    fn tsx_unchanged_source_does_not_restore_deleted_code_assets() {
        let mut base = all_kinds();
        base.media.insert(
            "asset-only".into(),
            Media {
                name: "asset-only.png".into(),
                path: PathBuf::from("/media/asset-only.png"),
                kind: MediaKind::Image {
                    width: 320,
                    height: 180,
                },
            },
        );
        let MediaKind::Code { assets, .. } = &mut base.media.get_mut("c").unwrap().kind else {
            panic!()
        };
        assets.insert("only-code-uses-this".into(), "asset-only".into());
        let mut current = base.clone();
        current.media.remove("asset-only");
        let MediaKind::Code { assets, .. } = &mut current.media.get_mut("c").unwrap().kind else {
            panic!()
        };
        assets.remove("only-code-uses-this");
        assert!(current.problems().is_empty());
        let applied = apply(
            Some(&base),
            &current,
            print(&base, "r"),
            Path::new("."),
            true,
        )
        .unwrap();
        assert_eq!(applied.project, current);
        assert!(!applied.project.media.contains_key("asset-only"));
    }

    #[test]
    fn tsx_editor_preference_keeps_a_deleted_track_deleted_when_file_adds_an_item() {
        let base = titles();
        let mut current = base.clone();
        current.tracks.clear();
        let mut file = base.clone();
        let mut added = file.tracks[0].items[0].clone();
        added.id = "file-only".into();
        added.name = "File only".into();
        file.tracks[0].items.push(added);
        let applied = apply(
            Some(&base),
            &current,
            print(&file, "r"),
            Path::new("."),
            false,
        )
        .unwrap();
        assert!(applied.conflicts.iter().any(|c| c == "track titles"));
        assert!(applied.project.tracks.is_empty());
    }

    #[test]
    fn tsx_item_times_within_a_microsecond_of_a_frame_snap_to_it() {
        let mut p = titles();
        p.canvas.fps = 24;
        let source = r#"<timeline aspect="16:9"><track id="t" name="T"><text id="a" start={0} end={18.291667} textContent="A"/><text id="b" start={18.291667} end={19.0} textContent="B"/><text id="c" start={19.0} end={19.0004} textContent="C"/></track></timeline>"#;
        let items = apply(None, &p, source, Path::new("."), true).unwrap().project.tracks[0].items.clone();
        let frame = Time::of_frame(439, 24);
        assert_eq!((items[0].end, items[1].start), (frame, frame));
        assert_eq!(items[2].end, Time::try_from_secs(19.0004).unwrap(), "0.4 ms is intent, not rounding noise");
    }

    #[test]
    fn tsx_sub_microsecond_item_roundtrips_without_collapsing() {
        let mut p = titles();
        p.canvas.fps = 24;
        p.tracks[0].items.truncate(1);
        p.tracks[0].items[0].start = Time::ZERO;
        p.tracks[0].items[0].end = Time(500);
        assert!(p.problems().is_empty(), "{:?}", p.problems());
        let applied = apply(Some(&p), &p, print(&p, "r"), Path::new("."), true).unwrap();
        assert_eq!(applied.project, p);
        assert!(applied.ops.is_empty());
    }

    #[test]
    fn tsx_negative_start_within_a_microsecond_of_zero_is_rejected() {
        let mut p = titles();
        p.canvas.fps = 24;
        let source = r#"<timeline aspect="16:9"><track id="t" name="T"><text id="a" start={-0.0000005} end={1} textContent="A"/></track></timeline>"#;
        let err = apply(None, &p, source, Path::new("."), true).unwrap_err();
        assert!(err.to_string().contains("start/end must form a positive, nonnegative span"), "{err}");
    }

    #[test]
    fn tsx_aspect_edits_keep_current_frame_rate() {
        let base = titles();
        let mut current = base.clone();
        current.canvas.fps = 24;
        let source = print(&base, "r").replace("aspect=\"16:9\"", "aspect=\"9:16\"");
        let applied = apply(Some(&base), &current, source, Path::new("."), true).unwrap();
        assert_eq!(applied.project.canvas.width, 1080);
        assert_eq!(applied.project.canvas.height, 1920);
        assert_eq!(applied.project.canvas.fps, 24);
    }

    #[test]
    fn tsx_code_src_without_composition_keeps_explicit_media_identity() {
        let base = all_kinds();
        let mut tree = parse(&print(&base, "r")).unwrap();
        let attrs = &mut tree.root.children[2].children[0].props;
        attrs.remove("codeComposition");
        attrs.insert("src".into(), json!("c"));
        let applied = apply(Some(&base), &base, tree, Path::new("."), true).unwrap();
        assert_eq!(applied.project.tracks[2].items[0].content.media(), Some("c"));
        assert_eq!(applied.project.media["c"], base.media["c"]);

        let mut blank = empty();
        blank.media.insert(
            "blank-code".into(),
            Media {
                name: "Blank graphic".into(),
                path: PathBuf::new(),
                kind: MediaKind::Code {
                    source: String::new(),
                    width: blank.canvas.width,
                    height: blank.canvas.height,
                    assets: BTreeMap::new(),
                },
            },
        );
        let source = r#"<timeline><track id="graphics" kind="video"><code id="blank" src="blank-code" start={0} end={1}/></track></timeline>"#;
        let blank_applied = apply(None, &blank, source, Path::new("."), true).unwrap();
        assert_eq!(
            blank_applied.project.tracks[0].items[0].content.media(),
            Some("blank-code")
        );
        assert_eq!(blank_applied.project.media.len(), 1);
    }

    #[test]
    fn tsx_roundtrips_null_pending_and_reserved_keyframe_tracks() {
        let mut project = titles();
        let item = &mut project.tracks[0].items[0];
        item.hidden = true;
        item.unsupported = BTreeMap::from([
            ("pending".into(), json!(true)),
            ("plastic".into(), Value::Null),
            ("keyframeTracks".into(), json!({"future":true})),
        ]);
        let applied = apply(
            Some(&project),
            &project,
            print(&project, "r"),
            Path::new("."),
            true,
        )
        .unwrap();
        assert_eq!(applied.project, project);
    }

    #[test]
    fn tsx_source_reordering_existing_items_updates_track_order() {
        let base = titles();
        let mut tree = parse(&print(&base, "r")).unwrap();
        tree.root.children[0].children.reverse();
        let applied = apply(Some(&base), &base, tree, Path::new("."), true).unwrap();
        assert_eq!(
            applied.project.tracks[0]
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["y", "x"]
        );
    }

    #[test]
    fn tsx_rejects_non_string_media_src() {
        let err = apply(
            None,
            &empty(),
            r#"<timeline><track><image id="img" start={0} end={1} src={42}/></track></timeline>"#,
            Path::new("."),
            true,
        )
        .unwrap_err();
        assert!(err.to_string().contains("src must be a string"));
    }

    #[test]
    fn tsx_media_id_newlines_cannot_inject_printed_comments() {
        let mut project = all_kinds();
        let media = project.media.remove("c").unwrap();
        project.media.insert("code\n// injected".into(), media);
        if let Content::Code { media, .. } = &mut project.tracks[2].items[0].content {
            *media = "code\n// injected".into();
        }
        let source = print(&project, "r");
        assert!(!source.lines().any(|line| line == "// injected"));
    }

    #[test]
    fn tsx_rejects_empty_residual_item_id() {
        let source = r#"<timeline><track id="titles"><text id="x" start={0} end={1} plastic={{id:""}}/></track></timeline>"#;
        let result = apply(None, &empty(), source, Path::new("."), true);
        assert!(
            result.is_err(),
            "residual patch bypassed item id validation"
        );
    }
}
