//! Cards: shadcn/ui Zinc dark style — #09090b canvas, #27272a 1px borders,
//! dot-indicator badges, minute-accurate 24h bars, and matching "no schedule" card.

use crate::loe::{DaySchedule, Schedules, Window};
use crate::state::House;
use crate::text::Text;
use chrono::NaiveDate;
use tiny_skia::{Color, FillRule, Mask, Paint, PathBuilder, Pixmap, Rect, Transform};

const W: u32 = 1400;
const PAD: f32 = 52.0;

fn paint(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, a);
    p.anti_alias = true;
    p
}

fn rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, p: &Paint) {
    if w > 0.0 && h > 0.0 {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            pm.fill_rect(r, p, Transform::identity(), None);
        }
    }
}

fn round_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, p: &Paint) {
    if let Some(path) = round_rect_path(x, y, w, h, r) {
        pm.fill_path(&path, p, FillRule::Winding, Transform::identity(), None);
    }
}

fn round_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

fn circle(pm: &mut Pixmap, x: f32, y: f32, r: f32, p: &Paint) {
    if let Some(c) = PathBuilder::from_circle(x, y, r) {
        pm.fill_path(&c, p, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn hm(m: u32) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

fn merge_windows(w: &[Window]) -> Vec<Window> {
    let mut merged: Vec<Window> = Vec::new();
    for &(a, b) in w {
        match merged.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    merged
}

fn total_off_str(w: &[Window]) -> String {
    let mins: u32 = merge_windows(w).iter().map(|&(a, b)| b.saturating_sub(a)).sum();
    if mins == 0 {
        return "0 год".into();
    }
    let (h, m) = (mins / 60, mins % 60);
    if m == 0 {
        format!("-{h} год")
    } else if h == 0 {
        format!("-{m} хв")
    } else {
        format!("-{h}г {m:02}хв")
    }
}

fn windows_short(w: &[Window]) -> String {
    let merged = merge_windows(w);
    if merged.is_empty() {
        return "світло є весь день".into();
    }
    merged.iter().map(|&(a, b)| format!("{}–{}", hm(a), hm(b))).collect::<Vec<_>>().join(", ")
}

fn day_label(d: &DaySchedule, today: NaiveDate) -> String {
    match d.date {
        Some(x) if x == today => format!("Сьогодні · {}", x.format("%d.%m")),
        Some(x) if Some(x) == today.succ_opt() => format!("Завтра · {}", x.format("%d.%m")),
        Some(x) => x.format("%d.%m").to_string(),
        None => "Графік".into(),
    }
}

/// Live status badge (shadcn/ui outline-dot style): (label, dot_rgb, border_rgb, bg_rgb, text_rgb).
fn status_pill(
    s: &Schedules,
    group: &str,
    today: NaiveDate,
    now_min: u32,
) -> (String, (u8, u8, u8), (u8, u8, u8), (u8, u8, u8), (u8, u8, u8)) {
    let Some(d) = s.today.as_ref().filter(|d| d.date.map_or(true, |x| x == today)) else {
        return ("Дані застарілі".into(), (161, 161, 170), (39, 39, 42), (24, 24, 27), (161, 161, 170));
    };
    let Some(w) = d.groups.get(group) else {
        return ("Немає в графіку".into(), (161, 161, 170), (39, 39, 42), (24, 24, 27), (161, 161, 170));
    };
    let merged = merge_windows(w);
    if let Some(&(_, b)) = merged.iter().find(|&&(a, b)| a <= now_min && now_min < b) {
        return (format!("Немає світла · до {}", hm(b)), (239, 68, 68), (127, 29, 29), (42, 14, 18), (254, 202, 202));
    }
    if let Some(&(a, _)) = merged.iter().find(|&&(a, _)| a > now_min) {
        return (format!("Світло є · вимкн. о {}", hm(a)), (34, 197, 94), (39, 39, 42), (24, 24, 27), (250, 250, 250));
    }
    ("Світло є весь день".into(), (34, 197, 94), (39, 39, 42), (24, 24, 27), (250, 250, 250))
}

pub struct Renderer {
    pub text: Text,
}

impl Renderer {
    /// One card per (house, group): header + live status pill, then minute-accurate 24h bars.
    pub fn schedule(&self, s: &Schedules, houses: &[House], today: NaiveDate, now_min: u32, now_label: &str) -> Vec<u8> {
        let rows: Vec<(&House, &String)> = houses.iter().flat_map(|h| h.groups.iter().map(move |g| (h, g))).collect();
        let days: Vec<&DaySchedule> = s.days().collect();
        let header_h = 156.0;
        let day_h = 136.0;
        let card_top = 84.0;
        let card_gap = 24.0;
        let empty_h = if rows.is_empty() { 220.0 } else { 0.0 };
        let footer_h = 76.0;
        let blocks_h: f32 = rows.len() as f32 * (card_top + days.len() as f32 * day_h + 18.0 + card_gap);
        let h = (header_h + blocks_h + empty_h + footer_h).max(520.0) as u32;

        let mut pm = Pixmap::new(W, h).expect("pixmap");
        // --background: #09090b
        pm.fill(Color::from_rgba8(9, 9, 11, 255));

        // Header.
        self.text.draw_bold(&mut pm, "Графік відключень", PAD, 74.0, 48.0, (250, 250, 250, 255));
        let sub = match s.as_of() {
            Some(a) => format!("Львівобленерго · станом на {a}"),
            None => "Львівобленерго".into(),
        };
        self.text.draw(&mut pm, &sub, PAD, 114.0, 26.0, (161, 161, 170, 255));

        // Top-right outline badge (--border #27272a, --card #09090b).
        let badge = format!("Оновлено {now_label}");
        let bw = self.text.width(&badge, 22.0) + 28.0;
        let bx = W as f32 - PAD - bw;
        round_rect(&mut pm, bx, 40.0, bw, 38.0, 8.0, &paint(39, 39, 42, 255));
        round_rect(&mut pm, bx + 1.0, 41.0, bw - 2.0, 36.0, 7.0, &paint(24, 24, 27, 255));
        self.text.draw(&mut pm, &badge, bx + 14.0, 66.0, 22.0, (161, 161, 170, 255));

        // --border separator
        rect(&mut pm, PAD, header_h - 14.0, W as f32 - 2.0 * PAD, 1.0, &paint(39, 39, 42, 255));

        let mut y = header_h + 12.0;
        if rows.is_empty() {
            round_rect(&mut pm, PAD, y, W as f32 - 2.0 * PAD, 180.0, 12.0, &paint(39, 39, 42, 255));
            round_rect(&mut pm, PAD + 1.0, y + 1.0, W as f32 - 2.0 * PAD - 2.0, 178.0, 11.0, &paint(15, 15, 18, 255));
            self.text.draw_bold(&mut pm, "Адрес ще немає", PAD + 32.0, y + 74.0, 36.0, (250, 250, 250, 255));
            self.text.draw(&mut pm, "Натисни «Додати адресу» під карткою, щоб бачити свій графік", PAD + 32.0, y + 124.0, 26.0, (161, 161, 170, 255));
            y += empty_h;
        }

        let card_x = PAD;
        let card_w = W as f32 - 2.0 * PAD;
        let inner_pad = 30.0;
        let bar_x = card_x + inner_pad;
        let bar_w = card_w - 2.0 * inner_pad;
        let now_hour = now_min / 60;

        for (house, group) in rows {
            let card_h = card_top + days.len() as f32 * day_h + 18.0;
            // shadcn Card: 1px #27272a border, #121215 surface, 12px radius.
            round_rect(&mut pm, card_x, y, card_w, card_h, 12.0, &paint(39, 39, 42, 255));
            round_rect(&mut pm, card_x + 1.0, y + 1.0, card_w - 2.0, card_h - 2.0, 11.0, &paint(16, 16, 20, 255));

            // Card title.
            let title = if house.groups.len() > 1 {
                format!("{} · група {} (1 з {})", house.name, group, house.groups.len())
            } else if house.name.contains(group.as_str()) {
                house.name.clone()
            } else {
                format!("{} · група {}", house.name, group)
            };
            self.text.draw_bold(&mut pm, &title, bar_x, y + 52.0, 36.0, (250, 250, 250, 255));

            // Right-aligned shadcn Badge with status dot.
            let (pill_txt, dot_c, bd_c, bg_c, fg_c) = status_pill(s, group, today, now_min);
            let pw = self.text.width(&pill_txt, 22.0) + 46.0;
            let px = card_x + card_w - inner_pad - pw;
            let py = y + 22.0;
            round_rect(&mut pm, px, py, pw, 36.0, 99.0, &paint(bd_c.0, bd_c.1, bd_c.2, 255));
            round_rect(&mut pm, px + 1.0, py + 1.0, pw - 2.0, 34.0, 99.0, &paint(bg_c.0, bg_c.1, bg_c.2, 255));
            circle(&mut pm, px + 18.0, py + 18.0, 5.0, &paint(dot_c.0, dot_c.1, dot_c.2, 255));
            self.text.draw(&mut pm, &pill_txt, px + 32.0, py + 25.0, 22.0, (fg_c.0, fg_c.1, fg_c.2, 255));

            let mut dy = y + card_top;
            for d in &days {
                let is_today = d.date.map_or(false, |x| x == today);
                let wins = d.groups.get(group.as_str());
                let label = day_label(d, today);
                self.text.draw_bold(&mut pm, &label, bar_x, dy + 24.0, 25.0, (228, 228, 231, 255));

                // Right-aligned summary: hours off + exact intervals.
                let (summary, sum_col) = match wins {
                    None => ("групи немає в графіку".into(), (161, 161, 170, 255)),
                    Some(w) if w.is_empty() => ("світло є весь день".into(), (74, 222, 128, 255)),
                    Some(w) => (format!("{} · {}", total_off_str(w), windows_short(w)), (248, 113, 113, 255)),
                };
                let max_sum_w = bar_w - self.text.width_bold(&label, 25.0) - 24.0;
                let mut draw_sum = summary;
                if self.text.width(&draw_sum, 23.0) > max_sum_w {
                    while draw_sum.chars().count() > 10 && self.text.width(&format!("{draw_sum}…"), 23.0) > max_sum_w {
                        draw_sum.pop();
                    }
                    draw_sum.push('…');
                }
                let sw = self.text.width(&draw_sum, 23.0);
                self.text.draw(&mut pm, &draw_sum, bar_x + bar_w - sw, dy + 24.0, 23.0, sum_col);

                // Minute-accurate 24h timeline bar (8px radius, #27272a subtle frame).
                let by = dy + 40.0;
                let bh = 42.0;
                if let Some(mask_path) = round_rect_path(bar_x, by, bar_w, bh, 8.0) {
                    let mut mask = Mask::new(W, h).expect("mask");
                    mask.fill_path(&mask_path, FillRule::Winding, true, Transform::identity());

                    match wins {
                        None => {
                            pm.fill_rect(Rect::from_xywh(bar_x, by, bar_w, bh).unwrap(), &paint(39, 39, 42, 255), Transform::identity(), Some(&mask));
                        }
                        Some(w) => {
                            // Base: power ON (emerald-500).
                            pm.fill_rect(Rect::from_xywh(bar_x, by, bar_w, bh).unwrap(), &paint(34, 197, 94, 215), Transform::identity(), Some(&mask));
                            // Outage segments: red-500.
                            for &(a, b) in w {
                                let x0 = bar_x + (a.min(1440) as f32 / 1440.0) * bar_w;
                                let x1 = bar_x + (b.min(1440) as f32 / 1440.0) * bar_w;
                                if x1 > x0 {
                                    pm.fill_rect(
                                        Rect::from_xywh(x0, by, x1 - x0, bh).unwrap(),
                                        &paint(239, 68, 68, 240),
                                        Transform::identity(),
                                        Some(&mask),
                                    );
                                }
                            }
                            // Dim elapsed time on today's bar.
                            if is_today && now_min > 0 {
                                let nw = ((now_min.min(1440) as f32) / 1440.0) * bar_w;
                                pm.fill_rect(
                                    Rect::from_xywh(bar_x, by, nw, bh).unwrap(),
                                    &paint(9, 9, 11, 135),
                                    Transform::identity(),
                                    Some(&mask),
                                );
                            }
                        }
                    }

                    // Hour grid lines inside the bar.
                    for hour in 1..24u32 {
                        let hx = bar_x + (hour as f32 / 24.0) * bar_w;
                        let alpha = if hour % 6 == 0 { 110 } else { 45 };
                        pm.fill_rect(
                            Rect::from_xywh(hx - 0.5, by, 1.0, bh).unwrap(),
                            &paint(9, 9, 11, alpha),
                            Transform::identity(),
                            Some(&mask),
                        );
                    }
                }

                // "Now" vertical cursor on today's row.
                if is_today {
                    let nx = bar_x + (now_min.min(1440) as f32 / 1440.0) * bar_w;
                    round_rect(&mut pm, nx - 1.5, by - 4.0, 3.0, bh + 8.0, 1.5, &paint(250, 250, 250, 255));
                    circle(&mut pm, nx, by - 6.0, 4.0, &paint(250, 250, 250, 255));
                }

                // Hour labels 00..23 underneath.
                let cell = bar_w / 24.0;
                for hour in 0..24u32 {
                    let t = format!("{hour:02}");
                    let is_cur = is_today && hour == now_hour;
                    if is_cur {
                        let tw = self.text.width_bold(&t, 20.0);
                        let lx = bar_x + cell * hour as f32 + (cell - tw) / 2.0;
                        self.text.draw_bold(&mut pm, &t, lx, by + bh + 26.0, 20.0, (250, 250, 250, 255));
                    } else {
                        let tw = self.text.width(&t, 20.0);
                        let lx = bar_x + cell * hour as f32 + (cell - tw) / 2.0;
                        self.text.draw(&mut pm, &t, lx, by + bh + 26.0, 20.0, (161, 161, 170, 255));
                    }
                }

                dy += day_h;
            }
            y += card_h + card_gap;
        }

        // Footer legend + source.
        let fy = h as f32 - 30.0;
        round_rect(&mut pm, PAD, fy - 15.0, 16.0, 16.0, 4.0, &paint(34, 197, 94, 215));
        self.text.draw(&mut pm, "Світло є", PAD + 24.0, fy, 22.0, (161, 161, 170, 255));
        round_rect(&mut pm, PAD + 140.0, fy - 15.0, 16.0, 16.0, 4.0, &paint(239, 68, 68, 240));
        self.text.draw(&mut pm, "Відключення", PAD + 164.0, fy, 22.0, (161, 161, 170, 255));

        let src = "poweron.loe.lviv.ua";
        let sw = self.text.width(src, 22.0);
        self.text.draw(&mut pm, src, W as f32 - PAD - sw, fy, 22.0, (113, 113, 122, 255));

        pm.encode_png().expect("png")
    }

    /// Clean "no schedule" card in shadcn/ui Zinc dark style.
    pub fn no_schedule(&self, now_label: &str) -> Vec<u8> {
        let (w, h) = (1200u32, 680u32);
        let mut pm = Pixmap::new(w, h).expect("pixmap");
        pm.fill(Color::from_rgba8(9, 9, 11, 255));

        // shadcn Card: 1px #27272a border, #101014 surface, 16px radius.
        round_rect(&mut pm, 48.0, 48.0, w as f32 - 96.0, h as f32 - 96.0, 16.0, &paint(39, 39, 42, 255));
        round_rect(&mut pm, 49.0, 49.0, w as f32 - 98.0, h as f32 - 98.0, 15.0, &paint(16, 16, 20, 255));

        // Icon badge: subtle zinc circle with 1px #27272a border and emerald bolt.
        let cx = w as f32 / 2.0;
        let cy = 224.0;
        circle(&mut pm, cx, cy, 56.0, &paint(39, 39, 42, 255));
        circle(&mut pm, cx, cy, 55.0, &paint(24, 24, 27, 255));

        let mut pb = PathBuilder::new();
        pb.move_to(cx + 6.0, cy - 26.0);
        pb.line_to(cx - 15.0, cy + 4.0);
        pb.line_to(cx + 2.0, cy + 4.0);
        pb.line_to(cx - 6.0, cy + 26.0);
        pb.line_to(cx + 15.0, cy - 4.0);
        pb.line_to(cx - 2.0, cy - 4.0);
        pb.close();
        if let Some(bolt) = pb.finish() {
            pm.fill_path(&bolt, &paint(34, 197, 94, 255), FillRule::Winding, Transform::identity(), None);
        }

        let title = "Графіків відключень немає";
        let tw = self.text.width_bold(title, 50.0);
        self.text.draw_bold(&mut pm, title, cx - tw / 2.0, 366.0, 50.0, (250, 250, 250, 255));

        let sub = "Світло має бути весь день";
        let sw = self.text.width(sub, 30.0);
        self.text.draw(&mut pm, sub, cx - sw / 2.0, 418.0, 30.0, (161, 161, 170, 255));

        // Bottom outline badge for timestamp.
        let foot = format!("Перевірено {now_label} · poweron.loe.lviv.ua");
        let fw = self.text.width(&foot, 22.0);
        let bw = fw + 32.0;
        round_rect(&mut pm, cx - bw / 2.0, 520.0, bw, 40.0, 8.0, &paint(39, 39, 42, 255));
        round_rect(&mut pm, cx - bw / 2.0 + 1.0, 521.0, bw - 2.0, 38.0, 7.0, &paint(24, 24, 27, 255));
        self.text.draw(&mut pm, &foot, cx - fw / 2.0, 547.0, 22.0, (161, 161, 170, 255));

        pm.encode_png().expect("png")
    }
}
