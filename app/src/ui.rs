use crate::{encoder, Control, Settings};
use crate::engine::{key_name, CLIP_TIMES, KEYS, MODS};
use eframe::egui::{self, Color32, RichText};
use std::sync::Arc;
use std::{path::PathBuf, time::Duration};

const BACK: Color32 = Color32::from_rgb(0, 0, 0);
const CARD: Color32 = Color32::from_rgb(10, 10, 11);

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t.clamp(0.0, 1.0)) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

// Glegol's logo, stored as raw pixels so no image decoder is needed.
fn mark(ctx: &egui::Context) -> egui::TextureHandle {
    let id = egui::Id::new("mark");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) { return t; }
    let image = egui::ColorImage::from_rgba_unmultiplied([128, 128], include_bytes!("../assets/mark.rgba"));
    let t = ctx.load_texture("mark", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

fn brand(ui: &mut egui::Ui) {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::hover());
    let grow = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.25);
    let logo = mark(ui.ctx());
    let spot = egui::Rect::from_center_size(rect.left_center() + egui::vec2(18.0, 0.0), egui::Vec2::splat(36.0 + 3.0 * grow));
    egui::Image::new(&logo).paint_at(ui, spot);
    let p = ui.painter();
    let x = rect.left() + 46.0;
    p.text(egui::pos2(x, rect.center().y - 8.0), egui::Align2::LEFT_CENTER, "Monday.Clip", semi(16.0), Color32::WHITE);
    p.text(egui::pos2(x, rect.center().y + 11.0), egui::Align2::LEFT_CENTER, "by Glegol",
        egui::FontId::proportional(11.5), Color32::from_gray(105));
}

fn icon() -> egui::IconData {
    egui::IconData { rgba: include_bytes!("../assets/window.rgba").to_vec(), width: 64, height: 64 }
}


pub const DIM: Color32 = Color32::from_rgb(138, 138, 142);
const LINE: Color32 = Color32::from_rgb(28, 28, 30);
const SURFACE: Color32 = Color32::from_rgb(18, 18, 19);
const RED: Color32 = Color32::from_rgb(255, 68, 82);

pub fn semi(size: f32) -> egui::FontId { egui::FontId::new(size, egui::FontFamily::Name("semi".into())) }

// Windows' own Segoe UI reads far better than the toolkit's default font.
fn fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let fallback = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.insert(egui::FontFamily::Name("semi".into()), fallback);
    for (name, file, family) in [("ui", "segoeui.ttf", egui::FontFamily::Proportional),
        ("uisemi", "seguisb.ttf", egui::FontFamily::Name("semi".into()))] {
        if let Ok(data) = std::fs::read(format!("{root}\\Fonts\\{file}")) {
            fonts.font_data.insert(name.into(), egui::FontData::from_owned(data));
            if let Some(list) = fonts.families.get_mut(&family) { list.insert(0, name.into()); }
        }
    }
    ctx.set_fonts(fonts);
}

// a straight 1 px rule, filled so it stays sharp
fn rule(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, LINE);
}

// label on the left in a fixed column, controls aligned on one edge
fn row(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(egui::vec2(140.0, 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(140.0);
            ui.label(RichText::new(name).size(14.0).color(DIM));
        });
        ui.horizontal_wrapped(|ui| { ui.spacing_mut().item_spacing.x = 4.0; add(ui); });
    });
}

// a choice: solid white when picked
pub fn chip(ui: &mut egui::Ui, on: bool, text: &str) -> egui::Response {
    let font = egui::FontId::proportional(13.5);
    let size = ui.painter().layout_no_wrap(text.into(), font.clone(), Color32::WHITE).size() + egui::vec2(24.0, 11.0);
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    let t = ui.ctx().animate_bool_with_time(r.id, on, 0.18);
    let h = ui.ctx().animate_bool_with_time(r.id.with("h"), r.hovered(), 0.12);
    let fill = mix(mix(SURFACE, Color32::from_gray(36), h), Color32::from_gray(240), t);
    ui.painter().rect_filled(rect, 6.0, fill);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font,
        mix(Color32::from_gray(205), Color32::BLACK, t));
    r
}

fn nav(ui: &mut egui::Ui, on: bool, text: &str, top: &mut f32) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 36.0), egui::Sense::click());
    if on { *top = rect.top(); }
    let t = ui.ctx().animate_bool_with_time(r.id, on || r.hovered(), 0.15);
    ui.painter().text(rect.left_center() + egui::vec2(14.0 + 3.0 * t, 0.0), egui::Align2::LEFT_CENTER, text,
        if on { semi(14.0) } else { egui::FontId::proportional(14.0) }, mix(DIM, Color32::WHITE, t));
    r.clicked()
}

pub fn clock(secs: u64) -> String { format!("{}:{:02}", secs / 60, secs % 60) }

pub fn title(ui: &mut egui::Ui, name: &str, sub: String) {
    ui.label(RichText::new(name).font(semi(22.0)).color(Color32::WHITE));
    if !sub.is_empty() { ui.label(RichText::new(sub).size(13.0).color(DIM)); }
    ui.add_space(14.0);
}

fn theme(ctx: &egui::Context) {
    fonts(ctx);
    let mut style = (*ctx.style()).clone();
    let v = &mut style.visuals;
    *v = egui::Visuals::dark();
    v.panel_fill = BACK;
    v.window_fill = CARD;
    v.extreme_bg_color = BACK;
    v.selection.bg_fill = Color32::from_rgb(46, 46, 52);
    v.selection.stroke.color = Color32::WHITE;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.rounding = 6.0.into();
    }
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
        w.bg_stroke = egui::Stroke::NONE;
    }
    v.window_stroke = egui::Stroke::NONE;
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(20, 20, 23);
    v.widgets.inactive.bg_fill = Color32::from_rgb(34, 34, 38);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(36, 36, 41);
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 5.0);
    style.spacing.item_spacing = egui::vec2(10.0, 10.0);
    ctx.set_style(style);
}

struct App { edit: Settings, control: Control, encoders: Vec<String>,
    settings_tab: bool, delete: Option<PathBuf>, newer: Arc<std::sync::Mutex<Option<String>>>, downloading: bool, filter: Option<String>, tab: usize, trimming: Option<crate::editor::Editor>, first_run: bool, auto: bool, renaming: Option<(PathBuf, String)>, clipped_at: Option<std::time::Instant>, listed_status: std::time::Instant, switched: std::time::Instant, check_state: Arc<std::sync::atomic::AtomicU8>, apps: Vec<String>, mics: Vec<(String, String)>, thumbs: Option<crate::thumbs::Thumbs>,
    files: Vec<(PathBuf, u64, u64)>, listed: std::time::Instant }

impl App {
    // the recorder runs in the tray process; tell it to reload
    fn restart(&mut self) {
        self.edit.save();
        self.control.settings = self.edit.clone();
        crate::daemon::send(crate::daemon::RELOAD);
    }

    fn clips(&mut self, ui: &mut egui::Ui) {
        let folder = self.control.settings.folder.clone();
        // read the folder once a second, not on every animation frame
        if self.listed.elapsed() >= Duration::from_secs(1) {
            self.listed = std::time::Instant::now();
            self.files = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "mp4"))
                .filter_map(|p| {
                    let m = std::fs::metadata(&p).ok()?;
                    let age = m.modified().ok()?.elapsed().map(|d| d.as_secs()).unwrap_or(0);
                    Some((p, m.len(), age))
                }).collect();
            self.files.sort_by_key(|f| f.2);
        }
        ui.horizontal(|ui| {
            ui.vertical(|ui| title(ui, "My clips", format!("{} clips, {:.1} GB", self.files.len(),
                self.files.iter().map(|f| f.1).sum::<u64>() as f64 / 1e9)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if chip(ui, false, "Open folder").clicked() {
                    let _ = std::fs::create_dir_all(&folder);
                    let _ = std::process::Command::new("explorer").arg(&folder).spawn();
                }
            });
        });
        if self.files.is_empty() {
            ui.add_space(70.0);
            ui.vertical_centered(|ui| {
                let logo = mark(ui.ctx());
                ui.add(egui::Image::new(&logo).fit_to_exact_size(egui::Vec2::splat(96.0)).tint(Color32::from_white_alpha(60)));
                ui.add_space(12.0);
                ui.label(RichText::new("Your best moments land here").font(semi(18.0)).color(Color32::WHITE));
                ui.label(RichText::new(format!("Press {} while playing", key_name(self.control.settings.key))).color(DIM));
            });
            return;
        }
        // one filter per game, taken from the clip names
        let game = |p: &PathBuf| p.file_stem().unwrap_or_default().to_string_lossy().split_once(" - ").map_or("Other".to_string(), |x| x.0.to_string());
        let mut games: Vec<String> = self.files.iter().map(|f| game(&f.0)).collect();
        games.sort();
        games.dedup();
        if self.filter.as_ref().is_some_and(|f| !games.contains(f)) { self.filter = None; }
        if games.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if chip(ui, self.filter.is_none(), "All").clicked() { self.filter = None; }
                for g in &games {
                    if chip(ui, self.filter.as_ref() == Some(g), g).clicked() { self.filter = Some(g.clone()); }
                }
            });
        }
        let files: Vec<(PathBuf, u64, u64)> = self.files.iter()
            .filter(|f| self.filter.as_ref().is_none_or(|g| *g == game(&f.0))).cloned().collect();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let gap = 18.0;
            let room = ui.available_width() - 14.0;
            let columns = (((room + gap) / (250.0 + gap)) as usize).max(1);
            let width = ((room - gap * (columns - 1) as f32) / columns as f32).min(380.0);
            ui.add_space(8.0);
            let Some(latest) = files.first() else { return };
            self.hero(ui, room, &latest.0, latest.1, latest.2);
            let mut shown = 0;
            for (name, from, to) in [("Today", 0, 86_400), ("This week", 86_400, 604_800), ("Earlier", 604_800, u64::MAX)] {
                let group: Vec<_> = files.iter().filter(|f| f.2 >= from && f.2 < to).collect();
                if group.is_empty() { continue; }
                ui.add_space(18.0);
                ui.label(RichText::new(name).font(semi(15.0)).color(Color32::WHITE));
                ui.add_space(6.0);
                for row in group.chunks(columns) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        ui.add_space(0.0);
                        for (path, size, age) in row.iter().map(|f| (&f.0, f.1, f.2)) {
                            // cards arrive one after another
                            let t = ((self.switched.elapsed().as_secs_f32() - 0.04 * shown.min(10) as f32) / 0.3).clamp(0.0, 1.0);
                            shown += 1;
                            if t < 1.0 { ui.ctx().request_repaint(); }
                            ui.scope(|ui| { ui.set_opacity(t); self.clip_card(ui, width, path, size, age); });
                        }
                    });
                    ui.add_space(6.0);
                }
            }
        });
    }

    // the newest clip, large, with its actions on the picture
    fn hero(&mut self, ui: &mut egui::Ui, width: f32, path: &PathBuf, size: u64, age: u64) {
        let tall = (width * 0.40).clamp(180.0, 300.0);
        let (rect, card) = ui.allocate_exact_size(egui::vec2(width, tall), egui::Sense::click());
        let zoom = ui.ctx().animate_bool_with_time(card.id, ui.rect_contains_pointer(rect), 0.35);
        ui.painter().rect_filled(rect, 14.0, SURFACE);
        let picture = self.thumbs.as_mut().and_then(|t| t.get_big(ui.ctx(), (path.clone(), size))
            .or_else(|| t.get(ui.ctx(), (path.clone(), size))));
        if let Some(t) = &picture {
            // fill the banner, cropping top and bottom, and drift closer on hover
            let part = (16.0 / 9.0) / (width / tall).max(16.0 / 9.0);
            let uv = egui::Rect::from_center_size(egui::pos2(0.5, 0.5), egui::vec2(1.0, part) * (1.0 - 0.04 * zoom));
            egui::Image::new(t).uv(uv).rounding(14.0).paint_at(ui, rect);
        }
        // shade the left side so the text reads on any picture
        let mut shade = egui::Mesh::default();
        for (x, alpha) in [(rect.left(), 235), (rect.left() + width * 0.45, 150), (rect.left() + width * 0.8, 0)] {
            shade.colored_vertex(egui::pos2(x, rect.top()), Color32::from_black_alpha(alpha));
            shade.colored_vertex(egui::pos2(x, rect.bottom()), Color32::from_black_alpha(alpha));
        }
        for i in [0u32, 2] { shade.add_triangle(i, i + 1, i + 2); shade.add_triangle(i + 1, i + 3, i + 2); }
        ui.painter().add(shade);
        let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let left = rect.left() + 24.0;
        let p = ui.painter().with_clip_rect(rect.shrink(8.0));
        p.text(egui::pos2(left, rect.bottom() - 92.0), egui::Align2::LEFT_BOTTOM, &name, semi(26.0), Color32::WHITE);
        let length = self.thumbs.as_ref().and_then(|t| t.secs(path)).map_or(String::new(), |s| format!("{}, ", clock(s)));
        let when = if age < 60 { "just now".to_string() } else if age < 3600 { format!("{} min ago", age / 60) }
            else if age < 86400 { format!("{} h ago", age / 3600) } else { format!("{} days ago", age / 86400) };
        p.text(egui::pos2(left, rect.bottom() - 68.0), egui::Align2::LEFT_BOTTOM,
            format!("Latest clip, {when}. {length}{} MB", size / 1_000_000), egui::FontId::proportional(13.0), Color32::from_gray(190));
        let row = egui::Rect::from_min_size(egui::pos2(left, rect.bottom() - 52.0), egui::vec2(width - 48.0, 30.0));
        let mut used = false;
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(row), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if chip(ui, true, "▶  Play").clicked() { used = true; let _ = std::process::Command::new("explorer").arg(path).spawn(); }
                if chip(ui, false, "Trim").clicked() {
                    used = true;
                    match crate::editor::Editor::open(ui.ctx(), path.clone(), picture.clone()) {
                        Ok(editor) => self.trimming = Some(editor),
                        Err(_) => crate::toast::show("Could not read this clip"),
                    }
                }
                if chip(ui, false, "Copy").clicked() {
                    used = true;
                    crate::toast::show(if crate::share::copy_file(path).is_ok() { "Clip copied" } else { "Copy failed" });
                }
                if chip(ui, false, "Discord").clicked() { used = true; crate::share::for_discord(path.clone()); }
            });
        });
        if card.clicked() && !used { let _ = std::process::Command::new("explorer").arg(path).spawn(); }
    }

    fn clip_card(&mut self, ui: &mut egui::Ui, width: f32, path: &PathBuf, size: u64, age: u64) {
        let picture = egui::vec2(width, width * 9.0 / 16.0);
        let (rect, card) = ui.allocate_exact_size(picture + egui::vec2(0.0, 52.0), egui::Sense::click());
        if !ui.is_rect_visible(rect) { return; }
        let over = ui.rect_contains_pointer(rect);
        let grow = ui.ctx().animate_bool_with_time(card.id, over, 0.16);
        let shot = egui::Rect::from_min_size(rect.min, picture).expand(3.0 * grow);
        let painter = ui.painter().clone();
        painter.rect_filled(shot, 8.0, SURFACE);
        match self.thumbs.as_mut().and_then(|t| t.get(ui.ctx(), (path.clone(), size))) {
            Some(t) => egui::Image::new(&t).rounding(8.0).paint_at(ui, shot),
            None => { painter.text(shot.center(), egui::Align2::CENTER_CENTER, "No preview yet",
                egui::FontId::proportional(12.0), DIM); }
        }
        if grow > 0.0 {
            let c = shot.center();
            painter.rect_filled(shot, 8.0, Color32::from_black_alpha((90.0 * grow) as u8));
            painter.circle_filled(c, 14.0 + 7.0 * grow, Color32::from_white_alpha((255.0 * grow) as u8));
            painter.add(egui::Shape::convex_polygon(vec![c + egui::vec2(-5.0, -8.0), c + egui::vec2(9.0, 0.0),
                c + egui::vec2(-5.0, 8.0)], Color32::from_black_alpha((255.0 * grow) as u8), egui::Stroke::NONE));
        }
        if let Some(secs) = self.thumbs.as_ref().and_then(|t| t.secs(path)).filter(|_| grow < 0.5) {
            let badge = egui::Rect::from_min_size(shot.right_bottom() - egui::vec2(48.0, 26.0), egui::vec2(40.0, 18.0));
            painter.rect_filled(badge, 5.0, Color32::from_black_alpha(200));
            painter.text(badge.center(), egui::Align2::CENTER_CENTER, clock(secs), semi(11.0), Color32::WHITE);
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let title = egui::Rect::from_min_size(egui::pos2(rect.left() + 2.0, rect.top() + picture.y + 8.0), egui::vec2(width - 4.0, 20.0));
        let line = egui::Rect::from_min_size(title.left_bottom() + egui::vec2(0.0, 3.0), egui::vec2(width - 4.0, 20.0));
        if let Some((_, text)) = self.renaming.as_mut().filter(|r| &r.0 == path) {
            // Enter saves, Esc or clicking elsewhere cancels
            let field = ui.put(title, egui::TextEdit::singleline(text).font(semi(13.0)));
            if field.lost_focus() {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) && crate::share::rename(path, text) {
                    self.listed -= Duration::from_secs(2);
                }
                self.renaming = None;
            } else {
                field.request_focus();
            }
        } else {
            painter.with_clip_rect(title).text(title.left_top(), egui::Align2::LEFT_TOP, &name, semi(14.0), Color32::WHITE);
        }
        let sure = self.delete.as_ref() == Some(path);
        let mut used = false;
        if over || sure {
            let mut x = line.left();
            for (i, label) in ["Copy", "Discord", "Trim", "Rename", if sure { "Confirm" } else { "Delete" }].into_iter().enumerate() {
                let font = egui::FontId::proportional(12.5);
                let wide = painter.layout_no_wrap(label.into(), font.clone(), DIM).size().x;
                let area = egui::Rect::from_min_size(egui::pos2(x, line.top()), egui::vec2(wide, line.height()));
                let r = ui.interact(area.expand(4.0), card.id.with(i), egui::Sense::click());
                let color = if i == 4 && (sure || r.hovered()) { RED } else if r.hovered() { Color32::WHITE } else { DIM };
                painter.text(area.left_center(), egui::Align2::LEFT_CENTER, label, font, color);
                x += wide + 12.0;
                if !r.clicked() { continue; }
                used = true;
                match i {
                    0 => crate::toast::show(if crate::share::copy_file(path).is_ok() { "Clip copied" } else { "Copy failed" }),
                    1 => crate::share::for_discord(path.clone()),
                    2 => match crate::editor::Editor::open(ui.ctx(), path.clone(), self.thumbs.as_mut().and_then(|t| t.get(ui.ctx(), (path.clone(), size)))) {
                        Ok(editor) => self.trimming = Some(editor),
                        Err(_) => crate::toast::show("Could not read this clip"),
                    },
                    3 => self.renaming = Some((path.clone(), name.clone())),
                    _ if sure => { let _ = std::fs::remove_file(path); self.listed -= Duration::from_secs(2); self.delete = None; }
                    _ => self.delete = Some(path.clone()),
                }
            }
        } else {
            let when = match age {
                0..60 => "Just now".to_string(),
                60..3600 => format!("{} min ago", age / 60),
                3600..86400 => format!("{} h ago", age / 3600),
                _ => format!("{} days ago", age / 86400),
            };
            painter.text(line.left_center(), egui::Align2::LEFT_CENTER, format!("{when}, {} MB", size / 1_000_000),
                egui::FontId::proportional(12.0), DIM);
        }
        if card.clicked() && !used && self.renaming.is_none() {
            let _ = std::process::Command::new("explorer").arg(path).spawn();
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.edit;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Settings").font(semi(22.0)).color(Color32::WHITE));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("about {} MB per full clip", s.mbps * s.clip_secs / 8)).size(12.5).color(DIM));
            });
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let mut line = None;
            for (i, name) in ["Video", "Audio", "Clip", "App"].iter().enumerate() {
                let on = self.tab == i;
                let (r, click) = ui.allocate_exact_size(egui::vec2(72.0, 30.0), egui::Sense::click());
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, name, semi(13.5),
                    if on || click.hovered() { Color32::WHITE } else { DIM });
                if on { line = Some(r); }
                if click.clicked() { self.tab = i; }
            }
            // the underline slides to the open tab
            if let Some(r) = line {
                let x = ui.ctx().animate_value_with_time(egui::Id::new("tabline"), r.center().x, 0.18);
                ui.painter().rect_filled(egui::Rect::from_center_size(egui::pos2(x, r.bottom() + 1.0), egui::vec2(32.0, 2.0)), 1.0, Color32::WHITE);
            }
        });
        ui.add_space(2.0);
        rule(ui);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.set_max_width(ui.available_width() - 8.0);
            match self.tab {
                0 => {
                    option(ui, "Preset", "Medium suits most PCs", |ui| {
                        let light = (s.height, s.fps, s.mbps) == (1080, 60, 12) && s.watch == crate::apps::AUTO;
                        if chip(ui, light, "Light on PC").clicked() { (s.height, s.fps, s.mbps) = (1080, 60, 12); s.watch = crate::apps::AUTO.into(); }
                        for (name, h, f, m) in [("Max", 0, 60, 50), ("High", 1440, 60, 32), ("Medium", 1080, 60, 20), ("Low", 720, 30, 8)] {
                            if chip(ui, (s.height, s.fps, s.mbps) == (h, f, m), name).clicked() { (s.height, s.fps, s.mbps) = (h, f, m); }
                        }
                    });
                    option(ui, "Resolution", "Never above your screen size", |ui| {
                        for (h, name) in [(720, "720p"), (1080, "1080p"), (1440, "1440p"), (0, "Screen")] {
                            if chip(ui, s.height == h, name).clicked() { s.height = h; }
                        }
                    });
                    option(ui, "Frame rate", "120 needs a game that runs at 120", |ui| {
                        for f in [120, 60, 30] { if chip(ui, s.fps == f, &f.to_string()).clicked() { s.fps = f; } }
                    });
                    option(ui, "Bitrate", "Higher is sharper and bigger", |ui| { ui.add(egui::Slider::new(&mut s.mbps, 4..=80).suffix(" Mbps")); });
                    option(ui, "Encoder", "H.264 plays everywhere", |ui| {
                        for (i, name) in self.encoders.iter().enumerate().rev() {
                            let short = name.split(':').next().unwrap_or(name);
                            if chip(ui, s.encoder == i, short).on_hover_text(name).clicked() { s.encoder = i; }
                        }
                    });
                }
                1 => {
                    option(ui, "Source", "Game only leaves Discord out", |ui| {
                        if chip(ui, !s.game.is_empty(), "Game only").clicked() && s.game.is_empty() { s.game = crate::apps::AUTO.into(); }
                        if chip(ui, s.game.is_empty(), "All PC sound").clicked() { s.game.clear(); }
                    });
                    if !s.game.is_empty() {
                        option(ui, "Game", "Found automatically while you play", |ui| {
                            if chip(ui, false, "Refresh").clicked() { self.apps = crate::apps::running(); }
                            let shown = if s.game == crate::apps::AUTO { "Auto detect".to_string() } else { s.game.clone() };
                            egui::ComboBox::from_id_salt("game").width(220.0).selected_text(shown).show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.game, crate::apps::AUTO.to_string(), "Auto detect");
                                for app in &self.apps { ui.selectable_value(&mut s.game, app.clone(), app); }
                            });
                        });
                    }
                    option(ui, "Microphone", "Use headphones to avoid echo", |ui| {
                        if chip(ui, s.mic > 0, "On").clicked() && s.mic == 0 { s.mic = 100; }
                        if chip(ui, s.mic == 0, "Off").clicked() { s.mic = 0; }
                    });
                    if s.mic > 0 {
                        option(ui, "Device", "Which mic to record", |ui| {
                            if chip(ui, false, "Refresh").clicked() { self.mics = crate::audio::mics(); }
                            let current = self.mics.iter().find(|m| m.0 == s.mic_id).map_or(
                                if s.mic_id.is_empty() { "Windows default" } else { "Missing mic" }, |m| m.1.as_str()).to_string();
                            egui::ComboBox::from_id_salt("mic").width(220.0).selected_text(current).show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.mic_id, String::new(), "Windows default");
                                for (id, name) in &self.mics { ui.selectable_value(&mut s.mic_id, id.clone(), name); }
                            });
                        });
                        option(ui, "Mic volume", "100% is the normal level", |ui| { ui.add(egui::Slider::new(&mut s.mic, 10..=200).suffix("%")); });
                    }
                }
                2 => {
                    option(ui, "Length", "How far back a clip reaches", |ui| {
                        for (secs, name) in CLIP_TIMES.iter().rev() { if chip(ui, s.clip_secs == *secs, name).clicked() { s.clip_secs = *secs; } }
                    });
                    option(ui, "Hotkey", "Works while this window is closed", |ui| {
                        egui::ComboBox::from_id_salt("key").width(90.0).selected_text(KEYS.iter().find(|k| k.0 == s.key & 0xFF).map_or("?", |k| k.1))
                            .show_ui(ui, |ui| {
                                for (vk, name) in KEYS {
                                    if ui.selectable_label(s.key & 0xFF == vk, name).clicked() { s.key = (s.key & !0xFF) | vk; }
                                }
                            });
                        for (bit, name) in MODS.iter().rev() { if chip(ui, (s.key >> 8) & bit != 0, name).clicked() { s.key ^= bit << 8; } }
                    });
                    option(ui, "Sleep mode", "Record only while a game runs", |ui| {
                        if chip(ui, !s.watch.is_empty(), "Only with game").clicked() && s.watch.is_empty() { s.watch = crate::apps::AUTO.into(); }
                        if chip(ui, s.watch.is_empty(), "Off").clicked() { s.watch.clear(); }
                    });
                }
                _ => {
                    option(ui, "Start with Windows", "Opens quietly in the tray", |ui| {
                        let before = self.auto;
                        if chip(ui, self.auto, "On").clicked() { self.auto = true; }
                        if chip(ui, !self.auto, "Off").clicked() { self.auto = false; }
                        if before != self.auto { crate::log::set_autostart(self.auto); }
                    });
                    option(ui, "Save folder", "Where new clips go", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut s.folder).desired_width(300.0).margin(egui::vec2(10.0, 7.0)));
                    });
                    option(ui, "Having a problem?", "Copies settings and recent log", |ui| {
                        if chip(ui, false, "Copy error report").clicked() {
                            let ok = crate::share::copy_text(&crate::log::report(s, &self.encoders)).is_ok();
                            crate::toast::show(if ok { "Report copied" } else { "Copy failed" });
                        }
                    });
                }
            }
        });
        // the hotkey applies at once, without clearing the buffer
        if self.edit.key != self.control.settings.key {
            self.control.settings.key = self.edit.key;
            self.control.settings.save();
            crate::daemon::send(crate::daemon::RELOAD);
        }
    }
}


impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::SidePanel::left("nav").exact_width(200.0).resizable(false)
            .frame(egui::Frame::none().fill(Color32::BLACK).inner_margin(egui::Margin::symmetric(18.0, 20.0)))
            .show(ctx, |ui| {
                brand(ui);
                ui.add_space(26.0);
                let slot = ui.painter().add(egui::Shape::Noop);
                let (mut top, before) = (0.0, self.settings_tab);
                if nav(ui, !self.settings_tab, "My clips", &mut top) { self.settings_tab = false; self.trimming = None; }
                if nav(ui, self.settings_tab, "Settings", &mut top) { self.settings_tab = true; self.trimming = None; }
                if before != self.settings_tab { self.switched = std::time::Instant::now(); ui.ctx().request_repaint(); }
                let y = ui.ctx().animate_value_with_time(egui::Id::new("menu"), top, 0.2);
                let pill = egui::Rect::from_min_size(egui::pos2(ui.max_rect().left(), y), egui::vec2(ui.max_rect().width(), 36.0));
                let bar = egui::Rect::from_min_size(pill.min + egui::vec2(0.0, 10.0), egui::vec2(3.0, 16.0));
                ui.painter().set(slot, egui::Shape::Vec(vec![
                    egui::epaint::RectShape::filled(pill, 8.0, Color32::from_gray(20)).into(),
                    egui::epaint::RectShape::filled(bar, 2.0, Color32::WHITE).into()]));
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    let wide = ui.available_width();
                    let small = egui::FontId::proportional(11.5);

                    // one quiet line: version and update check
                    let state = self.check_state.load(std::sync::atomic::Ordering::Relaxed);
                    let label = match state { 1 => "checking...", 2 => "up to date", 3 => "check failed", _ => "check for updates" };
                    let (foot, r) = ui.allocate_exact_size(egui::vec2(wide, 20.0), egui::Sense::click());
                    let h = ui.ctx().animate_bool(r.id, r.hovered());
                    ui.painter().text(foot.center(), egui::Align2::CENTER_CENTER,
                        format!("v{}  ·  {label}", crate::update::VERSION), small.clone(), mix(Color32::from_gray(100), Color32::WHITE, h));
                    if r.clicked() && state != 1 { self.check_now(ui.ctx()); }
                    ui.add_space(10.0);

                    // save button: a light sweep while the clip is being written
                    let (rect, r) = ui.allocate_exact_size(egui::vec2(wide, 44.0), egui::Sense::click());
                    let h = ui.ctx().animate_bool(r.id, r.hovered());
                    let press = ui.ctx().animate_bool_with_time(r.id.with("p"), r.is_pointer_button_down_on(), 0.08);
                    let face = rect.shrink(2.0 * press);
                    ui.painter().rect_filled(face, 10.0, mix(Color32::from_gray(225), Color32::WHITE, h));
                    let since = self.clipped_at.map_or(9.0, |t| t.elapsed().as_secs_f32());
                    if since < 1.2 {
                        let x = face.left() - 50.0 + (face.width() + 100.0) * (since / 1.2);
                        let band = egui::Rect::from_x_y_ranges(x - 22.0..=x + 22.0, face.y_range());
                        ui.painter().with_clip_rect(face.shrink2(egui::vec2(6.0, 0.0))).rect_filled(band, 8.0, Color32::from_black_alpha(38));
                        ui.ctx().request_repaint();
                    }
                    ui.painter().text(face.center(), egui::Align2::CENTER_CENTER,
                        if since < 1.2 { "Clipping..." } else { "Save clip" }, semi(14.5), Color32::BLACK);
                    ui.painter().text(face.right_center() - egui::vec2(12.0, 0.0), egui::Align2::RIGHT_CENTER,
                        KEYS.iter().find(|k| k.0 == self.control.settings.key & 0xFF).map_or("", |k| k.1),
                        egui::FontId::proportional(11.0), Color32::from_gray(110));
                    if r.clicked() { crate::daemon::send(crate::daemon::SAVE); self.clipped_at = Some(std::time::Instant::now()); }
                    ui.add_space(10.0);

                    // live card: state, sound, and how much replay is ready
                    let status = self.control.status.lock().unwrap().clone();
                    let mut lines = status.lines();
                    let head = lines.next().unwrap_or("");
                    let sound = lines.next().unwrap_or("").replace("game sound only", "Game sound").replace("all PC sound", "All PC sound");
                    let started: Option<u64> = lines.next().and_then(|v| v.parse().ok());
                    let on = head == "Recording";
                    let (card, _) = ui.allocate_exact_size(egui::vec2(wide, 92.0), egui::Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(card, 10.0, Color32::from_gray(14));
                    let left = card.left() + 14.0;
                    let dot = egui::pos2(left + 4.0, card.top() + 18.0);
                    if on {
                        let beat = (ui.ctx().input(|i| i.time) * 2.4).sin() as f32 * 0.5 + 0.5;
                        p.circle_filled(dot, 4.0 + 4.0 * beat, Color32::from_rgba_unmultiplied(255, 68, 82, 45));
                    }
                    p.circle_filled(dot, 4.0, if on { RED } else { Color32::from_gray(80) });
                    let clip = p.with_clip_rect(card.shrink(8.0));
                    clip.text(egui::pos2(left + 16.0, dot.y), egui::Align2::LEFT_CENTER, head, semi(13.0), Color32::WHITE);
                    clip.text(egui::pos2(left, card.top() + 39.0), egui::Align2::LEFT_CENTER,
                        format!("{sound}  ({})", key_name(self.control.settings.key)), small.clone(), DIM);
                    let want = self.control.settings.clip_secs as u64;
                    let have = started.filter(|_| on).map_or(0, |t| {
                        std::time::UNIX_EPOCH.elapsed().map_or(0, |n| n.as_secs().saturating_sub(t)).min(want)
                    });
                    let track = egui::Rect::from_min_size(egui::pos2(left, card.top() + 56.0), egui::vec2(card.width() - 28.0, 4.0));
                    p.rect_filled(track, 2.0, Color32::from_gray(34));
                    let fill = ui.ctx().animate_value_with_time(egui::Id::new("fill"), have as f32 / want.max(1) as f32, 0.6);
                    p.rect_filled(egui::Rect::from_min_size(track.min, egui::vec2(track.width() * fill, 4.0)), 2.0, Color32::from_gray(225));
                    p.text(egui::pos2(left, track.bottom() + 14.0), egui::Align2::LEFT_CENTER,
                        format!("{} of {} ready", clock(have), clock(want)), small, DIM);
                });
            });
        if self.edit != self.control.settings && !self.first_run && self.trimming.is_none() {
            let bar = egui::Frame::none().fill(Color32::from_gray(12)).inner_margin(egui::Margin::symmetric(28.0, 12.0));
            egui::TopBottomPanel::bottom("apply").frame(bar).show_separator_line(false).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Changes not applied. Applying clears the buffer.").size(12.5).color(DIM));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if chip(ui, true, "Apply").clicked() { self.restart(); }
                        if chip(ui, false, "Undo").clicked() { self.edit = self.control.settings.clone(); }
                    });
                });
            });
        }
        let page = egui::Frame::none().fill(Color32::BLACK).inner_margin(egui::Margin::symmetric(28.0, 22.0));
        egui::CentralPanel::default().frame(page).show(ctx, |ui| {
            let edge = ui.max_rect().left() - 28.0;
            ui.painter().rect_filled(egui::Rect::from_x_y_ranges(edge..=edge + 1.0, ctx.screen_rect().y_range()), 0.0, LINE);
            let t = (self.switched.elapsed().as_secs_f32() / 0.28).min(1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            if t < 1.0 { ui.ctx().request_repaint(); }
            ui.set_opacity(ease);
            ui.add_space(14.0 * (1.0 - ease));
            if let Some(editor) = self.trimming.as_mut() {
                if !editor.show(ui) {
                    self.trimming = None; // frees the preview pictures
                    self.listed -= Duration::from_secs(2);
                }
            } else if self.settings_tab { self.settings(ui) } else { self.clips(ui) }
        });
        self.offer_update(ctx);
        self.welcome(ctx);
        // reading the status file once a second is enough
        if self.listed_status.elapsed() >= Duration::from_secs(1) || self.control.status.lock().unwrap().is_empty() {
            self.listed_status = std::time::Instant::now();
            *self.control.status.lock().unwrap() = crate::daemon::read_status();
        }
        let front = ctx.input(|i| i.focused);
        ctx.request_repaint_after(Duration::from_millis(if front { 50 } else { 1000 }));
    }
}

pub fn run() -> eframe::Result {
    let encoders = std::thread::spawn(|| {
        let _ = encoder::startup();
        encoder::list().map(|l| l.into_iter().map(|e| e.0).collect()).unwrap_or_default()
    }).join().unwrap_or_default();
    let set = Settings::load();
    let control = Control { settings: set.clone(), stop: Arc::default(), save: Arc::default(), status: Arc::default() };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([920.0, 620.0]).with_icon(Arc::new(icon())).with_min_inner_size([760.0, 520.0]), ..Default::default() };
    eframe::run_native("Monday.Clip", options, Box::new(move |cc| {
        theme(&cc.egui_ctx);
        let app = App { newer: check_in_background(&cc.egui_ctx), downloading: false, filter: None, tab: 0, trimming: None, auto: crate::log::autostart(),
            first_run: !std::path::Path::new(&format!("{}\\clipper_app.txt", std::env::var("APPDATA").unwrap_or_default())).exists(), renaming: None, clipped_at: None, listed_status: std::time::Instant::now(), switched: std::time::Instant::now(), check_state: Arc::default(), edit: set, control, encoders, settings_tab: false, delete: None, apps: crate::apps::running(),
            mics: crate::audio::mics(), thumbs: Some(crate::thumbs::Thumbs::new(cc.egui_ctx.clone())),
            files: Vec::new(), listed: std::time::Instant::now() - Duration::from_secs(5) };
        Ok(Box::new(app))
    }))
}

// Small window that offers a new version.
pub fn update_popup(version: String) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([400.0, 190.0]).with_resizable(false)
            .with_always_on_top().with_icon(Arc::new(icon())),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("Monday.Clip Update", options, Box::new(move |cc| {
        theme(&cc.egui_ctx);
        Ok(Box::new(Popup { version }))
    }))
}

struct Popup { version: String }

impl eframe::App for Popup {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let page = egui::Frame::none().fill(Color32::BLACK).inner_margin(egui::Margin::same(24.0));
        egui::CentralPanel::default().frame(page).show(ctx, |ui| {
            title(ui, "Update available", format!("Version {} is ready. You have {}.", self.version, crate::update::VERSION));
            ui.label(RichText::new("Recording restarts, so save your clip first.").size(12.0).color(Color32::from_gray(150)));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if chip(ui, true, "Update now").clicked() {
                    crate::daemon::send(crate::daemon::UPDATE);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if chip(ui, false, "Later").clicked() { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
            });
        });
    }
}

// asks GitHub without freezing the window
fn check_in_background(ctx: &egui::Context) -> Arc<std::sync::Mutex<Option<String>>> {
    let found = Arc::new(std::sync::Mutex::new(None));
    let (slot, ctx) = (found.clone(), ctx.clone());
    std::thread::spawn(move || {
        if let Ok(Some((version, _))) = crate::update::check() {
            *slot.lock().unwrap() = Some(version);
            ctx.request_repaint();
        }
    });
    found
}

impl App {
    fn offer_update(&mut self, ctx: &egui::Context) {
        let Some(version) = self.newer.lock().unwrap().clone() else { return };
        // dim the app behind the box and block clicks on it
        egui::Area::new(egui::Id::new("shade")).order(egui::Order::Middle).fixed_pos(egui::Pos2::ZERO).show(ctx, |ui| {
            let all = ctx.screen_rect();
            ui.allocate_rect(all, egui::Sense::click());
            ui.painter().rect_filled(all, 0.0, Color32::from_black_alpha(210));
        });
        let frame = egui::Frame::none().fill(Color32::from_gray(14)).rounding(18.0).inner_margin(26.0);
        egui::Window::new("update").title_bar(false).resizable(false).collapsible(false).frame(frame)
            .order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(330.0);
                title(ui, "Update available", format!("Version {version} is ready. You have {}.", crate::update::VERSION));
                if self.downloading {
                    ui.label("Downloading... Monday.Clip will restart by itself.");
                } else {
                    ui.label(RichText::new("Save your clip first, recording restarts.").size(12.0).color(Color32::from_gray(150)));
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if !self.downloading && chip(ui, true, "Update now").clicked() {
                        crate::daemon::send(crate::daemon::UPDATE);
                        self.downloading = true;
                    }
                    if chip(ui, false, if self.downloading { "Close" } else { "Later" }).clicked() {
                        *self.newer.lock().unwrap() = None;
                    }
                });
            });
    }
}

impl App {
    // the small button: a newer version opens the same box as at startup
    fn check_now(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering::Relaxed;
        self.downloading = false;
        self.check_state.store(1, Relaxed);
        let (slot, state, ctx) = (self.newer.clone(), self.check_state.clone(), ctx.clone());
        std::thread::spawn(move || {
            match crate::update::check() {
                Ok(Some((version, _))) => { *slot.lock().unwrap() = Some(version); state.store(0, Relaxed); }
                Ok(None) => state.store(2, Relaxed),
                Err(_) => state.store(3, Relaxed),
            }
            ctx.request_repaint();
        });
    }
}

// a centered box over a dimmed app
pub fn modal(ctx: &egui::Context, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::Area::new(egui::Id::new("shade2")).order(egui::Order::Middle).fixed_pos(egui::Pos2::ZERO).show(ctx, |ui| {
        let all = ctx.screen_rect();
        ui.allocate_rect(all, egui::Sense::click());
        ui.painter().rect_filled(all, 0.0, Color32::from_black_alpha(215));
    });
    let frame = egui::Frame::none().fill(Color32::from_gray(14)).rounding(14.0).inner_margin(26.0);
    egui::Window::new("modal").title_bar(false).resizable(false).collapsible(false).frame(frame)
        .order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| { ui.set_width(width); add(ui); });
}

impl App {
    // shown once, the first time the app is opened
    fn welcome(&mut self, ctx: &egui::Context) {
        if !self.first_run { return; }
        let mut done = false;
        let s = &mut self.edit;
        let auto = &mut self.auto;
        modal(ctx, 380.0, |ui| {
            title(ui, "Welcome to Monday.Clip", format!("Press {} while playing to save the last moments.", key_name(s.key)));
            row(ui, "Sound", |ui| {
                if chip(ui, s.game.is_empty(), "All PC sound").clicked() { s.game.clear(); }
                if chip(ui, !s.game.is_empty(), "Game only").clicked() { s.game = crate::apps::AUTO.into(); }
            });
            row(ui, "Microphone", |ui| {
                if chip(ui, s.mic == 0, "Off").clicked() { s.mic = 0; }
                if chip(ui, s.mic > 0, "On").clicked() { s.mic = 100; }
            });
            row(ui, "Start with Windows", |ui| {
                if chip(ui, !*auto, "Off").clicked() { *auto = false; }
                if chip(ui, *auto, "On").clicked() { *auto = true; }
            });
            ui.add_space(8.0);
            ui.label(RichText::new("It records in the background while running. Quit from the tray icon.").size(12.0).color(DIM));
            ui.add_space(12.0);
            done = chip(ui, true, "Start recording").clicked();
        });
        if done {
            crate::log::set_autostart(self.auto);
            self.restart();
            self.first_run = false;
        }
    }
}

// one setting: name and hint on the left, choices aligned right
fn option(ui: &mut egui::Ui, name: &str, help: &str, add: impl FnOnce(&mut egui::Ui)) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 62.0), egui::Sense::hover());
    let p = ui.painter();
    p.text(rect.left_top() + egui::vec2(0.0, 14.0), egui::Align2::LEFT_TOP, name, semi(14.0), Color32::WHITE);
    p.text(rect.left_top() + egui::vec2(0.0, 36.0), egui::Align2::LEFT_TOP, help, egui::FontId::proportional(11.5), DIM);
    let right = egui::Rect::from_min_max(egui::pos2(rect.left() + 180.0, rect.top()), rect.max);
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        add(ui);
    });
    rule(ui);
}
