#![cfg_attr(windows, windows_subsystem = "windows")] // no console window

mod media;
mod protocol;
mod speaker;
mod widgets;

use std::sync::{
    Arc,
    mpsc::{Receiver, Sender},
};

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, RichText, Slider, Stroke,
    TextStyle,
};
use media::{Action, Track};
use protocol::{AUTO_OFF_MINUTES, CUSTOM, MAX_BATTERY, MAX_VOLUME, MODES, State};
use speaker::{Address, Event, Request};
use tokio::sync::mpsc::UnboundedSender;
use widgets::{ALERT, CLOTH, Grille, INK, INK_SOFT, LIT, SHELL, SURFACE, bold, finished};

struct App {
    requests: UnboundedSender<Request>,
    actions: Sender<Action>,
    events: Receiver<Event>,
    address: Option<Address>,
    state: Option<State>,
    track: Option<Track>,
    connecting: bool,
    error: Option<String>,
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("soundcore-desktop")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("bundled icon"),
            )
            .with_inner_size([540.0, 710.0])
            .with_min_inner_size([480.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Soundcore Desktop",
        options,
        Box::new(|cc| {
            style(&cc.egui_ctx);
            let (requests, request_rx) = tokio::sync::mpsc::unbounded_channel();
            let (event_tx, events) = std::sync::mpsc::channel();
            let (actions, action_rx) = std::sync::mpsc::channel();
            let (media_tx, ctx) = (event_tx.clone(), cc.egui_ctx.clone());
            std::thread::spawn(move || media::run(action_rx, media_tx, || ctx.request_repaint()));
            let runtime = tokio::runtime::Runtime::new()?;
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                runtime.block_on(speaker::run(request_rx, event_tx, || ctx.request_repaint()))
            });
            let _ = requests.send(Request::Connect);
            Ok(Box::new(App {
                requests,
                actions,
                events,
                address: None,
                state: None,
                track: None,
                connecting: true,
                error: None,
            }))
        }),
    )
}

fn style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (family, name, bytes) in [
        (
            FontFamily::Proportional,
            "barlow",
            &include_bytes!("../assets/Barlow-500.ttf")[..],
        ),
        (
            FontFamily::Name("bold".into()),
            "barlow-bold",
            &include_bytes!("../assets/Barlow-600.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        fonts
            .families
            .insert(family, [vec![name.to_owned()], fallback.clone()].concat());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(16.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(15.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(13.0));
        style.text_styles.insert(TextStyle::Heading, bold(28.0));
        style.spacing.item_spacing = [8.0, 8.0].into();
        style.spacing.button_padding = [14.0, 7.0].into();
        style.spacing.slider_rail_height = 8.0;
        let visuals = &mut style.visuals;
        visuals.panel_fill = SHELL;
        visuals.override_text_color = Some(INK);
        visuals.selection.bg_fill = CLOTH;
        visuals.selection.stroke = Stroke::new(2.0, LIT);
        let widgets = &mut visuals.widgets;
        for (state, fill) in [
            (&mut widgets.inactive, SURFACE),
            (&mut widgets.hovered, Color32::WHITE),
            (&mut widgets.active, Color32::WHITE),
        ] {
            state.weak_bg_fill = fill;
            state.bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(2.0, CLOTH);
            state.corner_radius = 10.into();
        }
        widgets.active.bg_stroke = Stroke::new(2.0, INK); // also what keyboard focus looks like
    });
}

/// Drawn on the mode tiles and the grille. Illustrations of each mode's character, not measurements.
fn shape_of(mode: u8, state: &State) -> [f32; 9] {
    match mode {
        0 => [3.0, 2.5, 1.0, -0.5, -1.0, -0.5, 1.0, 2.5, 3.0],
        2 => [-3.0, -2.5, -2.0, -1.0, 0.0, 1.5, 3.0, 4.5, 5.0],
        3 => [5.0, 4.5, 3.0, 1.0, -0.5, -1.0, -1.0, -1.0, -1.0],
        CUSTOM => state.gains,
        _ => [0.0; 9],
    }
}

impl App {
    fn receive(&mut self, dragging: bool) {
        for event in self.events.try_iter() {
            match event {
                Event::Connecting => (self.connecting, self.error) = (true, None),
                Event::Connected(address) => self.address = Some(address),
                Event::State(state) => {
                    self.connecting = false;
                    // Don't pull a slider out from under the pointer; the next poll catches up.
                    if !dragging || self.state.is_none() {
                        self.state = Some(state);
                    }
                }
                Event::Playing(track) => self.track = track,
                Event::Failed(message) => {
                    (self.connecting, self.state, self.error) = (false, None, Some(message));
                }
            }
        }
    }

    fn send(&self, frame: Vec<u8>) {
        let _ = self.requests.send(Request::Send(frame));
    }

    fn offline(&self, ui: &mut egui::Ui) {
        ui.heading("Select 4 Go");
        ui.add_space(6.0);
        widgets::grille(
            ui,
            if self.connecting {
                Grille::Searching
            } else {
                Grille::Off
            },
        );
        ui.add_space(10.0);
        if self.connecting {
            ui.label("Looking for your speaker\u{2026}");
        } else {
            ui.label(self.error.as_deref().unwrap_or_default());
            ui.add_space(4.0);
            let connect = egui::Button::new(
                RichText::new("Connect")
                    .font(bold(16.0))
                    .color(Color32::WHITE),
            )
            .fill(CLOTH);
            if ui.add(connect).clicked() {
                let _ = self.requests.send(Request::Connect);
            }
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, mut state: State) {
        ui.horizontal(|ui| {
            ui.heading("Select 4 Go");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                widgets::battery(ui, state.battery, MAX_BATTERY, state.charging);
            });
        });
        ui.add_space(6.0);

        let custom = state.mode == CUSTOM;
        let shape = shape_of(state.mode, &state);
        let mut edited = widgets::grille(
            ui,
            if custom {
                Grille::Editable(&mut state.gains)
            } else {
                Grille::Shape(shape)
            },
        );

        ui.horizontal(|ui| {
            let width =
                (ui.available_width() - 8.0 * (MODES.len() - 1) as f32) / MODES.len() as f32;
            for (mode, name) in MODES {
                let tile = widgets::mode_tile(
                    ui,
                    width,
                    name,
                    &shape_of(mode, &state),
                    state.mode == mode,
                );
                if tile.clicked() && state.mode != mode {
                    state.mode = mode;
                    self.send(protocol::set_mode(mode));
                }
            }
        });
        ui.horizontal(|ui| {
            ui.set_min_height(34.0);
            if custom {
                ui.colored_label(INK_SOFT, "Drag the grille to shape the sound.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Reset to flat").clicked() {
                        state.gains = [0.0; 9];
                        edited = true;
                    }
                });
            } else {
                ui.colored_label(INK_SOFT, "Choose Custom to shape the sound yourself.");
            }
        });
        if edited {
            self.send(state.set_gains());
        }
        ui.add_space(6.0);

        row(ui, "Playing", |ui| {
            if let Some(action) = widgets::player(ui, self.track.as_ref()) {
                let _ = self.actions.send(action);
            }
        });
        row(ui, "Volume", |ui| {
            let percent = f32::from(state.volume) * 100.0 / f32::from(MAX_VOLUME);
            ui.add_sized(
                [44.0, 26.0],
                egui::Label::new(RichText::new(format!("{percent:.0}%")).font(bold(16.0))),
            );
            ui.spacing_mut().slider_width = ui.available_width() - 16.0;
            ui.spacing_mut().interact_size.y = 26.0;
            let slider = ui.add(
                Slider::new(&mut state.volume, 0..=MAX_VOLUME)
                    .show_value(false)
                    .trailing_fill(true),
            );
            slider.widget_info(|| {
                egui::WidgetInfo::slider(true, f64::from(percent), "Volume, percent")
            });
            if finished(&slider) {
                self.error = self
                    .address
                    .as_ref()
                    .and_then(|a| speaker::set_volume(a, state.volume).err());
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(ALERT, error);
        }

        row(ui, "Auto power off", |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let minutes = (0..)
                .zip(AUTO_OFF_MINUTES)
                .map(|(index, m)| (Some(index), format!("{m} min")));
            for (index, label) in minutes
                .chain([(None, "Never".to_owned())])
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                let selected = state.auto_off == index;
                let color = if selected { Color32::WHITE } else { INK };
                let choice = egui::Button::selectable(selected, RichText::new(label).color(color));
                if ui.add(choice).clicked() && !selected {
                    state.auto_off = index;
                    self.send(protocol::set_auto_off(index));
                }
            }
        });

        row(ui, "Voice prompts", |ui| {
            if widgets::switch(ui, &mut state.prompts, "Voice prompts").changed() {
                self.send(protocol::set_prompts(state.prompts));
            }
        });

        ui.add_space(8.0);
        let about = format!(
            "Firmware {}, serial number {}",
            state.firmware, state.serial
        );
        ui.label(RichText::new(about).small().color(INK_SOFT));
        self.state = Some(state);
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        self.receive(ui.ctx().input(|i| i.pointer.any_down()));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(SHELL))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    // Keep a comfortable width when the window is maximised.
                    let margin = ((ui.available_width() - 640.0) / 2.0).max(24.0);
                    let area = ui
                        .available_rect_before_wrap()
                        .shrink2(egui::vec2(margin, 20.0));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                        match self.state.clone() {
                            Some(state) => self.controls(ui, state),
                            None => self.offline(ui),
                        }
                        ui.add_space(20.0);
                    });
                });
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

/// A setting: its name on the left, its control on the right.
fn row(ui: &mut egui::Ui, name: &str, control: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(38.0);
        ui.add_sized([110.0, 38.0], |ui: &mut egui::Ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(name)
            })
            .inner
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use widgets::finished;

    #[test]
    fn slider_reports_one_edit_per_drag() {
        let ctx = egui::Context::default();
        let (mut value, mut edits, mut rect) = (0.0, 0, egui::Rect::NOTHING);
        let mut pass = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let output = ctx.run_ui(input, |ui| {
                let slider = ui.add(Slider::new(&mut value, 0.0..=1.0).show_value(false));
                edits += u32::from(finished(&slider));
                rect = slider.rect;
            });
            output.drop_without_applying_deltas();
            rect
        };
        pass(vec![]);
        let rect = pass(vec![]);
        let at = |x| rect.left_center() + egui::vec2(rect.width() * x, 0.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        pass(vec![
            egui::Event::PointerMoved(at(0.2)),
            button(at(0.2), true),
        ]);
        for x in [0.4, 0.6, 0.8] {
            pass(vec![egui::Event::PointerMoved(at(x))]);
        }
        pass(vec![button(at(0.8), false)]);
        pass(vec![]);
        assert!(value > 0.7);
        assert_eq!(edits, 1);
    }
}
