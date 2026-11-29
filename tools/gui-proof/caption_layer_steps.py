"""Check the caption layer by rendering the same person with and without occlusion."""

def register(case, changed_pixels, ticks):
    @case("caption-behind-subject-no-matte")
    def no_matte(ui):
        video = ui.video()
        caption = "fallback-caption"
        ui.seed({"op": "set_track", "track": video["id"], "locked": True},
                {"op": "add_track", "id": "captions-proof", "name": "Captions", "kind": "caption", "index": 0},
                {"op": "insert", "track": "captions-proof", "item": {
                    "id": caption, "name": "No matte", "type": "caption", "text": "MMMMM", "words": [],
                    "start": ticks, "end": 4 * ticks,
                    "style": {"preset": "classic", "position": "center", "highlight": "#FFFFFF"},
                }})
        before = ui.project()
        front = ui.frame("no-matte-front", 2)
        ui.click("caption_transcript")
        ui.click("transcript_caption_0")
        ui.click("caption_transcript")
        ui.inspector_scroll("caption_subject_layer")
        ui.click("caption_subject_layer")
        result = ui.wait(lambda: state if (state := ui.app())["dirty"]
                         or "is locked" in (state["status"] or "") else None)
        assert result["dirty"], result["status"]
        ui.ed.save()
        after = ui.project()
        assert ui.item(caption)["unsupported"]["captionComposition"]["mode"] == "behind-subject"
        assert ui.video()["items"] == video["items"], "The action edited the locked video"
        assert changed_pixels(front, ui.frame("no-matte-fallback", 2)) <= 3

        def compare(label):
            assert changed_pixels(front, ui.frame(f"no-matte-{label}", 2)) <= 3

        ui.check_history(before, after, observe=compare)
        return {"fallback": "front", "locked_video_unchanged": True}

    @case("caption-behind-subject")
    def behind_subject(ui):
        out = ui.proof.OUT
        project = out / ui.proof.PROJECT_NAME
        source = ui.proof.ROOT / "crates/plastic-render/tests/fixtures/source-matte-person.png"
        video = out / "subject.mp4"
        ui.proof.run("ffmpeg", "-nostdin", "-v", "error", "-loop", "1", "-framerate", "24",
                     "-i", source, "-vf", "scale=320:180", "-t", "1", "-c:v", "libx264",
                     "-threads", "1", "-pix_fmt", "yuv420p", video)
        ui.proof.run(ui.proof.BIN / "plastic", "media", "add", project, video, "--id", "subject")
        original = ui.video()["items"][0]["id"]
        caption = "occluded-caption"
        phrase = {"type": "caption", "text": "MMMMM", "words": [],
                  "style": {"preset": "classic", "position": "center", "highlight": "#FFFFFF", "overrides": {
                      "font_size": 260, "text_color": "#FFFFFF"}}}
        ui.seed({"op": "patch", "item": original, "set": {"media": "subject", "audio": None, "end": ticks}},
                {"op": "add_track", "id": "captions-proof", "name": "Captions", "kind": "caption", "index": 0},
                {"op": "insert", "track": "captions-proof", "item": {
                    **phrase, "id": caption, "name": "Occlude this caption", "start": 0, "end": ticks // 2,
                }},
                {"op": "insert", "track": "captions-proof", "item": {
                    **phrase, "id": "another-caption", "name": "Copy the layer here",
                    "start": ticks // 2, "end": ticks,
                }})
        before = ui.project()
        ui.proof.run(ui.proof.BIN / "plastic", "app", "seek", ".25", project)
        ui.wait(lambda: (state := ui.app())["playhead"] == .25 and state["shown_frame"] == state["frame"])
        ui.click("caption_transcript")
        ui.click("transcript_caption_0")
        ui.click("caption_transcript")
        ui.wait(lambda: ui.app()["selection"] == caption)
        front = ui.frame("caption-front", .25)
        ui.inspector_scroll("caption_subject_layer")
        ui.click("caption_subject_layer")
        ui.ed.save()
        after = ui.project()
        behind = ui.frame("caption-behind", .25)

        def white(frame):
            return sum(min(frame.rgb(x, y)) >= 225 for x in range(30, 290) for y in range(50, 130))

        assert white(front) > white(behind) + 150 and white(behind) > 100, (white(front), white(behind))
        assert max(abs(a - b) for a, b in zip(front.rgb(20, 130), behind.rgb(20, 130))) < 12

        def compare(label):
            reference = front if label == "undo" else behind
            assert changed_pixels(reference, ui.frame(f"caption-behind-{label}", .25)) <= 3

        ui.check_history(before, after, observe=compare)
        second_before = ui.frame("second-caption-front", .75)
        ui.inspector_scroll("caption_style_all")
        ui.click("caption_style_all")
        ui.ed.save()
        copied = ui.project()
        second_after = ui.frame("second-caption-behind", .75)
        assert white(second_before) > white(second_after) + 150

        def compare_second(label):
            expected = second_before if label == "undo" else second_after
            assert changed_pixels(expected, ui.frame(f"second-caption-{label}", .75)) <= 3

        ui.check_history(after, copied, observe=compare_second)
        ui.inspector_scroll("caption_subject_layer")
        ui.click("caption_subject_layer")
        ui.ed.save()
        returned = ui.project()
        assert changed_pixels(front, ui.frame("caption-front-again", .25)) <= 3
        assert changed_pixels(second_after, ui.frame("second-caption-still-behind", .75)) <= 3

        def compare_foreground(label):
            expected = behind if label == "undo" else front
            assert changed_pixels(expected, ui.frame(f"return-front-{label}", .25)) <= 3

        ui.check_history(copied, returned, observe=compare_foreground)
        return {"front_white": white(front), "behind_white": white(behind),
                "copied_behind_white": white(second_after)}
