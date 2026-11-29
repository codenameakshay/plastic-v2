use anyhow::{Result, ensure};
use plastic_core::{model::{Crop, Item, Project}, ops::{self, Op}};

const MIN_SPAN: f32 = 1.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Aspect {
    #[default]
    Free,
    Original,
    Fixed(f32),
}

pub(crate) const CHOICES: [(&str, Aspect); 7] = [
    ("Free", Aspect::Free), ("Original", Aspect::Original),
    ("1:1", Aspect::Fixed(1.)), ("16:9", Aspect::Fixed(16. / 9.)),
    ("9:16", Aspect::Fixed(9. / 16.)), ("4:3", Aspect::Fixed(4. / 3.)), ("4:5", Aspect::Fixed(4. / 5.)),
];

#[derive(Clone, Copy)]
pub(crate) struct Axes {
    sin: f32,
    cos: f32,
    mirror: f32,
}

impl Axes {
    pub fn new(rotation: f32, flip_x: bool) -> Self {
        let (sin, cos) = rotation.to_radians().sin_cos();
        Self { sin, cos, mirror: if flip_x { -1. } else { 1. } }
    }

    pub fn to_picture(self, (x, y): (f32, f32)) -> (f32, f32) {
        let x = x * self.mirror;
        (self.cos * x - self.sin * y, self.sin * x + self.cos * y)
    }

    pub fn to_source(self, (x, y): (f32, f32)) -> (f32, f32) {
        (self.mirror * (self.cos * x + self.sin * y), self.cos * y - self.sin * x)
    }

    pub fn border(self, w: f32, h: f32, crop: Crop) -> [(f32, f32); 4] {
        let a = (crop.left / 100. - 0.5) * w;
        let b = (0.5 - crop.right / 100.) * w;
        let c = (crop.top / 100. - 0.5) * h;
        let d = (0.5 - crop.bottom / 100.) * h;
        [(a, c), (b, c), (b, d), (a, d)].map(|p| self.to_picture(p))
    }
}

pub(crate) struct Session {
    pub original: Item,
    pub aspect: Aspect,
    pub crop: Crop,
    initial: Crop,
    // A ratio in the source's normalized 100 × 100 crop coordinates.
    source_ratio: f32,
}

impl Session {
    pub fn new(original: Item, crop: Crop, source_ratio: f32) -> Self {
        Self { original, aspect: Aspect::Free, crop, initial: crop, source_ratio }
    }

    fn constraint(&self) -> Option<f32> {
        match self.aspect {
            Aspect::Free => None,
            Aspect::Original => Some(1.),
            Aspect::Fixed(ratio) => Some(ratio / self.source_ratio),
        }.filter(|ratio| (0.01..=100.).contains(ratio))
    }

    pub fn choose(&mut self, aspect: Aspect) {
        self.aspect = aspect;
        let Some(ratio) = self.constraint() else { return };
        let (w, h) = span(self.crop);
        let width = w.min(h * ratio).max(MIN_SPAN.max(MIN_SPAN * ratio));
        let height = width / ratio;
        let (left, right) = centered(self.crop.left, self.crop.right, width);
        let (top, bottom) = centered(self.crop.top, self.crop.bottom, height);
        self.crop = Crop { left, right, top, bottom };
    }

    pub fn drag(&mut self, baseline: Crop, edge: usize, delta: f32) {
        if !delta.is_finite() { return; }
        let horizontal = matches!(edge, 0 | 2);
        let (near, far, other_near, other_far) = if horizontal {
            (baseline.left, baseline.right, baseline.top, baseline.bottom)
        } else {
            (baseline.top, baseline.bottom, baseline.left, baseline.right)
        };
        let (edited, opposite) = if edge < 2 { (near, far) } else { (far, near) };
        if !(0. ..=100. - MIN_SPAN).contains(&opposite) { return; }
        let mut size = (100. - edited - opposite - delta).clamp(0., 100. - opposite);
        let mut other = (other_near, other_far);
        if let Some(ratio) = self.constraint() {
            let k = if horizontal { ratio } else { 1. / ratio };
            let maximum = (100. - opposite).min(100. * k);
            let minimum = MIN_SPAN.max(MIN_SPAN * k);
            if maximum < minimum { return; }
            size = size.clamp(minimum, maximum);
            other = centered(other_near, other_far, size / k);
        } else {
            size = size.max(MIN_SPAN);
        }
        let edited = (100. - size - opposite).max(0.);
        let (near, far) = if edge < 2 { (edited, opposite) } else { (opposite, edited) };
        self.crop = if horizontal {
            Crop { left: near, right: far, top: other.0, bottom: other.1 }
        } else {
            Crop { top: near, bottom: far, left: other.0, right: other.1 }
        };
    }

    pub fn draft(&self) -> Op {
        Op::Patch { item: self.original.id.clone(), set: serde_json::json!({"look":{"crop":self.crop}}) }
    }

    pub fn finish(self, project: &Project, apply: bool) -> Result<Option<Op>> {
        if !apply || self.crop == self.initial { return Ok(None); }
        let (track, item) = ops::find(project, &self.original.id).ok_or_else(|| anyhow::anyhow!("Crop target no longer exists"))?;
        let track = &project.tracks[track];
        ensure!(!track.locked && track.items[item] == self.original, "Crop target changed while editing");
        Ok(Some(self.draft()))
    }
}

fn span(c: Crop) -> (f32, f32) { (100. - c.left - c.right, 100. - c.top - c.bottom) }

fn centered(near: f32, far: f32, span: f32) -> (f32, f32) {
    let span = span.clamp(0., 100.);
    let near = ((100. + near - far - span) / 2.).clamp(0., 100. - span);
    (near, (100. - near - span).max(0.))
}

#[test]
fn u6d_crop_constraint_survives_drag_and_only_apply_changes_project() {
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id":"test", "name":"test", "canvas":{"width":1920,"height":1080,"fps":30,"sample_rate":48000},
        "media":{"plate":{"name":"plate","path":"plate.png","type":"image","width":1920,"height":1080}},
        "tracks":[{"id":"video","name":"Video","kind":"video","visible":true,"muted":false,
            "items":[{"id":"clip","name":"Clip","type":"image","media":"plate","start":0,"end":48000,
                "look":plastic_core::model::Look::default()}]}]
    })).unwrap();
    let original = project.tracks[0].items[0].clone();
    let draft = || {
        let mut crop = Session::new(original.clone(), Crop::default(), 16. / 9.);
        crop.choose(Aspect::Fixed(1.));
        crop.drag(crop.crop, 0, 10.);
        crop
    };
    assert!(draft().finish(&project, false).unwrap().is_none());
    assert_eq!(project.tracks[0].items[0], original);
    let mut locked = project.clone();
    locked.tracks[0].locked = true;
    assert!(draft().finish(&locked, true).is_err());
    let patch = draft().finish(&project, true).unwrap().unwrap();
    ops::apply(&mut project, &patch).unwrap();
    let plastic_core::model::Content::Image { look, .. } = &project.tracks[0].items[0].content else { panic!("not image") };
    let c = look.crop;
    let (w, h) = span(c);
    assert!((w * 16. / 9. - h).abs() < 0.001);
    assert!((c.left - 31.875).abs() < 0.001);
    assert!((c.right - 21.875).abs() < 0.001);
    assert!((c.top - c.bottom).abs() < 0.001);
    let mut restore = Session::new(original, Crop { top: 20., ..Crop::default() }, 16. / 9.);
    restore.choose(Aspect::Original);
    assert_eq!(span(restore.crop), (80., 80.));
    let before = restore.crop;
    restore.drag(Crop { right: 150., ..Crop::default() }, 0, 10.);
    assert_eq!(restore.crop, before, "an invalid imported edge must not be published");
}

#[test]
fn u6d_crop_projects_flipped_and_rotated_edges_in_source_space() {
    let axes = Axes::new(90., true);
    let vertices = axes.border(100., 80., Crop { left: 10., ..Default::default() });
    let close = |observed: (f32, f32), expected: (f32, f32)| {
        assert!((observed.0 - expected.0).abs() < 0.001 && (observed.1 - expected.1).abs() < 0.001, "{observed:?} != {expected:?}");
    };
    for (point, expected) in vertices.into_iter().zip([(40., 40.), (40., -50.), (-40., -50.), (-40., 40.)]) {
        close(point, expected);
    }
    // Moving the visible bottom grip upward crops the source's left edge.
    close(axes.to_source((0., -20.)), (20., 0.));
}
