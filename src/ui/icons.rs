use eframe::egui::{self, Color32, Painter, Pos2, Rect, Rounding, Sense, Stroke, Vec2};

#[derive(Clone, Copy)]
pub enum Icon {
    Folder,
    Save,
    OpenExternal,
    Play,
    Stop,
    Sun,
    Moon,
    Search,
    Copy,
    Refresh,
    Sliders,
    Warning,
    Image,
    Trash,
}

/// 0 KB 오버헤드 절차적 벡터 아이콘 렌더러 (이모지 깨짐 □ 현상 완전 제거)
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let p = |x: f32, y: f32| Pos2::new(c.x + (x - 0.5) * s, c.y + (y - 0.5) * s);
    let sw = (s * 0.11).clamp(1.2, 2.0);
    let stroke = Stroke::new(sw, color);

    match icon {
        Icon::Folder => {
            let body = Rect::from_min_max(p(0.12, 0.30), p(0.88, 0.82));
            painter.rect_stroke(body, Rounding::same(s * 0.10), stroke);
            painter.line_segment([p(0.12, 0.34), p(0.12, 0.22)], stroke);
            painter.line_segment([p(0.12, 0.22), p(0.42, 0.22)], stroke);
            painter.line_segment([p(0.42, 0.22), p(0.50, 0.30)], stroke);
        }
        Icon::Save => {
            let box_r = Rect::from_min_max(p(0.16, 0.14), p(0.84, 0.86));
            painter.rect_stroke(box_r, Rounding::same(s * 0.08), stroke);
            let slot = Rect::from_min_max(p(0.30, 0.14), p(0.70, 0.40));
            painter.rect_stroke(slot, Rounding::same(1.0), stroke);
            let label = Rect::from_min_max(p(0.28, 0.54), p(0.72, 0.86));
            painter.rect_stroke(label, Rounding::same(1.0), stroke);
        }
        Icon::OpenExternal => {
            let box_r = Rect::from_min_max(p(0.16, 0.30), p(0.70, 0.84));
            painter.rect_stroke(box_r, Rounding::same(s * 0.08), stroke);
            painter.line_segment([p(0.44, 0.56), p(0.84, 0.16)], stroke);
            painter.line_segment([p(0.56, 0.16), p(0.84, 0.16)], stroke);
            painter.line_segment([p(0.84, 0.16), p(0.84, 0.44)], stroke);
        }
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(0.26, 0.18), p(0.82, 0.50), p(0.26, 0.82)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Stop => {
            let r = Rect::from_min_max(p(0.22, 0.22), p(0.78, 0.78));
            painter.rect_filled(r, Rounding::same(s * 0.10), color);
        }
        Icon::Sun => {
            painter.circle_stroke(c, s * 0.20, stroke);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (dx, dy) = (ang.cos(), ang.sin());
                let a = Pos2::new(c.x + dx * s * 0.30, c.y + dy * s * 0.30);
                let b = Pos2::new(c.x + dx * s * 0.42, c.y + dy * s * 0.42);
                painter.line_segment([a, b], stroke);
            }
        }
        Icon::Moon => {
            painter.circle_stroke(c, s * 0.32, stroke);
            painter.circle_filled(
                Pos2::new(c.x + s * 0.16, c.y - s * 0.12),
                s * 0.24,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 45),
            );
        }
        Icon::Search => {
            painter.circle_stroke(p(0.43, 0.43), s * 0.25, stroke);
            painter.line_segment([p(0.61, 0.61), p(0.84, 0.84)], stroke);
        }
        Icon::Copy => {
            let back = Rect::from_min_max(p(0.32, 0.14), p(0.82, 0.68));
            let front = Rect::from_min_max(p(0.18, 0.30), p(0.68, 0.84));
            painter.rect_stroke(back, Rounding::same(s * 0.08), stroke);
            painter.rect_stroke(front, Rounding::same(s * 0.08), stroke);
        }
        Icon::Refresh => {
            painter.circle_stroke(c, s * 0.30, stroke);
            painter.line_segment([p(0.64, 0.18), p(0.84, 0.30)], stroke);
            painter.line_segment([p(0.84, 0.30), p(0.68, 0.42)], stroke);
        }
        Icon::Sliders => {
            for (y, kx) in [(0.26, 0.36), (0.50, 0.68), (0.74, 0.44)] {
                painter.line_segment([p(0.14, y), p(0.86, y)], stroke);
                painter.circle_filled(p(kx, y), s * 0.09, color);
            }
        }
        Icon::Warning => {
            painter.line_segment([p(0.50, 0.16), p(0.86, 0.82)], stroke);
            painter.line_segment([p(0.86, 0.82), p(0.14, 0.82)], stroke);
            painter.line_segment([p(0.14, 0.82), p(0.50, 0.16)], stroke);
            painter.line_segment([p(0.50, 0.38), p(0.50, 0.60)], stroke);
            painter.circle_filled(p(0.50, 0.72), s * 0.055, color);
        }
        Icon::Image => {
            let r = Rect::from_min_max(p(0.14, 0.20), p(0.86, 0.80));
            painter.rect_stroke(r, Rounding::same(s * 0.08), stroke);
            painter.circle_filled(p(0.34, 0.40), s * 0.075, color);
            painter.line_segment([p(0.20, 0.72), p(0.44, 0.48)], stroke);
            painter.line_segment([p(0.44, 0.48), p(0.60, 0.62)], stroke);
            painter.line_segment([p(0.60, 0.62), p(0.76, 0.44)], stroke);
            painter.line_segment([p(0.76, 0.44), p(0.84, 0.72)], stroke);
        }
        Icon::Trash => {
            painter.line_segment([p(0.20, 0.26), p(0.80, 0.26)], stroke);
            painter.line_segment([p(0.38, 0.16), p(0.62, 0.16)], stroke);
            let body = Rect::from_min_max(p(0.26, 0.26), p(0.74, 0.84));
            painter.rect_stroke(body, Rounding::same(s * 0.06), stroke);
            painter.line_segment([p(0.42, 0.40), p(0.42, 0.70)], stroke);
            painter.line_segment([p(0.58, 0.40), p(0.58, 0.70)], stroke);
        }
    }
}

pub fn draw_inline_icon(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_icon(ui.painter(), rect, icon, color);
    }
    resp
}

pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    min_size: Vec2,
    fill: Option<Color32>,
    text_color: Color32,
) -> egui::Response {
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, text_color);

    let icon_size = 15.0_f32;
    let gap = 6.0_f32;
    let pad_x = 12.0_f32;
    let desired_w = (pad_x * 2.0 + icon_size + gap + galley.size().x).max(min_size.x);
    let desired_h = (galley.size().y + 10.0).max(min_size.y);

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(desired_w, desired_h), Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&resp);
        let bg = match fill {
            Some(c) if resp.hovered() => brighten(c, 18),
            Some(c) if resp.is_pointer_button_down_on() => brighten(c, -12),
            Some(c) => c,
            None => visuals.bg_fill,
        };
        let border = if fill.is_some() {
            Stroke::NONE
        } else {
            visuals.bg_stroke
        };
        let rounding = if fill.is_some() {
            Rounding::same(8.0)
        } else {
            visuals.rounding
        };

        ui.painter().rect(rect, rounding, bg, border);

        let content_w = icon_size + gap + galley.size().x;
        let start_x = rect.center().x - content_w * 0.5;
        let icon_rect = Rect::from_center_size(
            Pos2::new(start_x + icon_size * 0.5, rect.center().y),
            Vec2::splat(icon_size),
        );
        paint_icon(ui.painter(), icon_rect, icon, text_color);

        let text_pos = Pos2::new(
            start_x + icon_size + gap,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, text_color);
    }
    resp
}

pub fn small_icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let text_color = ui.visuals().text_color();
    icon_button(ui, icon, label, Vec2::new(0.0, 26.0), None, text_color)
}

fn brighten(c: Color32, delta: i16) -> Color32 {
    let adj = |v: u8| -> u8 { (v as i16 + delta).clamp(0, 255) as u8 };
    Color32::from_rgba_unmultiplied(adj(c.r()), adj(c.g()), adj(c.b()), c.a())
}
