//! Edits to an animated property. The renderer ignores the base value of a property that has
//! keyframes, so the Inspector and the viewer show and set the keyframe at the playhead instead.
use super::*;
use crate::panels::look_of;
use plastic_core::model::{Item, KeyProp, Keyframe, KeyframeTrack, Look};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::BTreeSet;

pub(crate) const OUTSIDE: &str = "Move the playhead over the clip to change its animation.";

const PATHS: [(KeyProp, &str); 31] = [
    (KeyProp::X, "look/transform/x"),
    (KeyProp::Y, "look/transform/y"),
    (KeyProp::Scale, "look/transform/scale"),
    (KeyProp::Rotation, "look/transform/rotation"),
    (KeyProp::Opacity, "look/opacity"),
    (KeyProp::GaussianBlur, "look/blur"),
    (KeyProp::BorderRadius, "look/radius_px"),
    (KeyProp::CropLeft, "look/crop/left"),
    (KeyProp::CropTop, "look/crop/top"),
    (KeyProp::CropRight, "look/crop/right"),
    (KeyProp::CropBottom, "look/crop/bottom"),
    (KeyProp::ScaleX, "look/fx/stretch/x"),
    (KeyProp::ScaleY, "look/fx/stretch/y"),
    (KeyProp::TiltX, "look/fx/tilt/x"),
    (KeyProp::TiltY, "look/fx/tilt/y"),
    (KeyProp::MaskW, "look/fx/mask/shape/w"),
    (KeyProp::MaskH, "look/fx/mask/shape/h"),
    (KeyProp::MaskFeather, "look/fx/mask/feather"),
    (KeyProp::MaskExpand, "look/fx/mask/expand"),
    (KeyProp::DirectionalBlur, "look/fx/directionalBlur/amount"),
    (KeyProp::Sharpen, "look/fx/sharpen/amount"),
    (KeyProp::GlowIntensity, "look/fx/glow/intensity"),
    (KeyProp::ShadowOpacity, "look/fx/dropShadow/opacity"),
    (KeyProp::CornerTlX, "look/fx/cornerPin/corners/0/0"),
    (KeyProp::CornerTlY, "look/fx/cornerPin/corners/0/1"),
    (KeyProp::CornerTrX, "look/fx/cornerPin/corners/1/0"),
    (KeyProp::CornerTrY, "look/fx/cornerPin/corners/1/1"),
    (KeyProp::CornerBrX, "look/fx/cornerPin/corners/2/0"),
    (KeyProp::CornerBrY, "look/fx/cornerPin/corners/2/1"),
    (KeyProp::CornerBlX, "look/fx/cornerPin/corners/3/0"),
    (KeyProp::CornerBlY, "look/fx/cornerPin/corners/3/1"),
];

pub(crate) fn local_time(item: &Item, at: Time) -> Time {
    Time(at.0.saturating_sub(item.start.0).clamp(0, (item.end.0 - item.start.0).max(0)))
}

/// What `property` shows at `local`, without the movement a shake adds on top.
pub(crate) fn shown_value(look: &Look, property: KeyProp, local: Time) -> f32 {
    let mut still = look.clone();
    still.fx.shake = None;
    let anim = plastic_core::motion::animate(&still, local);
    match property {
        KeyProp::X => anim.x,
        KeyProp::Y => anim.y,
        KeyProp::Scale => anim.scale,
        KeyProp::Rotation => anim.rotation,
        KeyProp::Opacity => anim.opacity,
        KeyProp::GaussianBlur => anim.blur,
        KeyProp::BorderRadius => anim.radius,
        KeyProp::ScaleX => anim.stretch[0],
        KeyProp::ScaleY => anim.stretch[1],
        KeyProp::CropLeft => anim.crop.left,
        KeyProp::CropTop => anim.crop.top,
        KeyProp::CropRight => anim.crop.right,
        KeyProp::CropBottom => anim.crop.bottom,
        property => plastic_core::fx::keyed(look, property, local),
    }
}

/// Sets the key at `time`, keeping its curve, or adds one.
pub(crate) fn set_key(tracks: &mut Vec<KeyframeTrack>, property: KeyProp, time: Time, value: f32) {
    let index = tracks.iter().position(|track| track.property == property).unwrap_or_else(|| {
        tracks.push(KeyframeTrack { property, keyframes: Vec::new(), ease_in_out: false, repeat: None });
        tracks.len() - 1
    });
    let keys = &mut tracks[index].keyframes;
    if let Some(key) = keys.iter_mut().find(|key| key.time == time) {
        key.value = value;
    } else {
        keys.push(Keyframe { time, value, ease: None });
        keys.sort_by_key(|key| key.time);
    }
}

fn animated(look: &Look) -> impl Iterator<Item = (KeyProp, &'static str)> + '_ {
    PATHS.into_iter().filter(|(property, _)| {
        look.keyframes.iter().any(|track| track.property == *property && !track.keyframes.is_empty())
    })
}

/// The animated property an Inspector field at `path` edits.
pub(crate) fn animated_at(item: &Item, path: &[&str]) -> Option<KeyProp> {
    let path = path.join("/");
    animated(look_of(item)?).find(|(_, known)| *known == path).map(|(property, _)| property)
}

/// `item` with every animated value replaced by what shows at the playhead.
pub(crate) fn shown_item(item: &Item, at: Time) -> Cow<'_, Item> {
    let Some(look) = look_of(item).filter(|look| animated(look).next().is_some()) else { return Cow::Borrowed(item) };
    let mut shown = json!(item);
    for (property, path) in animated(look) {
        let value = f64::from(shown_value(look, property, local_time(item, at)));
        let value = json!((value * 1000.).round() / 1000.);
        if path == "look/blur" {
            shown["look"]["blur"] = value;
        } else if let Some(slot) = shown.pointer_mut(&format!("/{path}")) {
            *slot = value;
        }
    }
    serde_json::from_value(shown).map_or(Cow::Borrowed(item), Cow::Owned)
}

/// Moves the animated base values in `set` into keyframes at the playhead.
fn keyed_patch(item: &Item, at: Time, mut set: Value) -> Value {
    let Some(look) = look_of(item) else { return set };
    let mut tracks = look.keyframes.clone();
    let mut keyed = false;
    // `look.fx` patches replace a whole effect; `fx_op` handles those one field at a time.
    for (property, path) in animated(look).filter(|(_, path)| !path.starts_with("look/fx/")) {
        let Some((parent, leaf)) = path.rsplit_once('/') else { continue };
        let Some(parent) = set.pointer_mut(&format!("/{parent}")).and_then(Value::as_object_mut) else { continue };
        let Some(value) = parent.remove(leaf).and_then(|value| value.as_f64()) else { continue };
        set_key(&mut tracks, property, local_time(item, at), value as f32);
        keyed = true;
    }
    if keyed { set["look"]["keyframes"] = json!(tracks); }
    set
}

/// The edit of an effect field that is animated on a selected clip; the other clips get the plain edit.
pub(crate) fn fx_op(project: &Project, selection: &BTreeSet<String>, primary: &str, path: &[&str], set: &Value, at: Time) -> Option<Op> {
    use crate::fx_inspector::{field_edit, targets};
    let value = path.iter().fold(set, |value, key| &value[*key]).as_f64()? as f32;
    targets(project, selection, primary).find_map(|item| animated_at(item, path))?;
    let ops = targets(project, selection, primary).map(|item| match (animated_at(item, path), look_of(item)) {
        (Some(property), Some(look)) => {
            let mut tracks = look.keyframes.clone();
            set_key(&mut tracks, property, local_time(item, at), value);
            Op::Patch { item: item.id.clone(), set: json!({"look": {"keyframes": tracks}}) }
        }
        _ => field_edit(project, &BTreeSet::new(), &item.id, path, set),
    }).collect();
    Some(Op::Batch { ops })
}

pub(crate) fn keyed_op(project: &Project, op: Op, at: Time) -> Op {
    match op {
        Op::Patch { item, set } => {
            let set = match ops::find(project, &item) {
                Some((t, i)) => keyed_patch(&project.tracks[t].items[i], at, set),
                None => set,
            };
            Op::Patch { item, set }
        }
        Op::Batch { ops } => Op::Batch { ops: ops.into_iter().map(|op| keyed_op(project, op, at)).collect() },
        op => op,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx_inspector::tests::{commit, project, select};
    use plastic_core::motion::animate;

    fn item(project: &Project, id: &str) -> Item {
        let (t, i) = ops::find(project, id).unwrap();
        project.tracks[t].items[i].clone()
    }

    fn animate_x(project: &Project) -> Project {
        commit(project, &Op::Patch { item: "a".into(), set: json!({"look": {"keyframes": [
            {"property": "x", "ease_in_out": false, "keyframes": [{"time": 0, "value": 0}, {"time": "1s", "value": 100}]},
        ]}}) })
    }

    #[test]
    fn a_keyed_property_moves_into_the_track_and_the_rest_stay_base_values() {
        let base = animate_x(&project());
        let at = Time::from_millis(500);
        let set = json!({"look": {"transform": {"x": 80., "y": 25.}}});
        let edited = commit(&base, &keyed_op(&base, Op::Patch { item: "a".into(), set: set.clone() }, at));
        let look = look_of(&item(&edited, "a")).unwrap().clone();
        assert_eq!((animate(&look, at).x, animate(&look, at).y), (80., 25.));
        assert_eq!((look.transform.x, look.transform.y), (0., 25.));
        assert_eq!(look.keyframes.len(), 1, "a property without a track gets none");
        assert_eq!(shown_item(&item(&base, "a"), at).into_owned(), {
            let mut shown = item(&base, "a");
            if let plastic_core::model::Content::Video { look, .. } = &mut shown.content { look.transform.x = 50.; }
            shown
        });
        let plain = Op::Patch { item: "b".into(), set };
        assert_eq!(keyed_op(&base, plain.clone(), at), plain);
    }

    #[test]
    fn an_animated_effect_field_sets_a_key_and_other_clips_get_the_value() {
        let mut base = project();
        for id in ["a", "b"] {
            base = commit(&base, &Op::Patch { item: id.into(), set: json!({"look": {"fx": {"sharpen": {"amount": 0.2, "radius": 1.5}}}}) });
        }
        let path = &["look", "fx", "sharpen", "amount"][..];
        let set = nested(path, json!(0.9));
        assert!(fx_op(&base, &select(&["a", "b"]), "a", path, &set, Time::ZERO).is_none(), "nothing is animated yet");
        base = commit(&base, &Op::Patch { item: "a".into(), set: json!({"look": {"keyframes": [
            {"property": "sharpen", "ease_in_out": false, "keyframes": [{"time": 0, "value": 0.1}]}]}}) });
        let at = Time::from_millis(500);
        let edited = commit(&base, &fx_op(&base, &select(&["a", "b"]), "a", path, &set, at).unwrap());
        let (a, b) = (item(&edited, "a"), item(&edited, "b"));
        assert_eq!(shown_value(look_of(&a).unwrap(), KeyProp::Sharpen, at), 0.9);
        assert_eq!(look_of(&a).unwrap().fx.sharpen.unwrap().amount, 0.2);
        assert_eq!(look_of(&b).unwrap().fx.sharpen.unwrap().amount, 0.9);
    }
}
