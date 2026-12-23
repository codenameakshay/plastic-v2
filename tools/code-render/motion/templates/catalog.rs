//! Shared by the two Rust entry points. The catalog and TSX are embedded so
//! creating or editing a template does not need Node, a browser, or a checkout.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::sync::OnceLock;

#[path = "expression.rs"]
mod expression;

const DATA: &str = "__MOTION_DATA__";
const CURVE: &str = "__MOTION_CURVE__";
const V1_HEADER: &str = "// plastic-motion-template v1\n";
const V2_HEADER: &str = "// plastic-motion-template v2\n";
const DECLARATION: &str = "  const { duration, params } = ";

pub fn catalog() -> &'static [Value] {
    static CATALOG: OnceLock<Vec<Value>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut current: Vec<Value> = serde_json::from_str(include_str!("catalog-v2.json")).expect("v2 motion catalog JSON");
        let legacy: Vec<Value> = serde_json::from_str(include_str!("catalog.json")).expect("v1 motion catalog JSON");
        current.extend(legacy);
        current
    })
}

#[derive(Clone, Copy)]
pub struct Template(&'static Value);

impl Template {
    pub fn find(id: &str) -> Result<Self> {
        catalog()
            .iter()
            .find(|entry| entry["id"] == id)
            .map(Self)
            .with_context(|| format!("unknown motion template {id:?}; run plastic motion list"))
    }

    pub fn id(self) -> &'static str {
        self.0["id"].as_str().expect("template id")
    }

    #[allow(dead_code)] // Placement uses the default; the inspector reads the saved duration.
    pub fn default_duration(self) -> f64 {
        self.0["defaultDuration"]
            .as_f64()
            .expect("template default duration")
    }

    pub fn fields(self) -> &'static Map<String, Value> {
        self.0["schema"]["properties"]
            .as_object()
            .expect("template properties")
    }

    pub fn parse_field(self, name: &str, text: &str) -> Result<Value> {
        let schema = self
            .fields()
            .get(name)
            .with_context(|| format!("unknown parameter {name:?}"))?;
        if schema["type"] == "string" {
            Ok(Value::String(text.into()))
        } else {
            serde_json::from_str(text)
                .with_context(|| format!("parameter {name}: enter a JSON value"))
        }
    }

    pub fn build(self, params: &Map<String, Value>, duration: f64) -> Result<Graphic> {
        ensure!(
            duration.is_finite() && duration > 0.,
            "duration must be positive and finite"
        );
        let filled = self
            .fields()
            .iter()
            .map(|(key, schema)| {
                (
                    key.clone(),
                    params.get(key).unwrap_or(&schema["default"]).clone(),
                )
            })
            .chain(
                params
                    .iter()
                    .filter(|(key, _)| !self.fields().contains_key(*key))
                    .map(|(key, value)| (key.clone(), value.clone())),
            )
            .collect();
        let params = Value::Object(filled);
        validate(&self.0["schema"], &params, "params")?;
        let template = self.id();
        let v2 = template.strip_suffix("-v2");
        let id = v2.unwrap_or(template);
        let curve = match id {
            "code-walkthrough" => {
                let code = params["code"].as_str().expect("validated code");
                let lines = code.split('\n').count();
                for (step, value) in array(&params["steps"]).iter().enumerate() {
                    for (i, line) in array(&value["lines"]).iter().enumerate() {
                        ensure!(
                            num(line) <= lines as f64,
                            "params.steps[{step}].lines[{i}] must refer to one of the {lines} lines of code"
                        );
                    }
                }
                None
            }
            "function-plot" => {
                for key in ["domain", "range"] {
                    ensure!(
                        num(&params[key][0]) < num(&params[key][1]),
                        "params.{key} must be increasing [min, max]"
                    );
                }
                if !params["tangentPoint"].is_null() {
                    let x = num(&params["tangentPoint"]);
                    ensure!(
                        (num(&params["domain"][0])..=num(&params["domain"][1])).contains(&x),
                        "params.tangentPoint must be inside params.domain"
                    );
                }
                let math = params["expression"]
                    .as_str()
                    .expect("validated expression")
                    .trim();
                let math = if math.is_empty() {
                    match params["preset"].as_str().expect("validated preset") {
                        "linear" => "x",
                        "square" => "x^2",
                        "cube" => "x^3",
                        "sin" => "sin(x)",
                        "cos" => "cos(x)",
                        "exp" => "exp(x)",
                        _ => unreachable!("validated preset"),
                    }
                } else {
                    math
                };
                Some(expression::compile(math).context("params.expression")?)
            }
            "bar-race" => {
                let series = array(&params["series"]);
                let count = array(&series[0]["values"]).len();
                if let Some(snapshots) = params["snapshots"].as_array() {
                    ensure!(snapshots.is_empty() || snapshots.len() == count,
                        "params.snapshots must be empty or have {count} labels");
                    ensure!(snapshots.iter().all(|name| name.as_str().is_some_and(|s| !s.trim().is_empty())),
                        "params.snapshots must not contain blank labels");
                }
                let mut labels = BTreeSet::new();
                for (i, row) in series.iter().enumerate() {
                    let label = row["label"].as_str().expect("validated label").trim();
                    ensure!(
                        !label.is_empty() && labels.insert(label),
                        "params.series[{i}].label must be nonblank and unique"
                    );
                    ensure!(
                        array(&row["values"]).len() == count,
                        "params.series[{i}].values must have {count} steps, like the first series"
                    );
                }
                let emphasis = &params["emphasis"];
                ensure!(
                    emphasis.is_null()
                        || emphasis.as_str().is_some_and(|name| {
                            series.iter().any(|row| row["label"].as_str() == Some(name))
                        })
                        || emphasis.as_f64().is_some_and(|i| i >= 0. && i < series.len() as f64),
                    "params.emphasis must name a series by index or label"
                );
                None
            }
            "equation-derivation" => {
                for (index, step) in array(&params["steps"]).iter().enumerate() {
                    ensure!(
                        !step["latex"]
                            .as_str()
                            .expect("validated LaTeX")
                            .trim()
                            .is_empty(),
                        "params.steps[{index}].latex must not be blank"
                    );
                }
                None
            }
            _ => None,
        };
        let body = match (id, v2.is_some()) {
            ("code-walkthrough", false) => include_str!("code-walkthrough.tsx"),
            ("code-walkthrough", true) => include_str!("v2/code-walkthrough.tsx"),
            ("code-diff", false) => include_str!("code-diff.tsx"),
            ("code-diff", true) => include_str!("v2/code-diff.tsx"),
            ("function-plot", false) => include_str!("function-plot.tsx"),
            ("function-plot", true) => include_str!("v2/function-plot.tsx"),
            ("bar-race", false) => include_str!("bar-race.tsx"),
            ("bar-race", true) => include_str!("v2/bar-race.tsx"),
            ("equation-derivation", false) => include_str!("equation-derivation.tsx"),
            ("equation-derivation", true) => include_str!("v2/equation-derivation.tsx"),
            ("explainer-title", false) => include_str!("explainer-title.tsx"),
            ("explainer-title", true) => include_str!("v2/explainer-title.tsx"),
            ("bounce-ball", true) => include_str!("v2/bounce-ball.tsx"),
            ("type-slam", true) => include_str!("v2/type-slam.tsx"),
            ("shape-morph", true) => include_str!("v2/shape-morph.tsx"),
            ("split-cube", true) => include_str!("v2/split-cube.tsx"),
            ("halftone-pulse", true) => include_str!("v2/halftone-pulse.tsx"),
            ("ribbons", true) => include_str!("v2/ribbons.tsx"),
            ("toggle-dashboard", true) => include_str!("v2/toggle-dashboard.tsx"),
            ("rhythm-shapes", true) => include_str!("v2/rhythm-shapes.tsx"),
            ("title-lockup", true) => include_str!("v2/title-lockup.tsx"),
            _ => unreachable!("catalog template has no TSX"),
        };
        let (left, right) = body.split_once(DATA).expect("template data slot");
        let data = json!({"template": template, "duration": duration, "params": params});
        let right = match curve {
            Some(curve) => right.replacen(CURVE, &curve, 1),
            None => right.to_owned(),
        };
        // Serialize user text as data, never splice it into JSX or executable expressions.
        let header = if v2.is_some() { V2_HEADER } else { V1_HEADER };
        let source = format!("{header}{left}{data}{right}");
        Ok(Graphic { source, data })
    }
}

pub struct Graphic {
    pub source: String,
    pub data: Value,
}

/// Source is the portable representation of a code item, including when the
/// item is printed to timeline TSX. A hand-edited program is not regenerated.
#[allow(dead_code)]
pub fn restore(source: &str) -> Option<(Template, Value)> {
    let content = source.strip_prefix(V1_HEADER).or_else(|| source.strip_prefix(V2_HEADER))?;
    let declaration = content
        .lines()
        .find_map(|line| line.strip_prefix(DECLARATION))?;
    let data = serde_json::from_str::<Value>(declaration.strip_suffix(';')?).ok()?;
    let template = Template::find(data["template"].as_str()?).ok()?;
    let generated = template
        .build(data["params"].as_object()?, data["duration"].as_f64()?)
        .ok()?;
    (source == generated.source).then_some((template, generated.data))
}

#[cfg(test)]
#[test]
fn generated_source_restores_its_original_revision() {
    for entry in catalog() {
        let template = Template::find(entry["id"].as_str().unwrap()).unwrap();
        let generated = template.build(&Map::new(), template.default_duration()).unwrap();
        let (restored, data) = restore(&generated.source).expect("generated source restores");
        assert_eq!(restored.id(), template.id());
        assert_eq!(data, generated.data);
        let wrong_header = if template.id().ends_with("-v2") { V1_HEADER } else { V2_HEADER };
        let content = generated.source.split_once('\n').unwrap().1;
        assert!(restore(&format!("{wrong_header}{content}")).is_none());
    }
}

fn array(value: &Value) -> &[Value] {
    value.as_array().expect("validated array")
}

fn num(value: &Value) -> f64 {
    value.as_f64().expect("validated number")
}

// The catalog uses this small subset of JSON Schema. Cross-field checks live
// above because the schema cannot compare values in different fields.
fn validate(schema: &Value, value: &Value, path: &str) -> Result<()> {
    let matches_type = |ty: &Value| match ty.as_str().expect("schema type") {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "number" => value.as_f64().is_some_and(f64::is_finite),
        "integer" => value
            .as_f64()
            .is_some_and(|n| n.is_finite() && n.fract() == 0.),
        "null" => value.is_null(),
        other => unreachable!("unsupported schema type {other}"),
    };
    let ty = &schema["type"];
    ensure!(
        ty.as_array()
            .map_or_else(|| matches_type(ty), |types| types.iter().any(matches_type)),
        "{path} must have type {ty}"
    );
    if let Some(choices) = schema["enum"].as_array() {
        ensure!(
            choices.contains(value),
            "{path} must be one of {}",
            schema["enum"]
        );
    }
    if let Some(fields) = value.as_object() {
        for (key, val) in fields {
            let field = schema["properties"]
                .get(key)
                .with_context(|| format!("unknown parameter {path}.{key}"))?;
            validate(field, val, &format!("{path}.{key}"))?;
        }
        for key in schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            ensure!(fields.contains_key(key), "{path}.{key} is required");
        }
    }
    if let Some(items) = value.as_array() {
        limits(
            schema,
            items.len() as f64,
            "minItems",
            "maxItems",
            path,
            " items",
        )?;
        for (index, val) in items.iter().enumerate() {
            validate(&schema["items"], val, &format!("{path}[{index}]"))?;
        }
    }
    if let Some(string) = value.as_str() {
        limits(
            schema,
            string.chars().count() as f64,
            "minLength",
            "maxLength",
            path,
            " characters",
        )?;
        if let Some(pattern) = schema["pattern"].as_str() {
            match pattern {
                "^#[0-9a-fA-F]{6}$" => ensure!(
                    string
                        .strip_prefix('#')
                        .is_some_and(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit())),
                    "{path} must be a #RRGGBB color"
                ),
                _ => bail!("unsupported pattern in motion catalog: {pattern}"),
            }
        }
    }
    if let Some(number) = value.as_f64() {
        limits(schema, number, "minimum", "maximum", path, "")?;
    }
    Ok(())
}

fn limits(schema: &Value, value: f64, min: &str, max: &str, path: &str, noun: &str) -> Result<()> {
    if let Some(min) = schema[min].as_f64() {
        ensure!(value >= min, "{path} needs at least {min}{noun}");
    }
    if let Some(max) = schema[max].as_f64() {
        ensure!(value <= max, "{path} allows at most {max}{noun}");
    }
    Ok(())
}
