//! Shared widgets: buttons, pills, switches, rows, cards, sparklines, help
//! tooltips, keycaps. All spacing on a 4px grid; hover/selected/disabled
//! states are surface steps + hairlines, never glows.
use super::theme::{anim, t};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

pub fn pos2(x: f32, y: f32) -> Pos2 {
    Pos2::new(x, y)
}

pub fn btn(ui: &mut Ui, label: &str, primary: bool, enabled: bool) -> Response {
    let tk = t();
    let (fill, ink, stroke) = if primary {
        // dark: off-white button with dark ink (deliberate); light: accent
        if super::theme::is_dark() {
            (tk.text, tk.bg, tk.text)
        } else {
            (tk.accent, Color32::WHITE, tk.accent)
        }
    } else {
        (tk.panel2, tk.text, tk.border2)
    };
    let text = egui::RichText::new(label).text_style(egui::TextStyle::Button).color(if enabled {
        ink
    } else {
        tk.muted
    });
    let b = egui::Button::new(text)
        .min_size(Vec2::new(0.0, 32.0))
        .fill(if enabled { fill } else { tk.surface })
        .stroke(Stroke::new(1.0_f32, if enabled { stroke } else { tk.border }))
        .corner_radius(egui::CornerRadius::same(8));
    ui.add_enabled(enabled, b)
}

/// Small ghost icon-ish button (copy, close, eye).
pub fn ghost_btn(ui: &mut Ui, label: &str) -> Response {
    let tk = t();
    let b = egui::Button::new(egui::RichText::new(label).color(tk.text2).size(13.0))
        .min_size(Vec2::new(28.0, 28.0))
        .fill(tk.panel2)
        .stroke(Stroke::new(1.0_f32, tk.border2))
        .corner_radius(egui::CornerRadius::same(8));
    ui.add(b)
}

/// Vertical radio pill (spec: 单选药丸). Filled accent when active.
pub fn pill(ui: &mut Ui, label: &str, selected: bool, enabled: bool) -> Response {
    let tk = t();
    let w = ui.available_width().min(200.0);
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::click());
    if !enabled {
        resp = resp.on_disabled_hover_text("当前不可用");
    }
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    let p = ui.painter();
    let hovered = enabled && resp.hovered();
    let (fill, border) = if selected {
        (tk.accent, tk.accent)
    } else if hovered {
        (tk.panel2, tk.accent)
    } else {
        (tk.surface, tk.border)
    };
    p.rect_filled(rect, 20, fill);
    p.rect_stroke(rect, 20.0, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
    // radio dot
    let c = pos2(rect.left() + 20.0, rect.center().y);
    let ring = if selected { Color32::WHITE } else { tk.muted };
    p.circle_stroke(c, 7.0, Stroke::new(1.5_f32, ring));
    if selected {
        p.circle_filled(c, 4.0, Color32::WHITE);
    }
    let ink = if selected {
        Color32::WHITE
    } else if enabled {
        if hovered { tk.text } else { tk.text2 }
    } else {
        tk.muted
    };
    p.text(
        pos2(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        egui::TextStyle::Button.resolve(ui.style()),
        ink,
    );
    resp
}

/// Compact horizontal segment (settings 药丸组 / 采样间隔).
pub fn seg(ui: &mut Ui, options: &[&str], selected: usize, enabled: bool) -> Option<usize> {
    let tk = t();
    let mut clicked = None;
    let pad = 2.0;
    let h = 28.0;
    let small = egui::TextStyle::Small.resolve(ui.style());
    let widths: Vec<f32> = options
        .iter()
        .map(|o| ui.fonts(|f| f.layout_no_wrap(o.to_string(), small.clone(), tk.text).size().x) + 20.0)
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + pad * 2.0 + 2.0 * (options.len() as f32 - 1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8, tk.inset);
    p.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, tk.border), egui::StrokeKind::Inside);
    let mut x = rect.left() + pad;
    for (i, o) in options.iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.top() + pad), Vec2::new(widths[i], h - pad * 2.0));
        let resp = ui.interact(r, ui.id().with(("seg", i, o)), Sense::click());
        let sel = i == selected;
        if sel {
            p.rect_filled(r, 6, tk.panel2);
        } else if enabled && resp.hovered() {
            p.rect_filled(r, 6, tk.hover);
        }
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            *o,
            small.clone(),
            if !enabled {
                tk.muted
            } else if sel {
                tk.text
            } else {
                tk.text2
            },
        );
        if enabled && resp.clicked() {
            clicked = Some(i);
        }
        x += widths[i] + 2.0;
    }
    clicked
}

pub fn switch(ui: &mut Ui, on: bool, enabled: bool) -> Response {
    let tk = t();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 24.0), Sense::click());
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    let p = ui.painter();
    let fill = if !enabled {
        tk.surface
    } else if on {
        tk.accent
    } else {
        tk.panel2
    };
    p.rect_filled(rect, 12, fill);
    p.rect_stroke(
        rect,
        12.0,
        Stroke::new(1.0_f32, if on && enabled { tk.accent } else { tk.border2 }),
        egui::StrokeKind::Inside,
    );
    let target = if on { 1.0 } else { 0.0 };
    let a = if anim() { ui.ctx().animate_value_with_time(resp.id, target, 0.16) } else { target };
    let cx = egui::lerp((rect.left() + 12.0)..=(rect.right() - 12.0), a);
    let knob = if !enabled {
        tk.muted
    } else if on {
        Color32::WHITE
    } else {
        tk.text2
    };
    p.circle_filled(pos2(cx, rect.center().y), 8.5, knob);
    resp
}

/// "?" help affordance with tooltip (spec: 解释一律 ? + tooltip).
pub fn help(ui: &mut Ui, tip: &str) {
    let tk = t();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    let p = ui.painter();
    let hot = resp.hovered();
    p.circle_stroke(
        rect.center(),
        7.0,
        Stroke::new(1.0_f32, if hot { tk.accent } else { tk.border2 }),
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "?",
        FontId::new(10.0, egui::FontFamily::Proportional),
        if hot { tk.accent_ink } else { tk.muted },
    );
    resp.on_hover_text(tip);
}

#[allow(dead_code)]
pub fn keycap(ui: &mut Ui, label: &str) {
    let tk = t();
    let font = FontId::new(10.0, egui::FontFamily::Monospace);
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), tk.muted));
    let w = galley.size().x + 8.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 16.0), Sense::hover());
    let p = ui.painter();
    p.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, tk.border), egui::StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, label, font, tk.muted);
}

/// Panel container (hero / rows). Returns inner response for layout.
pub fn panel<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let tk = t();
    egui::Frame::new()
        .fill(tk.surface)
        .stroke(Stroke::new(1.0_f32, tk.border))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(20, 16))
        .show(ui, |ui| add(ui))
        .inner
}

/// Rows container: children separated by hairlines, one shared radius.
pub fn rows<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let tk = t();
    egui::Frame::new()
        .fill(tk.surface)
        .stroke(Stroke::new(1.0_f32, tk.border))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(16, 4))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            add(ui)
        })
        .inner
}

/// One row inside `rows`: label (+optional help) left, custom right content.
/// `divider` draws the hairline above (skip for the first row).
pub fn row(ui: &mut Ui, divider: bool, label: &str, tip: Option<&str>, add_right: impl FnOnce(&mut Ui)) {
    let tk = t();
    if divider {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
        ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, tk.border));
    }
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new(label).size(13.5).color(tk.text));
        if let Some(tip) = tip {
            help(ui, tip);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            add_right(ui);
        });
    });
}

pub fn row_val(ui: &mut Ui, val: &str) {
    let tk = t();
    ui.label(egui::RichText::new(val).font(FontId::new(12.0, egui::FontFamily::Monospace)).color(tk.text2));
}

/// Section header: title + quiet context, mono note right-aligned.
pub fn sect(ui: &mut Ui, title: &str, sub: &str, right: &str) {
    let tk = t();
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).size(13.0).strong().color(tk.text));
        if !sub.is_empty() {
            ui.label(egui::RichText::new(sub).size(11.5).color(tk.muted));
        }
        if !right.is_empty() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(right)
                        .font(FontId::new(11.0, egui::FontFamily::Monospace))
                        .color(tk.muted),
                );
            });
        }
    });
    ui.add_space(8.0);
}

#[allow(dead_code)]
pub fn page_title(ui: &mut Ui, title: &str, sub: &str) {
    let tk = t();
    ui.label(egui::RichText::new(title).size(19.0).strong().color(tk.text));
    if !sub.is_empty() {
        ui.add_space(2.0);
        ui.label(egui::RichText::new(sub).size(12.5).color(tk.text2));
    }
    ui.add_space(12.0);
}

#[allow(dead_code)]
pub fn status_word(ui: &mut Ui, word: &str, color: Color32) {
    ui.label(egui::RichText::new(word).font(FontId::new(11.0, egui::FontFamily::Monospace)).color(color));
}

/// Sparkline: gradient-filled area + 2px line, NaN gaps break the run.
pub fn spark(p: &egui::Painter, area: Rect, series: &[f32], ymax: f32, color: Color32) {
    spark_phase(p, area, series, ymax, color, 0.0);
}

/// Sparkline with a horizontal scroll phase (0..1 of one sample step): the
/// line slides left between real samples; a fresh sample resets the phase,
/// so the motion is continuous without fabricating data points.
pub fn spark_phase(p: &egui::Painter, area: Rect, series: &[f32], ymax: f32, color: Color32, phase: f32) {
    let n = series.len();
    if n < 2 || !(ymax > 0.0) {
        return;
    }
    let p = &p.with_clip_rect(area);
    let dx = area.width() / (n - 1) as f32;
    let shift = phase.clamp(0.0, 1.0) * dx;
    let base = area.bottom();
    let mut run: Vec<Pos2> = Vec::new();
    for (i, v) in series.iter().enumerate() {
        if v.is_finite() && *v >= 0.0 {
            let x = area.left() + area.width() * (i as f32 / (n - 1) as f32) - shift;
            let y = base - (v / ymax).clamp(0.0, 1.0) * area.height();
            run.push(pos2(x, y));
        } else if !run.is_empty() {
            spark_run(p, &run, base, color);
            run.clear();
        }
    }
    if !run.is_empty() {
        spark_run(p, &run, base, color);
    }
}

fn spark_run(p: &egui::Painter, run: &[Pos2], base: f32, color: Color32) {
    if run.len() < 2 {
        return;
    }
    let tk = t();
    let mut mesh = egui::Mesh::default();
    let top = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), tk.spark_a);
    let bot = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    for pt in run {
        mesh.colored_vertex(*pt, top);
        mesh.colored_vertex(pos2(pt.x, base), bot);
    }
    for i in 0..run.len() - 1 {
        let a = (i * 2) as u32;
        mesh.indices.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
    }
    p.add(egui::Shape::Mesh(mesh.into()));
    p.add(egui::Shape::line(run.to_vec(), Stroke::new(2.0_f32, color)));
}

/// Large chart with quiet grid + mono axis labels (drawer / subpage heroes).
pub fn big_chart(ui: &mut Ui, series: &[f32], ymax: f32, color: Color32, h: f32, unit: &str) {
    let tk = t();
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 8, tk.inset);
    let plot = Rect::from_min_max(pos2(rect.left() + 40.0, rect.top() + 8.0), pos2(rect.right() - 8.0, rect.bottom() - 8.0));
    let font = FontId::new(10.0, egui::FontFamily::Monospace);
    for frac in [0.0f32, 0.5, 1.0] {
        let y = plot.bottom() - frac * plot.height();
        p.hline(plot.x_range(), y, Stroke::new(1.0_f32, tk.border));
        let label = if unit == "%" {
            format!("{:.0}%", frac * ymax)
        } else {
            fmt_rate(frac * ymax, unit)
        };
        p.text(pos2(plot.left() - 6.0, y), Align2::RIGHT_CENTER, label, font.clone(), tk.muted);
    }
    spark(p, plot, series, ymax, color);
}

pub fn fmt_rate(bps: f32, _unit: &str) -> String {
    let b = bps as f64;
    if !b.is_finite() || b < 0.0 {
        "—".into()
    } else if b >= 1_073_741_824.0 {
        format!("{:.1}G", b / 1_073_741_824.0)
    } else if b >= 1_048_576.0 {
        format!("{:.0}M", b / 1_048_576.0)
    } else if b >= 1024.0 {
        format!("{:.0}K", b / 1024.0)
    } else {
        format!("{:.0}", b)
    }
}

/// Per-core bars. `kinds`: 'P' / 'E' / '?' per logical CPU.
pub fn cores(ui: &mut Ui, loads: &[f32], kinds: &[u8]) {
    let tk = t();
    let n = loads.len();
    if n == 0 {
        ui.label(egui::RichText::new("每核占用不可用").size(12.0).color(tk.muted));
        return;
    }
    let cols = 8usize;
    let gap = 6.0;
    let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let font = FontId::new(10.0, egui::FontFamily::Monospace);
    for chunk_start in (0..n).step_by(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for i in chunk_start..(chunk_start + cols).min(n) {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, 7, tk.inset);
                p.rect_stroke(rect, 7.0, Stroke::new(1.0_f32, tk.border), egui::StrokeKind::Inside);
                let kind = kinds.get(i).copied().unwrap_or(b'?');
                let klabel = match kind {
                    b'P' => "P",
                    b'E' => "E",
                    _ => "",
                };
                let v = loads[i];
                let head = if v.is_finite() { format!("C{i}{klabel} {:.0}%", v) } else { format!("C{i}{klabel} —") };
                p.text(pos2(rect.left() + 7.0, rect.top() + 11.0), Align2::LEFT_CENTER, head, font.clone(), tk.text2);
                let bar = Rect::from_min_size(pos2(rect.left() + 7.0, rect.bottom() - 10.0), Vec2::new(w - 14.0, 3.0));
                p.rect_filled(bar, 2, tk.panel2);
                if v.is_finite() {
                    let fill = Rect::from_min_size(bar.min, Vec2::new(bar.width() * (v / 100.0).clamp(0.0, 1.0), 3.0));
                    p.rect_filled(fill, 2, tk.accent);
                }
            }
        });
        ui.add_space(gap);
    }
}

/// Checkbox row for cleanup selection.
pub fn check(ui: &mut Ui, checked: bool, label: &str) -> bool {
    let tk = t();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_filled(rect, 5, if checked { tk.accent } else { tk.inset });
    p.rect_stroke(rect, 5.0, Stroke::new(1.0_f32, if checked { tk.accent } else { tk.border2 }), egui::StrokeKind::Inside);
    if checked {
        let c = rect.center();
        let ink = if super::theme::is_dark() { tk.bg } else { Color32::WHITE };
        p.line_segment([pos2(c.x - 4.0, c.y), pos2(c.x - 1.0, c.y + 3.0)], Stroke::new(2.0_f32, ink));
        p.line_segment([pos2(c.x - 1.0, c.y + 3.0), pos2(c.x + 4.5, c.y - 3.5)], Stroke::new(2.0_f32, ink));
    }
    let _ = label;
    resp.clicked()
}