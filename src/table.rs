//! A virtualised, sortable, clickable table painted by hand (no extra crates).

use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, ScrollArea, Sense, Stroke, Ui};

use crate::theme::*;

pub struct Col {
    pub title: &'static str,
    /// Fixed width in px; 0.0 means "take the remaining space".
    pub width: f32,
    pub right: bool,
    pub help: &'static str,
}

pub enum Cell {
    T(String),
    C(String, Color32),
    Bar(f32, Color32, String),
}

pub struct Row {
    /// Some(checked) shows a checkbox for this row.
    pub check: Option<bool>,
    pub id: u64,
    pub cells: Vec<Cell>,
}

#[derive(Default)]
pub struct Out {
    pub toggled: Option<u64>,
    pub clicked: Option<u64>,
    pub sort_col: Option<usize>,
}

const ROW_H: f32 = 30.0;

static SCROLL_TO: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// ask the next table that has a row with this id to scroll it into view (and forget the request once it has)
pub fn scroll_to_row(id: u64) {
    if let Ok(mut g) = SCROLL_TO.lock() {
        *g = Some(id);
    }
}

/// `text` cut to `max_w` points with an ellipsis, and whether it was cut
fn fit(ui: &Ui, text: &str, font: &FontId, max_w: f32) -> (String, bool) {
    let w = |t: &str| ui.painter().layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x;
    if w(text) <= max_w {
        return (text.to_string(), false);
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let t: String = chars[..mid].iter().collect::<String>() + "…";
        if w(&t) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    (chars[..lo].iter().collect::<String>().trim_end().to_string() + "…", true)
}

pub fn table(
    ui: &mut Ui,
    cols: &[Col],
    rows: &[Row],
    selected: Option<u64>,
    sort: (usize, bool),
    height: f32,
) -> Out {
    let fixed: f32 = cols.iter().map(|c| c.width).sum();
    let avail = ui.available_width();
    let needed = fixed + 130.0 + 16.0;
    // a little too wide: the fixed columns give up to a quarter of their width before the table resorts to scrolling sideways
    let scale = ((avail - 16.0 - 130.0) / fixed.max(1.0)).clamp(0.85, 1.0);
    if needed > avail && scale < 1.0 && fixed * scale + 130.0 + 16.0 <= avail + 0.5 {
        return table_body(ui, cols, rows, selected, sort, height, avail, scale);
    }
    if needed > avail {
        // Too many columns for the space: scroll sideways instead of overlapping.
        ScrollArea::horizontal().id_salt("table_h").auto_shrink([false, false]).show(ui, |ui| {
            ui.set_width(needed);
            table_body(ui, cols, rows, selected, sort, height - 14.0, needed, 1.0)
        }).inner
    } else {
        table_body(ui, cols, rows, selected, sort, height, avail, 1.0)
    }
}

fn table_body(
    ui: &mut Ui,
    cols: &[Col],
    rows: &[Row],
    selected: Option<u64>,
    sort: (usize, bool),
    height: f32,
    total_w: f32,
    scale: f32,
) -> Out {
    let mut out = Out::default();
    let gutter = if rows.iter().any(|r| r.check.is_some()) { 32.0 } else { 0.0 };
    let fixed: f32 = cols.iter().map(|c| c.width * scale).sum::<f32>() + gutter;
    let flex_n = cols.iter().filter(|c| c.width == 0.0).count().max(1) as f32;
    let flex_w = ((total_w - fixed - 16.0) / flex_n).max(90.0);
    let widths: Vec<f32> = cols.iter().map(|c| if c.width == 0.0 { flex_w } else { c.width * scale }).collect();

    // header
    let (hr, _) = ui.allocate_exact_size(vec2(total_w, 30.0), Sense::hover());
    ui.painter().rect_filled(hr, CornerRadius::same(8), c_card2());
    let mut x = hr.left() + 10.0 + gutter;
    for (i, c) in cols.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(x, hr.top()), vec2(widths[i], hr.height()));
        let resp = ui.interact(cell, ui.id().with(("hdr", i)), Sense::click());
        let arrow = if sort.0 == i { if sort.1 { " ▼" } else { " ▲" } } else { "" };
        let color = if sort.0 == i { c_accent() } else { c_dim() };
        let (pos, al) = if c.right { (pos2(cell.right() - 10.0, cell.center().y), Align2::RIGHT_CENTER) } else { (pos2(cell.left(), cell.center().y), Align2::LEFT_CENTER) };
        ui.painter().text(pos, al, format!("{}{}", crate::i18n::tr(c.title), arrow), FontId::proportional(12.5), color);
        let spoken = format!("{} {}", crate::i18n::tr("Sort by"), crate::i18n::tr(c.title));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, spoken.clone()));
        crate::widgets::focus_ring(ui, &resp, cell);
        if resp.clicked() {
            out.sort_col = Some(i);
        }
        if !c.help.is_empty() {
            resp.on_hover_text(c.help);
        }
        x += widths[i];
    }

    // arrow keys move the selection (when no text field has the keyboard); Home and End go to the ends; the moved-to row is scrolled into view
    let mut want_scroll: Option<usize> = None;
    if !ui.ctx().wants_keyboard_input() && !rows.is_empty() {
        let cur = selected.and_then(|id| rows.iter().position(|r| r.id == id));
        let step = ui.input(|i| {
            if i.key_pressed(egui::Key::ArrowDown) { Some(1i64) } else if i.key_pressed(egui::Key::ArrowUp) { Some(-1) } else if i.key_pressed(egui::Key::PageDown) { Some(8) } else if i.key_pressed(egui::Key::PageUp) { Some(-8) } else { None }
        });
        if let (Some(st), Some(c)) = (step, cur) {
            let n = (c as i64 + st).clamp(0, rows.len() as i64 - 1) as usize;
            if n != c {
                out.clicked = Some(rows[n].id);
                want_scroll = Some(n);
            }
        }
    }
    if let Some(id) = SCROLL_TO.lock().ok().and_then(|g| *g) {
        if let Some(i) = rows.iter().position(|r| r.id == id) {
            want_scroll = Some(i);
            if let Ok(mut g) = SCROLL_TO.lock() {
                *g = None;
            }
        }
    }
    let mut area = ScrollArea::vertical().auto_shrink([false, false]).max_height(height);
    if let Some(i) = want_scroll {
        // put the row a little below the top, so the rows before it are visible too
        area = area.vertical_scroll_offset((i as f32 - 2.0).max(0.0) * (ROW_H + ui.spacing().item_spacing.y));
    }
    area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
        for ri in range {
            let row = &rows[ri];
            let (rect, resp) = ui.allocate_exact_size(vec2(total_w - 8.0, ROW_H), Sense::click());
            let sel = selected == Some(row.id);
            if sel {
                ui.painter().rect_filled(rect, CornerRadius::same(8), c_accent().linear_multiply(0.22));
                ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, c_accent().linear_multiply(0.7)), egui::StrokeKind::Inside);
            } else if resp.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(8), c_row_hover());
            } else if ri % 2 == 1 {
                ui.painter().rect_filled(rect, CornerRadius::same(8), c_row_alt());
            }
            // the row has a name for a screen reader: its first cell, then the others
            let spoken = row.cells.iter().map(|c| match c { Cell::T(t) | Cell::C(t, _) | Cell::Bar(_, _, t) => t.as_str() }).collect::<Vec<_>>().join(", ");
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, sel, spoken.clone()));
            crate::widgets::focus_ring(ui, &resp, rect);
            // Enter or Space on a focused row selects it, like a click
            if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)) {
                out.clicked = Some(row.id);
            }
            let mut x = rect.left() + 10.0;
            let mut toggled_here = false;
            if let Some(ch) = row.check {
                let cb = Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), vec2(20.0, 20.0));
                let cr = ui.interact(cb.expand(4.0), ui.id().with(("chk", row.id, ri)), Sense::click());
                let on = ch;
                ui.painter().rect_filled(cb, CornerRadius::same(5), if on { c_accent() } else { c_inset() });
                ui.painter().rect_stroke(cb, CornerRadius::same(5), Stroke::new(1.5_f32, if on || cr.hovered() { c_accent() } else { c_btn_border() }), egui::StrokeKind::Inside);
                if on {
                    ui.painter().line_segment([cb.left_center() + vec2(4.0, 1.0), cb.center() + vec2(-1.0, 4.5)], Stroke::new(2.0_f32, c_on_accent()));
                    ui.painter().line_segment([cb.center() + vec2(-1.0, 4.5), cb.right_center() + vec2(-3.5, -4.0)], Stroke::new(2.0_f32, c_on_accent()));
                }
                if cr.clicked() {
                    out.toggled = Some(row.id);
                    toggled_here = true;
                }
                x += gutter;
            }
            for (ci, cell) in row.cells.iter().enumerate() {
                let w = widths[ci];
                let crect = Rect::from_min_size(pos2(x, rect.top()), vec2(w - 6.0, ROW_H));
                let p = ui.painter().with_clip_rect(crect);
                let right = cols[ci].right;
                let (pos, al) = if right { (pos2(crect.right() - 4.0, crect.center().y), Align2::RIGHT_CENTER) } else { (pos2(crect.left(), crect.center().y), Align2::LEFT_CENTER) };
                let f = FontId::proportional(13.5);
                match cell {
                    Cell::T(t) => {
                        let (shown, cut) = fit(ui, t, &f, crect.width() - 6.0);
                        p.text(pos, al, shown, f, c_text());
                        if cut && resp.hovered() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|h| crect.contains(h)) {
                            resp.clone().on_hover_text(t.as_str());
                        }
                    }
                    Cell::C(t, c) => {
                        let (shown, cut) = fit(ui, t, &f, crect.width() - 6.0);
                        p.text(pos, al, shown, f, *c);
                        if cut && resp.hovered() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|h| crect.contains(h)) {
                            resp.clone().on_hover_text(t.as_str());
                        }
                    }
                    Cell::Bar(f, c, t) => {
                        // the bar gives way to the number when the column is narrow
                        let bw = (crect.width() * 0.26).min(48.0);
                        let br = Rect::from_min_size(pos2(crect.left(), crect.center().y - 4.0), vec2(bw, 8.0));
                        p.rect_filled(br, CornerRadius::same(99), c_card2());
                        let fr = Rect::from_min_size(br.min, vec2((bw * f.clamp(0.0, 1.0)).max(3.0), 8.0));
                        p.rect_filled(fr, CornerRadius::same(99), *c);
                        let tf = FontId::proportional(13.0);
                        let (shown, cut) = fit(ui, t, &tf, (crect.right() - br.right() - 12.0).max(20.0));
                        p.text(pos2(br.right() + 8.0, crect.center().y), Align2::LEFT_CENTER, shown, tf, c_text());
                        if cut && resp.hovered() && ui.input(|i| i.pointer.hover_pos()).is_some_and(|h| crect.contains(h)) {
                            resp.clone().on_hover_text(t.as_str());
                        }
                    }
                }
                x += w;
            }
            if crate::drive::on() {
                // rows can be clicked by number ("row 0") or by the text of their first cell ("row firefox")
                crate::drive::reg(&format!("row {ri}"), rect);
                for cell in &row.cells {
                    if let Cell::T(t) | Cell::C(t, _) | Cell::Bar(_, _, t) = cell {
                        crate::drive::reg(&format!("row {t}"), rect);
                    }
                }
            }
            if resp.clicked() && !toggled_here {
                out.clicked = Some(row.id);
            }
        }
    });
    out
}

#[cfg(test)]
mod a11y_tests {
    use super::*;

    /// what a screen reader is given: the accessibility tree egui builds for chips, toggles, a table header and its rows
    #[test]
    fn controls_and_rows_have_names_and_states_for_a_screen_reader() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let cols = [Col { title: "Name", width: 0.0, right: false, help: "" }, Col { title: "PID", width: 60.0, right: true, help: "" }];
        let rows = vec![Row { check: None, id: 1, cells: vec![Cell::T("firefox".into()), Cell::T("4242".into())] }, Row { check: None, id: 2, cells: vec![Cell::T("kitty".into()), Cell::T("77".into())] }];
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                crate::widgets::chips(ui, &["All", "Apps"], 1, egui::Color32::WHITE);
                crate::widgets::toggle(ui, "Group by app", true);
                table(ui, &cols, &rows, Some(2), (0, false), 200.0);
            });
        });
        let update = out.platform_output.accesskit_update.expect("the accessibility tree is produced");
        let named: Vec<(String, bool)> = update.nodes.iter().filter_map(|(_, n)| n.label().map(|l| (l.to_string(), n.toggled() == Some(egui::accesskit::Toggled::True) || n.is_selected() == Some(true)))).collect();
        let has = |s: &str| named.iter().any(|(l, _)| l.contains(s));
        assert!(has("All") && has("Apps"), "chips are named: {named:?}");
        assert!(has("Group by app"), "the toggle is named");
        assert!(has("Sort by Name") && has("Sort by PID"), "sortable headers say what they do: {named:?}");
        assert!(named.iter().any(|(l, sel)| l.contains("kitty") && l.contains("77") && *sel), "the selected row is named by its cells and says it is selected: {named:?}");
        assert!(named.iter().any(|(l, sel)| l == "Apps" && *sel), "the current chip says it is selected");
        assert!(named.iter().any(|(l, sel)| l == "All" && !*sel), "the others say they are not");
    }
}
