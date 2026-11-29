use super::*;

#[test]
fn u1_inspector_scopes_keep_position_luma_and_rgb_distinct() {
    // Red on the left, blue on the right. Storage is BGRA.
    let pixels = [0, 0, 255, 255, 255, 0, 0, 255];
    let at = |x: usize, y: usize| y * SCOPE_W + x;

    let wave = scope_data(Scope::Waveform, &pixels, 2, 1);
    assert_eq!(wave[at(0, 37)], [1; 3], "red luma on the left");
    assert_eq!(wave[at(48, 44)], [1; 3], "blue luma on the right");
    assert_eq!(wave[at(0, 44)], [0; 3]);

    let parade = scope_data(Scope::Parade, &pixels, 2, 1);
    assert_eq!(parade[at(0, 0)], [1, 0, 0]);
    assert_eq!(parade[at(32, 47)], [0, 1, 0]);
    assert_eq!(parade[at(80, 0)], [0, 0, 1]);

    let vector = scope_data(Scope::Vector, &pixels, 2, 1);
    assert_eq!(vector[at(37, 0)], [1; 3], "red chroma");
    assert_eq!(vector[at(95, 26)], [1; 3], "blue chroma");
    assert_eq!(vector[at(48, 24)], [0; 3]);
    let gray = scope_data(Scope::Vector, &[67, 67, 67, 255], 1, 1);
    assert_eq!(gray[at(48, 24)], [1; 3]);

    let histogram = scope_data(Scope::Histogram, &pixels, 2, 1);
    assert_eq!(histogram[at(95, 23)], [0; 3]);
    assert_eq!(histogram[at(95, 24)], [1, 0, 1]);
    assert_eq!(histogram[at(0, 0)], [0, 1, 0]);
}

#[test]
fn u1_inspector_scopes_reuse_the_plot_and_sample_playback_at_ten_hertz() {
    use std::time::{Duration, Instant};

    let image = |bgra| gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(
        image::RgbaImage::from_pixel(1, 1, image::Rgba(bgra)),
    )]);
    let red = image([0, 0, 255, 255]);
    let blue = image([255, 0, 0, 255]);
    let now = Instant::now();
    let plot = ScopePlot::sample(&red, Scope::Histogram, now);
    let cached = Some(&plot);
    for millis in [0, 16, 33, 50, 66, 83, 99] {
        assert!(!ScopePlot::needs_sample(cached, blue.id, Scope::Histogram, true,
            now + Duration::from_millis(millis)));
    }
    assert!(ScopePlot::needs_sample(cached, blue.id, Scope::Histogram, true, now + SCOPE_INTERVAL));
    assert!(!ScopePlot::needs_sample(cached, red.id, Scope::Histogram, false, now + SCOPE_INTERVAL));
    assert!(ScopePlot::needs_sample(cached, blue.id, Scope::Histogram, false, now));
    assert!(ScopePlot::needs_sample(cached, red.id, Scope::Vector, true, now));
    let next = ScopePlot::sample(&blue, Scope::Histogram, now + SCOPE_INTERVAL);
    assert_ne!(plot.image.as_bytes(0), next.image.as_bytes(0));
}
