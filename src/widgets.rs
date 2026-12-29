//! The painted parts of the interface. The grille is the centrepiece: a speaker cloth whose
//! perforations light up in the shape of the sound.

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Rect, Response, Role, Sense, Slider, Stroke, Ui,
    WidgetInfo, pos2, vec2,
};

use crate::{
    media::{Action, Track},
    protocol::{BANDS, MAX_GAIN},
};

pub const SHELL: Color32 = Color32::from_rgb(0xdd, 0xe4, 0xe8);
pub const SURFACE: Color32 = Color32::from_rgb(0xf3, 0xf6, 0xf7);
pub const CLOTH: Color32 = Color32::from_rgb(0x16, 0x34, 0x49);
pub const PERFORATION: Color32 = Color32::from_rgb(0x35, 0x5b, 0x76);
pub const LIT: Color32 = Color32::from_rgb(0xff, 0xb5, 0x2e);
pub const INK: Color32 = Color32::from_rgb(0x10, 0x26, 0x36);
pub const INK_SOFT: Color32 = Color32::from_rgb(0x4a, 0x61, 0x70);
pub const ALERT: Color32 = Color32::from_rgb(0xa8, 0x32, 0x1e);

const GRILLE_HEIGHT: f32 = 250.0;
const COLUMNS_PER_BAND: usize = 5;
const ROWS: usize = 19;
const GRAB_WIDTH: f32 = 40.0;

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub enum Grille<'a> {
    /// Showing a fixed sound mode.
    Shape([f32; 9]),
    /// Custom: each band can be dragged.
    Editable(&'a mut [f32; 9]),
    Searching,
    Off,
}

/// Returns true when a band edit is finished.
pub fn grille(ui: &mut Ui, mut content: Grille) -> bool {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), GRILLE_HEIGHT), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 28.0, CLOTH);

    let labels = matches!(content, Grille::Shape(_) | Grille::Editable(_));
    let cloth = Rect::from_min_max(
        rect.min + vec2(18.0, 14.0),
        rect.max - vec2(18.0, if labels { 34.0 } else { 14.0 }),
    );
    let band_width = cloth.width() / BANDS.len() as f32;
    let center = |band: usize| cloth.left() + band_width * (band as f32 + 0.5);
    // Matches egui's slider: its handle stops this far from the ends of the track.
    let track = cloth.y_range().shrink(GRAB_WIDTH / 2.5);
    let height = |gain: f32| egui::remap(gain, -MAX_GAIN..=MAX_GAIN, track.max..=track.min);

    let mut edited = false;
    let mut focused = None;
    if let Grille::Editable(gains) = &mut content {
        for (band, gain) in gains.iter_mut().enumerate() {
            let column = Rect::from_center_size(
                pos2(center(band), cloth.center().y),
                vec2(GRAB_WIDTH.min(band_width), cloth.height()),
            );
            // A real slider does the dragging, keyboard and screen reader work; only its looks are replaced.
            // A child doesn't move the layout cursor, so what follows still lands below the grille.
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(column).id_salt(band));
            child.set_opacity(0.0);
            child.spacing_mut().slider_width = column.height();
            child.spacing_mut().interact_size.y = GRAB_WIDTH;
            let slider = child.put(
                column,
                Slider::new(gain, -MAX_GAIN..=MAX_GAIN)
                    .step_by(0.5)
                    .vertical()
                    .show_value(false),
            );
            slider.widget_info(|| {
                WidgetInfo::slider(
                    true,
                    f64::from(*gain),
                    format!("{} hertz, decibels", BANDS[band]),
                )
            });
            edited |= finished(&slider);
            if slider.has_focus() || slider.hovered() || slider.dragged() {
                focused = Some(band);
            }
        }
    }

    let shape = match &content {
        Grille::Shape(gains) => *gains,
        Grille::Editable(gains) => **gains,
        Grille::Searching | Grille::Off => [-MAX_GAIN * 2.0; 9],
    };
    // Glide between modes, but follow the pointer exactly while editing.
    let glide = if matches!(content, Grille::Editable(_)) && ui.input(|i| i.pointer.any_down()) {
        0.0
    } else {
        0.25
    };
    let shape: [f32; 9] = std::array::from_fn(|band| {
        ui.ctx()
            .animate_value_with_time(ui.scope_id().with(("band", band)), shape[band], glide)
    });

    let columns = BANDS.len() * COLUMNS_PER_BAND;
    let step = vec2(cloth.width() / columns as f32, cloth.height() / ROWS as f32);
    let time = ui.input(|i| i.time) as f32;
    for column in 0..columns {
        let x = cloth.left() + step.x * (column as f32 + 0.5);
        let level = height(curve(&shape, (x - cloth.left()) / band_width - 0.5));
        for row in 0..ROWS {
            let at = pos2(x, cloth.top() + step.y * (row as f32 + 0.5));
            let light = if matches!(content, Grille::Searching) {
                let ring = (time * 130.0) % (cloth.width() / 2.0);
                (1.0 - (at.distance(cloth.center()) - ring).abs() / 34.0).max(0.0)
            } else {
                ((at.y - level) / step.y + 0.5).clamp(0.0, 1.0)
            };
            // Dots deep below the curve dim a little, so its edge reads as the brightest part.
            let glow = light * (1.0 - 0.55 * ((at.y - level) / cloth.height()).clamp(0.0, 1.0));
            painter.circle_filled(
                at,
                egui::lerp(1.5..=3.3, light),
                PERFORATION.lerp_to_gamma(LIT, glow),
            );
        }
    }
    if matches!(content, Grille::Searching) {
        ui.ctx().request_repaint();
    }

    if labels {
        for (band, name) in BANDS.iter().enumerate() {
            let at = pos2(center(band), rect.bottom() - 20.0);
            painter.text(
                at,
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(13.0),
                SHELL,
            );
        }
    }
    if let Grille::Editable(gains) = &content {
        for (band, gain) in gains.iter().enumerate() {
            let at = pos2(center(band), height(shape[band]));
            let handle = Rect::from_center_size(at, vec2(30.0, 13.0));
            painter.rect(
                handle,
                6.5,
                SURFACE,
                Stroke::new(3.0, CLOTH),
                egui::StrokeKind::Outside,
            );
            if focused == Some(band) {
                painter.rect_stroke(
                    handle.expand(3.0),
                    9.5,
                    Stroke::new(2.0, LIT),
                    egui::StrokeKind::Outside,
                );
                let above = at.y > cloth.top() + 40.0;
                let tag = Rect::from_center_size(
                    at + vec2(0.0, if above { -27.0 } else { 27.0 }),
                    vec2(50.0, 22.0),
                );
                painter.rect_filled(tag, 6.0, SURFACE);
                painter.text(
                    tag.center(),
                    Align2::CENTER_CENTER,
                    format!("{gain:+.1} dB"),
                    bold(13.0),
                    INK,
                );
            }
        }
    }
    edited
}

/// Smooth (Catmull-Rom) curve through the band values; `x` is in bands and is held level past either end.
fn curve(gains: &[f32; 9], x: f32) -> f32 {
    let x = x.clamp(0.0, 8.0);
    let left = (x as usize).min(7);
    let t = x - left as f32;
    let [a, b, c, d] =
        [left.saturating_sub(1), left, left + 1, (left + 2).min(8)].map(|i| gains[i]);
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

/// A sound mode: a small curve above its name.
pub fn mode_tile(
    ui: &mut Ui,
    width: f32,
    name: &str,
    shape: &[f32; 9],
    selected: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 78.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, name));
    let (fill, line, text) = match (selected, response.hovered()) {
        (true, _) => (CLOTH, LIT, Color32::WHITE),
        (false, true) => (Color32::WHITE, CLOTH, INK),
        (false, false) => (SURFACE, INK_SOFT, INK),
    };
    ui.painter().rect_filled(rect, 14.0, fill);
    focus_ring(ui, &response, rect, 14.0);
    let glyph = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 28.0),
        vec2(width.min(80.0) - 30.0, 22.0),
    );
    let points = (0..=32)
        .map(|i| {
            let x = i as f32 / 32.0;
            let y = egui::remap(
                curve(shape, x * 8.0),
                -MAX_GAIN..=MAX_GAIN,
                glyph.bottom()..=glyph.top(),
            );
            pos2(egui::lerp(glyph.x_range(), x), y)
        })
        .collect();
    ui.painter().line(points, Stroke::new(2.5, line));
    let font = if selected {
        bold(14.0)
    } else {
        FontId::proportional(14.0)
    };
    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 18.0),
        Align2::CENTER_CENTER,
        name,
        font,
        text,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(46.0, 26.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
    let t = ui.ctx().animate_bool(response.id, *on);
    ui.painter()
        .rect_filled(rect, 13.0, INK_SOFT.lerp_to_gamma(CLOTH, t));
    let x = egui::lerp(rect.left() + 13.0..=rect.right() - 13.0, t);
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), 9.0, SURFACE.lerp_to_gamma(LIT, t));
    focus_ring(ui, &response, rect, 13.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The current track with its buttons, laid out from the right. Returns the button pressed.
pub fn player(ui: &mut Ui, track: Option<&Track>) -> Option<Action> {
    let playing = track.is_some_and(|t| t.playing);
    let mut pressed = None;
    for (action, label) in [
        (Action::Next, "Next track"),
        (Action::PlayPause, if playing { "Pause" } else { "Play" }),
        (Action::Previous, "Previous track"),
    ] {
        if transport(ui, action, playing, label, track.is_some()).clicked() {
            pressed = Some(action);
        }
    }
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let Some(track) = track else {
            ui.colored_label(INK_SOFT, "Nothing is playing on this computer.");
            return;
        };
        let title = if track.title.is_empty() {
            "Untitled"
        } else {
            &track.title
        };
        let mut text = egui::text::LayoutJob::default();
        text.append(title, 0.0, egui::TextFormat::simple(bold(16.0), INK));
        if !track.artist.is_empty() {
            let font = FontId::proportional(14.0);
            text.append(
                &track.artist,
                10.0,
                egui::TextFormat::simple(font, INK_SOFT),
            );
        }
        ui.add(egui::Label::new(text).truncate());
    });
    pressed
}

fn transport(ui: &mut Ui, action: Action, playing: bool, label: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(36.0, 36.0), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let main = action == Action::PlayPause;
    let (fill, ink) = match (enabled, main, response.hovered()) {
        (false, ..) => (SURFACE, INK_SOFT.gamma_multiply(0.4)),
        (true, true, _) => (CLOTH, LIT),
        (true, false, true) => (Color32::WHITE, CLOTH),
        (true, false, false) => (SURFACE, CLOTH),
    };
    let painter = ui.painter();
    painter.circle_filled(rect.center(), 18.0, fill);
    let at = |x: f32, y: f32| rect.center() + vec2(x, y);
    let bar = |x: f32| {
        painter.rect_filled(
            Rect::from_center_size(at(x, 0.0), vec2(3.5, 13.0)),
            1.0,
            ink,
        );
    };
    let triangle = |points: [egui::Pos2; 3]| {
        painter.add(egui::Shape::convex_polygon(
            points.to_vec(),
            ink,
            Stroke::NONE,
        ));
    };
    match action {
        Action::PlayPause if playing => {
            bar(-3.5);
            bar(3.5);
        }
        Action::PlayPause => triangle([at(-4.5, -7.5), at(8.0, 0.0), at(-4.5, 7.5)]),
        Action::Next => {
            triangle([at(-6.0, -6.5), at(4.0, 0.0), at(-6.0, 6.5)]);
            bar(5.5);
        }
        Action::Previous => {
            triangle([at(6.0, -6.5), at(6.0, 6.5), at(-4.0, 0.0)]);
            bar(-5.5);
        }
    }
    focus_ring(ui, &response, rect, 18.0);
    if enabled {
        response
            .on_hover_text(label)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn battery(ui: &mut Ui, level: u8, max: u8, charging: bool) {
    let percent = u32::from(level.min(max)) * 100 / u32::from(max);
    let text = if charging {
        format!("Charging, {percent}%")
    } else {
        format!("{percent}%")
    };
    ui.label(egui::RichText::new(text).font(bold(16.0)));
    let (rect, _) = ui.allocate_exact_size(vec2(f32::from(max) * 8.0, 16.0), Sense::hover());
    for cell in 0..max {
        let min = rect.min + vec2(f32::from(cell) * 8.0, 0.0);
        let color = match (cell < level, level) {
            (false, _) => INK_SOFT.gamma_multiply(0.3),
            (true, 1) => ALERT,
            (true, _) => CLOTH,
        };
        ui.painter()
            .rect_filled(Rect::from_min_size(min, vec2(5.0, 16.0)), 2.0, color);
    }
}

fn focus_ring(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            radius + 2.0,
            Stroke::new(2.0, INK),
            egui::StrokeKind::Outside,
        );
    }
}

/// True once per edit: when a drag ends, or on a click or key press.
pub fn finished(slider: &Response) -> bool {
    slider.drag_stopped() || (slider.changed() && !slider.dragged())
}
