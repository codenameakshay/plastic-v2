use super::*;

pub(crate) fn detail(browser: &mut Browser, window: &mut Window, cx: &mut Context<Browser>, load: bool) {
    let recipe = catalog().iter().find(|recipe| field(recipe, "id") == "grade.teal-and-orange")
        .expect("bundled teal and orange recipe");
    browser.selected = Some(recipe);
    browser.inputs = details(recipe).inputs.iter()
        .map(|_| (cx.focus_handle(), editing::TextField::new("", false))).collect();
    if load {
        browser.load_preview(window, cx);
    } else {
        browser.preview = RecipePreview::Rendering;
        cx.notify();
    }
}

pub(crate) fn state(browser: &Browser) -> &'static str {
    match &browser.preview {
        RecipePreview::Empty => "recipes",
        RecipePreview::Rendering => "recipe-loading",
        RecipePreview::Ready(player) if player.error.is_some() => "recipe-error",
        RecipePreview::Ready(player) if player.image.is_some() => "recipe-ready",
        RecipePreview::Ready(_) => "recipe-loading",
        RecipePreview::Failed(_) => "recipe-error",
    }
}
