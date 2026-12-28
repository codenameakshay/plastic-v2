//! Settings › iPhone: turn the remote service on, show a pairing code, remove phones.
use super::Dashboard;
use crate::{chrome::{self, text_button}, theme as t};
use gpui::{AnyElement, Context, Div, div, prelude::*, px, rgb};
use plastic_remote::{agent, devices::{Device, Devices}, pairing, server, settings::Settings, state_dir};
use std::{path::PathBuf, sync::Arc, time::Duration};

/// Pixels per QR module, so the code is sharp on every display.
const MODULE: u32 = 6;

#[derive(Default)]
pub(super) struct RemotePanel {
    status: Status,
    code: Option<Arc<gpui::RenderImage>>,
    paired: Option<String>,
    working: bool,
    error: Option<String>,
    watching: bool,
}

#[derive(Default, Clone, PartialEq)]
struct Status {
    on: bool,
    running: bool,
    /// The login item starts another copy of Plastic, for example one from an older folder.
    elsewhere: bool,
    stay_awake: bool,
    browse: bool,
    blocked: bool,
    pairing: bool,
    devices: Vec<Device>,
}

fn editor() -> anyhow::Result<PathBuf> {
    Ok(std::env::current_exe()?.canonicalize()?)
}

fn status() -> anyhow::Result<Status> {
    let dir = state_dir()?;
    let (running, settings) = (server::running(&dir), Settings::read(&dir)?);
    Ok(Status {
        on: agent::is_on(), running: running.is_some(),
        blocked: running.is_some_and(|running| plastic_remote::address::blocked(running.port)),
        elsewhere: agent::program().is_some_and(|program| editor().is_ok_and(|editor| editor != program)),
        stay_awake: settings.stay_awake, browse: settings.browse, pairing: pairing::is_open(&dir),
        devices: Devices::new(&dir).list()?,
    })
}

fn picture(code: &[Vec<bool>]) -> Arc<gpui::RenderImage> {
    // Scanners need four light modules around the code.
    let side = (code.len() as u32 + 8) * MODULE;
    let pixels = image::RgbaImage::from_fn(side, side, |x, y| {
        let dark = (y / MODULE).checked_sub(4).zip((x / MODULE).checked_sub(4))
            .is_some_and(|(y, x)| code.get(y as usize).and_then(|row| row.get(x as usize)) == Some(&true));
        image::Rgba(if dark { [0, 0, 0, 255] } else { [255; 4] })
    });
    Arc::new(gpui::RenderImage::new(smallvec::smallvec![image::Frame::new(pixels)]))
}

fn start_pairing() -> anyhow::Result<Vec<Vec<bool>>> {
    let dir = state_dir()?;
    if server::running(&dir).is_none() {
        agent::turn_on(&editor()?)?;
        for _ in 0..50 {
            if server::running(&dir).is_some() { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let port = server::running(&dir).ok_or_else(|| anyhow::anyhow!("The iPhone service did not start."))?.port;
    pairing::invite(&dir, port)?.qr()
}

impl Dashboard {
    /// Runs one change off the main thread, then shows the result.
    fn remote_change<T: Send + 'static>(
        &mut self, cx: &mut Context<Self>, change: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
        done: impl FnOnce(&mut RemotePanel, T) + 'static,
    ) {
        if self.remote.working { return; }
        self.remote.working = true;
        self.remote.error = None;
        cx.spawn(async move |view, cx| {
            let result = cx.background_executor().spawn(async move { change() }).await;
            let _ = view.update(cx, |view, cx| {
                view.remote.working = false;
                match result {
                    Ok(value) => done(&mut view.remote, value),
                    Err(error) => view.remote.error = Some(format!("{error:#}")),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    /// Follows the service while Settings is open: a phone pairs or leaves from outside this window.
    pub(super) fn watch_remote(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.remote.watching, true) { return; }
        cx.spawn(async move |view, cx| {
            loop {
                let status = cx.background_executor().spawn(async { status() }).await;
                let open = view.update(cx, |view, cx| {
                    if let Ok(status) = status && view.remote.status != status {
                        if view.remote.code.is_some() && !status.pairing {
                            view.remote.code = None;
                            view.remote.paired = status.devices.iter().find(|device| !view.remote.status.devices.contains(device))
                                .map(|device| device.name.clone());
                        }
                        view.remote.status = status;
                        cx.notify();
                    }
                    view.remote.watching = view.show_settings;
                    view.show_settings
                });
                if !open.unwrap_or(false) { return; }
                cx.background_executor().timer(Duration::from_millis(700)).await;
            }
        }).detach();
    }

    pub(super) fn remote_card(&self, card: Div, cx: &Context<Self>) -> AnyElement {
        let remote = &self.remote;
        let status = &remote.status;
        let button = |id: &'static str, label: &'static str| t::keyboard_button(text_button(id, label));
        let row = || chrome::flex_row().gap(px(t::XL)).justify_between().pt(px(t::MD)).border_t_1().border_color(gpui::rgba(t::BORDER));
        let text = |text: String| chrome::body_text(text).flex_1().min_w(px(0.)).max_w(px(t::PROSE_MAX));
        let state = if remote.working { "Working…" } else if status.running { "On. Paired iPhones can connect, also when Plastic is closed." }
            else if status.on { "Starting…" } else { "Off. Turn it on to edit from Plastic on your iPhone while this Mac does the work." };
        card.child(chrome::heading("iPhone"))
            .child(row().child(text(state.into())).child(if status.on || status.running {
                button("remote-off", "Turn off").on_click(cx.listener(|this, _, _, cx| {
                    this.remote_change(cx, agent::turn_off, |remote, ()| remote.code = None);
                }))
            } else {
                button("remote-on", "Turn on").on_click(cx.listener(|this, _, _, cx| {
                    this.remote_change(cx, || agent::turn_on(&editor()?), |_, ()| {});
                }))
            }))
            .when(status.blocked, |card| card.child(div().text_color(rgb(t::WARNING)).child(plastic_remote::address::BLOCKED)))
            .when(status.elsewhere, |card| card.child(row()
                .child(text("Another copy of Plastic runs the iPhone service.".into()))
                .child(button("remote-here", "Use this copy").on_click(cx.listener(|this, _, _, cx| {
                    this.remote_change(cx, || agent::turn_on(&editor()?), |_, ()| {});
                })))))
            .child(row().child(match &remote.code {
                Some(code) => div().flex().flex_col().gap(px(t::MD))
                    .child(gpui::img(code.clone()).size(px(260.)).rounded(px(t::CONTROL_RADIUS)))
                    .child(chrome::meta_text("Open Plastic on your iPhone and scan this code. It works once and closes after 5 minutes.")),
                None => text(remote.paired.as_ref().map_or_else(
                    || "Pair an iPhone once. After that it connects by itself.".into(),
                    |name| format!("Paired with {name}. If that is not your phone, remove it below."))),
            }).child(if remote.code.is_some() {
                button("remote-pair-cancel", "Cancel").on_click(cx.listener(|this, _, _, cx| {
                    this.remote_change(cx, || pairing::close(&state_dir()?), |remote, ()| remote.code = None);
                }))
            } else {
                button("remote-pair", "Pair an iPhone").on_click(cx.listener(|this, _, _, cx| {
                    this.remote_change(cx, start_pairing, |remote, code| {
                        remote.paired = None;
                        remote.status.pairing = true;
                        remote.code = Some(picture(&code));
                    });
                }))
            }))
            .children(status.devices.iter().map(|device| {
                let id = device.id.clone();
                let seen = if device.last_seen == 0 { "Never connected".into() } else {
                    let ago = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_secs()).saturating_sub(device.last_seen);
                    match ago { 0..60 => "Connected just now".into(), 60..3600 => format!("Connected {} min ago", ago / 60),
                        3600..86_400 => format!("Connected {} h ago", ago / 3600), _ => format!("Connected {} days ago", ago / 86_400) }
                };
                row().child(div().flex().flex_col().flex_1().min_w(px(0.)).child(chrome::body_text(device.name.clone())).child(chrome::meta_text(seen)))
                    .child(t::keyboard_button(text_button(gpui::SharedString::from(format!("remote-remove:{id}")), "Remove"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.remote_change(cx, move || Devices::new(&state_dir()?).revoke(&id), |_, ()| {});
                        })))
            }))
            .child(row().child(text(if status.stay_awake { "This Mac stays awake while it has power, so your iPhone can always connect.".into() }
                else { "This Mac may sleep when idle. A sleeping Mac cannot answer your iPhone.".into() }))
                .child(button("remote-awake", if status.stay_awake { "Let it sleep" } else { "Keep awake" }).on_click(cx.listener(|this, _, _, cx| {
                    let on = !this.remote.status.stay_awake;
                    this.remote_change(cx, move || Settings::change(&state_dir()?, |settings| settings.stay_awake = on), |_, _| {});
                }))))
            .child(row().child(text(if status.browse { "Your iPhone can look through this Mac's media folders and drives, and add footage from them.".into() }
                else { "Your iPhone sees only your projects and their media.".into() }))
                .child(button("remote-browse", if status.browse { "Hide my folders" } else { "Allow media folders" }).on_click(cx.listener(|this, _, _, cx| {
                    let on = !this.remote.status.browse;
                    this.remote_change(cx, move || Settings::change(&state_dir()?, |settings| settings.browse = on), |_, _| {});
                }))))
            .children(remote.error.as_ref().map(|error| div().text_color(rgb(t::ERROR)).child(error.clone())))
            .into_any_element()
    }
}
