use super::*;
use crate::chrome::{flex_row, text_button};
use crate::project_menus::ProjectMenu;
use crate::theme as t;
use crate::x2_bindings::{Bindings, Command, Preset, SHORTCUTS, settings_file};
use gpui::{Div, Entity, SharedString};

pub(crate) fn install(cx: &mut App) {
    let bindings = match settings_file().and_then(|file| Bindings::load(&file)) {
        Ok(bindings) => bindings,
        Err(error) => {
            eprintln!("Could not load keyboard shortcuts: {error:#}");
            Bindings::default()
        }
    };
    bindings.install(cx);
}

pub(crate) fn connect(editor: &Entity<Preview>, window: &mut Window, cx: &mut App) {
    let weak = editor.downgrade();
    cx.intercept_keystrokes(move |event, _, cx| {
        let Some(editor) = weak.upgrade() else { return; };
        if editor.read(cx).capturing_binding() {
            editor.update(cx, |editor, cx| editor.capture_binding(&event.keystroke, cx));
            cx.stop_propagation();
        }
    }).detach();
    editor.update(cx, |_, cx| cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active()
            && let Ok(next) = settings_file().and_then(|file| Bindings::load(&file))
            && &next != cx.global::<Bindings>()
        {
            next.install(cx);
            cx.notify();
        }
    }).detach());
}

pub(crate) fn shortcut_handler(command: Command) -> Option<fn(&mut Preview, Command, &mut Window)> {
    use Command::*;
    let handler: fn(&mut Preview, Command, &mut Window) = match command {
        Play => |this, _, _| this.toggle(),
        FasterPlayback | SlowerPlayback => |this, command, _| this.step_playback_rate(command == FasterPlayback),
        SeekBack => |this, _, _| this.seek(this.target.saturating_sub(this.fps as u64 * 5)),
        SeekForward => |this, _, _| this.seek(this.target + this.fps as u64 * 5),
        FrameBack => |this, _, _| this.seek(this.target.saturating_sub(1)),
        FrameForward => |this, _, _| this.seek(this.target + 1),
        Beginning => |this, _, _| this.seek(0),
        End => |this, _, _| this.seek(this.total.saturating_sub(1)),
        Split => |this, _, _| this.split_at_playhead(),
        SplitMode => |this, _, _| this.toggle_split_mode(),
        TrimStart | TrimEnd => |this, command, _| this.trim_to_head(command == TrimStart),
        RippleDelete => |this, _, _| this.ripple_delete_selected(),
        ZoomIn | ZoomOut => |this, command, window| {
            let mid = timeline::LABEL_W + Preview::lane_width(window) / 2.0;
            this.chrome.fit_previous = None;
            this.view.zoom_at(if command == ZoomIn { 1.5 } else { 1.0 / 1.5 }, mid);
        },
        Marker => |this, _, _| this.add_marker(),
        Keyframe => |this, _, _| this.add_keyframe(),
        SelectAll => |this, _, _| this.select_all_items(),
        Undo => |this, _, _| this.undo(),
        Redo => |this, _, _| this.redo(),
        Title => |this, _, _| this.add_title(),
        Captions => |this, _, window| this.reveal_inspector(panels::Panel::Caption, window),
        Colour => |this, _, window| this.reveal_inspector(panels::Panel::Colour, window),
        ToggleLibrary => |this, _, window| this.toggle_dock(chrome::SidePanel::Library, window),
        Save | KeepLocal => |this, command, _| this.save(command == KeepLocal),
        Export => |this, _, window| {
            this.toggle_export_dialog();
            window.focus(&this.focus);
        },
        Copy => |this, _, _| this.copy_selection(),
        Cut => |this, _, _| this.cut_selection(),
        Paste => |this, _, _| this.paste(),
        PasteEffects => |this, _, _| this.paste_effects(&this.selection_ids()),
        Duplicate => |this, _, _| this.duplicate_selection(),
        TakeExternal => |this, _, _| this.take_theirs(),
        MarkerBack | MarkerForward => |this, command, _| this.jump_marker(command == MarkerForward),
        NudgeBack | NudgeForward => |this, command, _| this.nudge_selection(if command == NudgeBack { -1 } else { 1 }),
        JogReverse | JogStop | JogForward => |this, command, _| this.jog(command),
        MarkIn | MarkOut => |this, command, _| this.mark(command == MarkOut),
        ClearRange => |this, _, _| this.clear_range(),
        PlayRange => |this, _, _| this.play_range(),
        ToggleLoop => |this, _, _| this.toggle_loop(),
        PrevEdit | NextEdit => |this, command, _| this.jump_edit(command == NextEdit),
        GoToTimecode => |this, _, _| this.ask_timecode(),
        Tool(_) => |this, command, _| {
            if let Tool(tool) = command { this.set_tool(tool); }
        },
        Workspace(_) => |this, command, window| {
            if let Workspace(workspace) = command { this.set_workspace(workspace, window); }
        },
        Guides => |this, _, _| this.toggle_guides(),
        Scopes => |this, _, _| this.toggle_scopes(),
        Append | InsertEdit | Overwrite => |this, command, _| this.source_edit(command),
        Timeline(_) => |this, command, window| {
            if let Timeline(action) = command { this.run_timeline_shortcut(action, window); }
        },
    };
    Some(handler)
}

impl Preview {
    pub(crate) fn run_configured_shortcut(&mut self, command: Command, window: &mut Window) {
        if let Some(run) = shortcut_handler(command) {
            run(self, command, window);
        }
    }

    fn store_bindings(&mut self, next: Result<Bindings>, cx: &mut Context<Self>) {
        let saved = next.and_then(|bindings| {
            bindings.save(&settings_file()?)?;
            Ok(bindings)
        });
        match saved {
            Ok(bindings) => {
                bindings.install(cx);
                self.chrome.binding_capture = None;
                self.chrome.binding_error = None;
            }
            Err(error) => self.chrome.binding_error = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    pub(crate) fn capturing_binding(&self) -> bool {
        self.chrome.project_page == Some(ProjectMenu::Settings) && self.chrome.binding_capture.is_some()
    }

    fn capture_binding(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) {
        let Some(id) = self.chrome.binding_capture else { return; };
        if key.key == "escape" {
            self.chrome.binding_capture = None;
            self.chrome.binding_error = None;
            cx.notify();
        } else if let Some(spec) = SHORTCUTS.iter().find(|spec| spec.id == id) {
            self.store_bindings(cx.global::<Bindings>().rebind(spec, key), cx);
        }
    }

    pub(crate) fn binding_settings(&self, cx: &Context<Self>) -> Div {
        let current = cx.global::<Bindings>();
        let button = |id: SharedString, label: SharedString| t::keyboard_button(text_button(id, label));
        let presets = Preset::ALL.into_iter().enumerate().map(|(index, preset)| {
            button(format!("x2-preset-{index}").into(), preset.label().into())
                .when(preset == current.preset, |button| button.bg(rgb(t::RAISED)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if preset != cx.global::<Bindings>().preset {
                        this.store_bindings(Ok(Bindings::for_preset(preset)), cx);
                    }
                }))
        });
        let rows = SHORTCUTS.iter().map(|spec| {
            let editing = self.chrome.binding_capture == Some(spec.id);
            let change = button(format!("x2-bind-{}", spec.id).into(),
                if editing { "Press keys · Esc cancels".into() } else { current.label(spec.command).into() })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.chrome.binding_capture = Some(spec.id);
                    this.chrome.binding_error = None;
                    window.focus(&this.focus);
                    cx.notify();
                }));
            flex_row().gap(px(t::XS))
                .child(div().flex_1().child(spec.name)).child(change)
                .when(current.is_bound(spec.command), |row| row.child(
                    button(format!("x2-clear-{}", spec.id).into(), "Clear".into())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.store_bindings(cx.global::<Bindings>().unbind(spec), cx);
                        }))))
                .when(current.customized(spec.id), |row| row.child(
                    button(format!("x2-reset-{}", spec.id).into(), "Reset".into())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.store_bindings(cx.global::<Bindings>().reset(spec), cx);
                        }))))
        });
        div().flex().flex_col().gap(px(t::SM)).pt(px(t::SM))
            .child(flex_row().justify_between()
                .child("Shortcut preset")
                .child(button("x2-reset-all".into(), "Reset all".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.store_bindings(Ok(Bindings::for_preset(cx.global::<Bindings>().preset)), cx);
                    }))))
            .child(flex_row().flex_wrap().gap(px(t::XS)).children(presets))
            .child(div().text_color(rgb(t::SECONDARY))
                .child("Select a shortcut to change it. A new preset replaces custom shortcuts."))
            .when_some(self.chrome.binding_error.clone(), |list, error|
                list.child(div().text_color(rgb(t::WARNING)).child(error)))
            .children(rows)
    }
}
