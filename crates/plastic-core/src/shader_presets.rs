//! The offline shader catalog ships with Plastic, including its GLSL.

use crate::model::{Content, Item, ShaderControl, ShaderFormat, ShaderItem, ShaderRegion};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::OnceLock};

const CATALOG: &str = include_str!("../../../assets/shaders/catalog.json");
const HELPERS: &str = include_str!("../../../assets/shaders/common.glsl");

#[derive(Debug, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    #[serde(skip)]
    pub group: String,
    params: BTreeMap<String, Parameter>,
    body: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Parameter {
    Slider((f32, f64, f64, f64)),
    Toggle(bool),
    Point([f32; 2]),
    Color([f32; 3]),
}

impl Preset {
    pub fn shader(&self) -> ShaderItem {
        let mut params = BTreeMap::new();
        let mut controls = BTreeMap::new();
        for (name, parameter) in &self.params {
            let mut label = String::new();
            for c in name.chars() {
                if label.is_empty() {
                    label.extend(c.to_uppercase());
                } else if c.is_uppercase() {
                    label.push(' ');
                    label.extend(c.to_lowercase());
                } else {
                    label.push(c);
                }
            }
            let mut control = ShaderControl { label: Some(label), ..Default::default() };
            let initial = match *parameter {
                Parameter::Slider((value, min, max, step)) => {
                    control.min = Some(min);
                    control.max = Some(max);
                    control.step = Some(step);
                    vec![value]
                }
                Parameter::Toggle(on) => {
                    control.toggle = Some(true);
                    vec![if on { 1.0 } else { 0.0 }]
                }
                Parameter::Point(point) => {
                    control.format = Some(ShaderFormat::Point);
                    point.to_vec()
                }
                Parameter::Color(color) => {
                    control.format = Some(ShaderFormat::Color);
                    color.to_vec()
                }
            };
            params.insert(name.clone(), initial);
            controls.insert(name.clone(), control);
        }
        ShaderItem {
            source: format!("{HELPERS}\nvoid main() {{\n{}\n}}", self.body),
            params, amount: 1.0, fade_in: 0.0, fade_out: 0.0, region: ShaderRegion::All,
            param_keys: Default::default(), layer: None,
        }.with_controls(controls)
    }

    /// Literal TSX for hand editing as well as a copyable preset reference.
    pub fn tsx(&self) -> String {
        let shader = self.shader();
        let (source, controls) = shader.source_and_controls();
        let params = crate::tsx::shader_params_out(&shader.params);
        let composition = serde_json::json!({"source":source, "params":params, "defaults":params, "controls":controls});
        format!("<shader name={} start={{0}} end={{2}} shaderComposition={{{composition}}} />",
                serde_json::to_string(&self.name).expect("serializable preset name"))
    }

    /// Keep placement geometry and identity when replacing a shader.
    pub fn replace_on(&self, item: &mut Item) {
        let shader = self.shader();
        let defaults = crate::tsx::shader_params_out(&shader.params);
        item.content = Content::Shader(Box::new(shader));
        item.unsupported.insert("shaderComposition".into(), serde_json::json!({
            "template": format!("preset:{}", self.id), "defaults": defaults,
        }));
    }
}

pub fn catalog() -> &'static [Preset] {
    #[derive(Deserialize)]
    struct Group {
        name: String,
        presets: Vec<Preset>,
    }
    static PRESETS: OnceLock<Vec<Preset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        let groups: Vec<Group> = serde_json::from_str(CATALOG).expect("valid bundled shader catalog");
        groups.into_iter().flat_map(|group| group.presets.into_iter().map(move |mut preset| {
            preset.group.clone_from(&group.name);
            preset
        })).collect()
    })
}

pub fn get(id: &str) -> Option<&'static Preset> {
    catalog().iter().find(|preset| preset.id == id)
}
