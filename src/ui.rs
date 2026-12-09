//! The menu lives in the card itself (message 1): its caption + inline buttons change per step, the
//! picture stays. Text the user types (filter, street + house, custom name) is deleted right away,
//! so the chat keeps exactly two messages: the card and the latest info message.
//!
//! Add flow:
//! - Quick shortcut: "🏙 Львів" -> straight to street + house
//! - Or: громада (buttons or typed filter) -> населений пункт (buttons or typed filter) ->
//!   "вулиця будинок" (typed) -> [street / building / group buttons when ambiguous] -> name.

use crate::loe::{self, Named};
use crate::state::House;
use crate::tg::{self, btn, inline};
use crate::{caption, App};
use serde_json::Value;

const PAGE: usize = 15;
const NAMES: [&str; 4] = ["🏠 Дім", "🏢 Робота", "👵 Батьки", "🌲 Дача"];

#[derive(Clone, Debug, Default)]
pub enum Menu {
    #[default]
    Main,
    Houses,
    Rename { idx: usize },
    Otg { page: usize, filter: Option<String> },
    City { otg: Named, page: usize, filter: Option<String> },
    Address { city: Named },
    Street { city: Named, building: String, options: Vec<Named> },
    Building { city: Named, street: Named, similar: Vec<String> },
    Groups,
    PickGroup { label: String, groups: Vec<String> },
    Name { label: String, groups: Vec<String> },
    OwnName { label: String, groups: Vec<String> },
}

#[derive(Clone, Debug, Default)]
pub struct Ui {
    pub menu: Menu,
    /// One-line hint / error shown above the step (plain text, escaped in `face`).
    pub note: Option<String>,
}

type Rows = Vec<Vec<(String, String)>>;

fn back(label: &str, data: &str) -> Vec<(String, String)> {
    vec![btn(label, data)]
}

/// Paged grid of names, `prefix:<id>` callbacks, plus prev/next.
fn paged(items: &[Named], page: usize, prefix: &str, cols: usize) -> Rows {
    let pages = items.len().div_ceil(PAGE).max(1);
    let page = page.min(pages - 1);
    let start = page * PAGE;
    let slice = &items[start..(start + PAGE).min(items.len())];
    let mut rows: Rows = slice
        .chunks(cols)
        .map(|ch| ch.iter().map(|n| btn(n.name.clone(), format!("{prefix}:{}", n.id))).collect())
        .collect();
    if pages > 1 {
        let mut nav = vec![];
        if page > 0 {
            nav.push(btn("◀️", format!("{prefix}p:{}", page - 1)));
        }
        nav.push(btn(format!("{}/{}", page + 1, pages), "noop"));
        if page + 1 < pages {
            nav.push(btn("▶️", format!("{prefix}p:{}", page + 1)));
        }
        rows.push(nav);
    }
    rows
}

fn filter_items(items: Vec<Named>, filter: Option<&str>) -> Vec<Named> {
    match filter {
        Some(q) if !q.trim().is_empty() => loe::search(&items, q, 60).into_iter().cloned().collect(),
        _ => items,
    }
}

impl App {
    pub async fn show_note(&self, chat: i64, note: &str) {
        let menu = self.menu(chat).await;
        self.set_ui(chat, menu, Some(note.to_string())).await;
        self.redraw_caption(chat).await;
        if let Some(u) = self.ui.lock().await.get_mut(&chat) {
            u.note = None;
        }
    }

    /// Caption + keyboard of the card for the chat's current menu (HTML).
    pub async fn face(&self, chat: i64) -> (String, Value) {
        let ui = self.ui.lock().await.get(&chat).cloned().unwrap_or_default();
        let houses = self.state.lock().await.chats.get(&chat).map(|c| c.houses.clone()).unwrap_or_default();
        let note = ui.note.map(|n| format!("{}\n\n", tg::esc(&n))).unwrap_or_default();
        let (text, rows): (String, Rows) = match &ui.menu {
            Menu::Main => {
                let s = self.last.lock().await.clone().unwrap_or_default();
                let rows = if houses.is_empty() {
                    vec![vec![btn("➕ Додати адресу", "add"), btn("🔄 Оновити", "refresh")]]
                } else {
                    vec![
                        vec![btn("🔄 Оновити", "refresh"), btn("➕ Додати", "add")],
                        vec![btn(format!("📋 Мої адреси ({})", houses.len()), "list")],
                    ]
                };
                (caption(&s, &houses), rows)
            }
            Menu::Houses => {
                if houses.is_empty() {
                    ("Адрес ще немає.".into(), vec![vec![btn("➕ Додати", "add"), btn("⬅️ Назад", "main")]])
                } else {
                    let lines: Vec<String> = houses
                        .iter()
                        .map(|h| {
                            format!(
                                "• <b>{}</b> — {} (група <code>{}</code>)",
                                tg::esc(&h.name),
                                tg::esc(&h.address),
                                tg::esc(&h.groups.join(", "))
                            )
                        })
                        .collect();
                    let mut rows: Rows = houses
                        .iter()
                        .enumerate()
                        .map(|(i, h)| vec![btn(format!("✏️ {}", h.name), format!("ren:{i}")), btn("🗑 Видалити", format!("del:{i}"))])
                        .collect();
                    rows.push(vec![btn("➕ Додати", "add"), btn("⬅️ Назад", "main")]);
                    (format!("<b>Мої адреси:</b>\n{}\n\n✏️ — перейменувати, 🗑 — видалити.", lines.join("\n")), rows)
                }
            }
            Menu::Rename { idx } => {
                let cur = houses.get(*idx).map(|h| h.name.as_str()).unwrap_or("");
                (
                    format!("✏️ <b>Нова назва для «{}»</b>\nНапиши нову назву (до 40 символів).", tg::esc(cur)),
                    vec![back("⬅️ Назад", "list")],
                )
            }
            Menu::Otg { page, filter } => {
                let all = self.loe.otgs().await.unwrap_or_default();
                let shown = filter_items(all, filter.as_deref());
                let mut rows = vec![vec![btn("🏙 Львів (швидко)", "lviv"), btn("🔢 Знаю групу", "groups")]];
                rows.extend(paged(&shown, *page, "o", 3));
                if filter.is_some() {
                    rows.push(vec![btn("🔄 Скинути пошук", "add"), btn("✖️ Скасувати", "main")]);
                } else {
                    rows.push(back("✖️ Скасувати", "main"));
                }
                let hint = match filter {
                    Some(q) => format!("Пошук: <code>{}</code> ({} збігів)", tg::esc(q), shown.len()),
                    None => "Вибери громаду (ОТГ) або напиши назву для пошуку:".into(),
                };
                (format!("<b>Крок 1/3</b> · {hint}"), rows)
            }
            Menu::City { otg, page, filter } => {
                let all = self.loe.cities(otg).await.unwrap_or_default();
                let shown = filter_items(all, filter.as_deref());
                let mut rows = paged(&shown, *page, "c", 3);
                if filter.is_some() {
                    rows.push(vec![btn("🔄 Скинути пошук", "c_clear"), btn("⬅️ До громад", "add")]);
                } else {
                    rows.push(vec![btn("⬅️ До громад", "add"), btn("✖️ Скасувати", "main")]);
                }
                let hint = match filter {
                    Some(q) => format!("Пошук: <code>{}</code> ({} збігів)", tg::esc(q), shown.len()),
                    None => "Вибери населений пункт або напиши назву для пошуку:".into(),
                };
                (format!("<b>Крок 2/3</b> · {} громада\n{hint}", tg::esc(&otg.name)), rows)
            }
            Menu::Address { city } => (
                format!(
                    "<b>Крок 3/3</b> · {}\nНапиши вулицю і номер будинку одним повідомленням, наприклад:\n<code>Городоцька 171</code>",
                    tg::esc(&city.name)
                ),
                vec![
                    vec![btn("🔢 Знаю групу", "groups"), btn("⬅️ Інше місто", "add")],
                    back("✖️ Скасувати", "main"),
                ],
            ),
            Menu::Street { city, building, options } => {
                let mut rows: Rows = options
                    .chunks(2)
                    .enumerate()
                    .map(|(r, ch)| ch.iter().enumerate().map(|(c, s)| btn(s.name.clone(), format!("s:{}", r * 2 + c))).collect())
                    .collect();
                rows.push(vec![btn("⬅️ Інша вулиця", "back_addr"), btn("✖️ Скасувати", "main")]);
                (
                    format!("<b>{}</b>: яка вулиця? (будинок <code>{}</code>)", tg::esc(&city.name), tg::esc(building)),
                    rows,
                )
            }
            Menu::Building { city, street, similar } => {
                let mut rows: Rows = similar
                    .chunks(4)
                    .enumerate()
                    .map(|(r, ch)| ch.iter().enumerate().map(|(c, n)| btn(n.clone(), format!("b:{}", r * 4 + c))).collect())
                    .collect();
                rows.push(vec![btn("🔢 Вибрати групу", "groups"), btn("⬅️ Інша вулиця", "back_addr")]);
                rows.push(back("✖️ Скасувати", "main"));
                (
                    format!(
                        "<b>{}, {}</b>: такого номера немає.\nМоже, один з цих? Або напиши ще раз «вулиця номер».",
                        tg::esc(&city.name),
                        tg::esc(&street.name)
                    ),
                    rows,
                )
            }
            Menu::Groups => {
                let groups: Vec<String> = (1..=6).flat_map(|q| [format!("{q}.1"), format!("{q}.2")]).collect();
                let mut rows: Rows = groups.chunks(4).map(|ch| ch.iter().map(|g| btn(g.clone(), format!("g:{g}"))).collect()).collect();
                rows.push(vec![btn("⬅️ Назад", "add"), btn("✖️ Скасувати", "main")]);
                ("<b>Вибери групу (чергу) ГПВ:</b>".into(), rows)
            }
            Menu::PickGroup { label, groups } => {
                let mut rows: Rows = vec![groups.iter().map(|g| btn(format!("Група {g}"), format!("pg:{g}"))).collect()];
                rows.push(vec![btn("Всі групи", "pg:all")]);
                rows.push(back("✖️ Скасувати", "main"));
                (
                    format!(
                        "<b>{}</b>\nУ будинку кілька груп (<code>{}</code>). Яка твоя?\nЯкщо не знаєш — натисни «Всі групи».",
                        tg::esc(label),
                        tg::esc(&groups.join(", "))
                    ),
                    rows,
                )
            }
            Menu::Name { label, groups } => (
                format!("<b>{}</b> — група <code>{}</code>\nЯк назвати?", tg::esc(label), tg::esc(&groups.join(", "))),
                vec![
                    NAMES.iter().take(2).enumerate().map(|(i, n)| btn(*n, format!("n:{i}"))).collect(),
                    NAMES.iter().skip(2).enumerate().map(|(i, n)| btn(*n, format!("n:{}", i + 2))).collect(),
                    vec![btn("📍 Як адреса", "n:addr"), btn("✏️ Своя назва", "n:own")],
                    back("✖️ Скасувати", "main"),
                ],
            ),
            Menu::OwnName { label, .. } => (
                format!("<b>{}</b>\nНапиши назву (до 40 символів).", tg::esc(label)),
                vec![back("✖️ Скасувати", "main")],
            ),
        };
        (format!("{note}{text}"), inline(rows))
    }

    async fn set_ui(&self, chat: i64, menu: Menu, note: Option<String>) {
        self.ui.lock().await.insert(chat, Ui { menu, note });
    }

    async fn menu(&self, chat: i64) -> Menu {
        self.ui.lock().await.get(&chat).map(|u| u.menu.clone()).unwrap_or_default()
    }

    /// Switch menu and redraw only caption + buttons.
    async fn go(&self, chat: i64, menu: Menu, note: Option<String>) {
        self.set_ui(chat, menu, note).await;
        self.redraw_caption(chat).await;
    }

    async fn finish(&self, chat: i64, name: String, label: String, groups: Vec<String>) {
        let duplicate = {
            let mut st = self.state.lock().await;
            let c = st.chats.entry(chat).or_default();
            let exists = c.houses.iter().any(|h| h.address == label && h.groups == groups);
            if !exists {
                c.houses.push(House { name: name.clone(), address: label, groups });
                st.save().await;
            }
            exists
        };
        let note = if duplicate {
            format!("ℹ️ Адреса вже відстежується")
        } else {
            format!("✅ Слідкую за «{name}»")
        };
        self.set_ui(chat, Menu::Main, Some(note)).await;
        self.sync_chat(chat, true).await;
        // The note is a one-shot: the next redraw shows the plain main screen.
        if let Some(u) = self.ui.lock().await.get_mut(&chat) {
            u.note = None;
        }
    }

    /// Typed text: filter in Otg/City, address in Address/Building, name in OwnName/Rename.
    pub async fn on_input(&self, chat: i64, text: &str) {
        let q = text.trim();
        if q.is_empty() {
            return;
        }
        match self.menu(chat).await {
            Menu::Otg { .. } => {
                self.go(chat, Menu::Otg { page: 0, filter: Some(q.to_string()) }, None).await;
            }
            Menu::City { otg, .. } => {
                self.go(chat, Menu::City { otg, page: 0, filter: Some(q.to_string()) }, None).await;
            }
            Menu::Address { city } | Menu::Building { city, .. } => self.on_address(chat, city, q).await,
            Menu::OwnName { label, groups } => {
                let name: String = q.chars().take(40).collect();
                self.finish(chat, name, label, groups).await;
            }
            Menu::Rename { idx } => {
                let name: String = q.chars().take(40).collect();
                let old = {
                    let mut st = self.state.lock().await;
                    let c = st.chats.entry(chat).or_default();
                    let old = c.houses.get_mut(idx).map(|h| std::mem::replace(&mut h.name, name.clone()));
                    if old.is_some() {
                        st.save().await;
                    }
                    old
                };
                let note = old.map(|o| format!("✏️ «{o}» → «{name}»"));
                self.set_ui(chat, Menu::Houses, note).await;
                self.sync_chat(chat, true).await;
                if let Some(u) = self.ui.lock().await.get_mut(&chat) {
                    u.note = None;
                }
            }
            _ => {}
        }
    }

    async fn on_address(&self, chat: i64, city: Named, text: &str) {
        let Some((street_q, building)) = loe::split_address(text) else {
            let note = "Не бачу номера будинку. Напиши, наприклад: Городоцька 171".to_string();
            return self.go(chat, Menu::Address { city }, Some(note)).await;
        };
        let streets = match self.loe.streets(city.id).await {
            Ok(s) => s,
            Err(e) => return self.go(chat, Menu::Address { city }, Some(format!("⚠️ {e}"))).await,
        };
        let hits: Vec<Named> = loe::search(&streets, &street_q, 10).into_iter().cloned().collect();
        let exact = hits.first().filter(|s| s.name.to_lowercase() == street_q.to_lowercase()).cloned();
        match (exact, hits.len()) {
            (_, 0) => self.go(chat, Menu::Address { city }, Some(format!("Вулицю «{street_q}» не знайдено."))).await,
            (Some(street), _) => self.on_street(chat, city, street, &building).await,
            (None, 1) => self.on_street(chat, city, hits[0].clone(), &building).await,
            (None, _) => self.go(chat, Menu::Street { city, building, options: hits }, None).await,
        }
    }

    async fn on_street(&self, chat: i64, city: Named, street: Named, building: &str) {
        let idx = match self.loe.houses(city.id, street.id).await {
            Ok(i) => i,
            Err(e) => return self.go(chat, Menu::Address { city }, Some(format!("⚠️ {e}"))).await,
        };
        match idx.get(building) {
            Some((bname, groups)) => {
                let label = format!("{}, {} {}", city.name, street.name, bname);
                if groups.len() == 1 {
                    self.go(chat, Menu::Name { label, groups: groups.clone() }, None).await;
                } else {
                    self.go(chat, Menu::PickGroup { label, groups: groups.clone() }, None).await;
                }
            }
            None => {
                let similar = idx.similar(building, 12);
                if similar.is_empty() {
                    let note = format!("На вул. {} будинку «{building}» немає в графіку. Перевір номер.", street.name);
                    self.go(chat, Menu::Address { city }, Some(note)).await;
                } else {
                    self.go(chat, Menu::Building { city, street, similar }, None).await;
                }
            }
        }
    }

    /// Button presses on the card.
    pub async fn on_button(&self, chat: i64, data: &str) {
        let (kind, val) = data.split_once(':').unwrap_or((data, ""));
        let i: usize = val.parse().unwrap_or(usize::MAX);
        let id_val: i64 = val.parse().unwrap_or(-1);
        let menu = self.menu(chat).await;
        match (kind, menu) {
            ("noop", _) => {}
            ("main", _) => self.go(chat, Menu::Main, None).await,
            ("refresh", _) => {
                if let Err(e) = self.fetch().await {
                    self.show_note(chat, &format!("⚠️ Не вдалось оновити: {e}")).await;
                } else {
                    self.sync_chat(chat, true).await;
                }
            }
            ("list", _) => self.go(chat, Menu::Houses, None).await,
            ("add", _) => self.go(chat, Menu::Otg { page: 0, filter: None }, None).await,
            ("groups", _) => self.go(chat, Menu::Groups, None).await,
            ("lviv", _) => {
                let otgs = self.loe.otgs().await.unwrap_or_default();
                if let Some(otg) = otgs.iter().find(|o| o.name == "Львівська") {
                    let cities = self.loe.cities(otg).await.unwrap_or_default();
                    if let Some(city) = cities.into_iter().find(|c| c.name == "Львів") {
                        return self.go(chat, Menu::Address { city }, None).await;
                    }
                }
                self.go(chat, Menu::Otg { page: 0, filter: None }, Some("⚠️ Не вдалось завантажити Львів, вибери зі списку.".into())).await;
            }
            ("back_addr", Menu::Street { city, .. }) | ("back_addr", Menu::Building { city, .. }) => {
                self.go(chat, Menu::Address { city }, None).await;
            }
            ("ren", _) => self.go(chat, Menu::Rename { idx: i }, None).await,
            ("del", _) => {
                let removed = {
                    let mut st = self.state.lock().await;
                    let c = st.chats.entry(chat).or_default();
                    let r = (i < c.houses.len()).then(|| c.houses.remove(i));
                    st.save().await;
                    r
                };
                self.set_ui(chat, Menu::Houses, removed.map(|h| format!("Більше не слідкую за «{}»", h.name))).await;
                self.sync_chat(chat, true).await;
            }
            ("op", Menu::Otg { filter, .. }) => self.go(chat, Menu::Otg { page: i, filter }, None).await,
            ("op", _) => self.go(chat, Menu::Otg { page: i, filter: None }, None).await,
            ("o", _) => {
                let otgs = self.loe.otgs().await.unwrap_or_default();
                match otgs.into_iter().find(|o| o.id == id_val) {
                    Some(otg) => self.go(chat, Menu::City { otg, page: 0, filter: None }, None).await,
                    None => self.go(chat, Menu::Otg { page: 0, filter: None }, None).await,
                }
            }
            ("c_clear", Menu::City { otg, .. }) => self.go(chat, Menu::City { otg, page: 0, filter: None }, None).await,
            ("cp", Menu::City { otg, filter, .. }) => self.go(chat, Menu::City { otg, page: i, filter }, None).await,
            ("c", Menu::City { otg, .. }) => {
                let cities = self.loe.cities(&otg).await.unwrap_or_default();
                match cities.into_iter().find(|c| c.id == id_val) {
                    Some(city) => self.go(chat, Menu::Address { city }, None).await,
                    None => self.go(chat, Menu::City { otg, page: 0, filter: None }, None).await,
                }
            }
            ("s", Menu::Street { city, building, options }) => match options.get(i) {
                Some(street) => self.on_street(chat, city, street.clone(), &building).await,
                None => self.go(chat, Menu::Address { city }, None).await,
            },
            ("b", Menu::Building { city, street, similar }) => match similar.get(i) {
                Some(b) => self.on_street(chat, city, street, &b.clone()).await,
                None => self.go(chat, Menu::Address { city }, None).await,
            },
            ("g", _) if loe::valid_group(val) => {
                self.go(chat, Menu::Name { label: format!("Група {val}"), groups: vec![val.to_string()] }, None).await
            }
            ("pg", Menu::PickGroup { label, groups }) => {
                let chosen = if val == "all" { groups } else { vec![val.to_string()] };
                self.go(chat, Menu::Name { label, groups: chosen }, None).await;
            }
            ("n", Menu::Name { label, groups }) => match val {
                "own" => self.go(chat, Menu::OwnName { label, groups }, None).await,
                "addr" => {
                    let name = label.split_once(", ").map(|(_, r)| r.to_string()).unwrap_or_else(|| label.clone());
                    self.finish(chat, name, label, groups).await;
                }
                _ => {
                    let name = NAMES.get(i).and_then(|n| n.split_once(' ')).map(|(_, t)| t.to_string()).unwrap_or_else(|| "Дім".into());
                    self.finish(chat, name, label, groups).await;
                }
            },
            // A button from a step the user already left: just show the current screen again.
            _ => self.redraw_caption(chat).await,
        }
    }
}
