use plastic_core::{model::Project, tsx};
use plastic_render::export::Frames;
use std::sync::Arc;

#[test]
fn f3_paper_cutout_renders_authored_entry_and_exit_pixels() -> anyhow::Result<()> {
    let dir = std::env::temp_dir();
    let base: Project = serde_json::from_value(serde_json::json!({
        "id": "paper", "name": "Paper", "tracks": [], "media": {},
        "canvas": {"width": 96, "height": 72, "fps": 24, "sample_rate": 48000}
    }))?;
    let render = |recipe: &str| -> anyhow::Result<Frames> {
        let source = format!(r#"<timeline aspect="4:3">
          <track id="effect" kind="adjustment">
            <adjustment id="paper" start={{2}} end={{6}} adjustmentKind="effect"
              effects={{[{{type:"paper-cutout",roughness:0.67,shift:0.09,tiles:7,{recipe}}}]}} />
          </track>
          <track id="picture"><shader id="gradient" start={{0}} end={{7}}
            shaderComposition={{{{source:"void main(){{fragColor=vec4(v_uv.x*0.55,v_uv.y*0.4,0.2,1.0);}}"}}}} />
          </track>
        </timeline>"#);
        let authored = tsx::apply(None, &base, source, &dir, true)?.project;
        Frames::new(Arc::new(authored), &dir, 96, 72)
    };
    let mut timed = render("entryDuration:1,exitDuration:0.5")?;
    let mut bare = render("animate:false,intensity:0")?;
    let mut half = render("animate:false,animationProgress:0.5")?;
    let mut full = render("animate:false")?;

    assert!(timed.render(48)? == bare.render(48)?, "entry starts at zero");
    assert!(half.render(60)? != bare.render(60)?, "the partial effect is visible");
    assert!(half.render(60)? != full.render(60)?, "half and full strength differ");
    assert!(timed.render(60)? == half.render(60)?, "0.5 s into a 1 s entry");
    assert!(timed.render(96)? == full.render(96)?, "the middle renders at full strength");
    assert!(timed.render(138)? == half.render(138)?, "0.25 s before a 0.5 s exit");
    assert!(timed.render(144)? == bare.render(144)?, "the placement ends at 6 s");
    Ok(())
}
