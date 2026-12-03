#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod account;
mod art;
mod cache;
mod catalog;
#[path = "library/favorites.rs"]
mod favorites;
mod install;
mod launch;
mod library;
mod operations;
mod single_instance;
mod theme;
mod verify;
// ponytail: cloud lives in this package to exclude the old client; extract a shared crate if both copies need maintenance.
mod cloud;
#[path = "../../../crates/client/src/download.rs"]
mod download;
#[path = "cloud/pending.rs"]
mod pending_cloud;
#[path = "cloud/steam_process.rs"]
mod steam_process;
mod store;
mod pics {
    pub use crate::catalog::{parse_depots, raw_app_info};
}

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use eframe::egui::{self, CentralPanel, ColorImage, ScrollArea, TextEdit, TextureHandle};

use library::Game;

const TITLE: &str = "SteamUltraLite";

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Library,
    Installed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortOrder {
    Name,
    Playtime,
}

#[derive(Clone, Copy)]
enum Preflight {
    Check,
    Sync,
}

#[derive(Clone, Copy)]
enum GameAction {
    Play,
    Install,
    Update,
    Verify,
    Remove,
}

impl GameAction {
    fn icon(self) -> theme::Icon {
        match self {
            Self::Play => theme::Icon::Play,
            Self::Install => theme::Icon::Install,
            Self::Update | Self::Verify => theme::Icon::Update,
            Self::Remove => theme::Icon::Remove,
        }
    }

    fn label(self, russian: bool) -> &'static str {
        match (self, russian) {
            (Self::Play, true) => "Играть",
            (Self::Play, false) => "Play",
            (Self::Install, true) => "Установить",
            (Self::Install, false) => "Install",
            (Self::Update, true) => "Обновить",
            (Self::Update, false) => "Update",
            (Self::Verify, true) => "Проверить файлы",
            (Self::Verify, false) => "Verify files",
            (Self::Remove, true) => "Удалить",
            (Self::Remove, false) => "Remove",
        }
    }
}

impl View {
    fn games<'a>(self, installed: &'a [Game], owned: &'a [Game]) -> &'a [Game] {
        match self {
            Self::Library => owned,
            Self::Installed => installed,
        }
    }
}

struct App {
    russian: bool,
    roots: Vec<PathBuf>,
    account: account::Account,
    installed: Vec<Game>,
    view: View,
    selected: Option<u32>,
    install_target: Option<PathBuf>,
    query: String,
    visible: Vec<usize>,
    favorite_owner: Option<u64>,
    favorite_ids: HashSet<u32>,
    favorites_only: bool,
    sort_order: SortOrder,
    problem: Option<String>,
    scan: Option<Receiver<std::io::Result<(Vec<Game>, Vec<RootStat>)>>>,
    root_stats: Vec<RootStat>,
    pending_remove: Option<u32>,
    pending_cloud_sync: Option<u32>,
    cloud_choices: HashMap<(u64, u32, String), bool>,
    pending_launch: Option<(u32, u64, Preflight)>,
    post_sync: Option<(u32, u64)>,
    post_queue: Vec<(u32, u64)>,
    remove_task: Option<Receiver<Result<(), String>>>,
    art_loaded: Option<u32>,
    art_texture: Option<TextureHandle>,
    art_task: Option<(
        u32,
        Receiver<Option<ColorImage>>,
        tokio::sync::watch::Sender<bool>,
    )>,
    show_art: bool,
    show_settings: bool,
    show_account: bool,
    show_about: bool,
    show_compat: bool,
    show_cloud_report: bool,
    icons: theme::Icons,
    running: HashMap<u32, launch::Session>,
    running_owner: HashMap<u32, u64>,
    last_session: HashMap<u32, Duration>,
    launch_fallback: Option<u32>,
}

struct RootStat {
    path: PathBuf,
    games: usize,
    free: Option<u64>,
    total: Option<u64>,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        theme::apply(ctx);
        let russian = sys_locale::get_locale().is_some_and(|locale| locale.starts_with("ru"));
        let roots = load_roots();
        let mut app = Self {
            russian,
            roots,
            account: account::Account::default(),
            installed: Vec::new(),
            view: View::Installed,
            selected: None,
            install_target: None,
            query: String::new(),
            visible: Vec::new(),
            favorite_owner: None,
            favorite_ids: HashSet::new(),
            favorites_only: false,
            sort_order: SortOrder::Name,
            problem: None,
            scan: None,
            root_stats: Vec::new(),
            pending_remove: None,
            pending_cloud_sync: None,
            cloud_choices: HashMap::new(),
            pending_launch: None,
            post_sync: None,
            post_queue: Vec::new(),
            remove_task: None,
            art_loaded: None,
            art_texture: None,
            art_task: None,
            show_art: load_show_art(),
            show_settings: false,
            show_account: false,
            show_about: false,
            show_compat: false,
            show_cloud_report: true,
            icons: theme::Icons::new(ctx),
            running: HashMap::new(),
            running_owner: HashMap::new(),
            last_session: HashMap::new(),
            launch_fallback: None,
        };
        if !app.roots.is_empty() {
            app.scan(ctx);
        }
        app
    }

    fn scan(&mut self, ctx: &egui::Context) {
        let roots = self.roots.clone();
        let (sender, receiver) = channel();
        let repaint = ctx.clone();
        self.problem = None;
        self.scan = Some(receiver);
        std::thread::spawn(move || {
            let result = library::scan_roots(&roots).map(|games| {
                let stats = roots
                    .into_iter()
                    .map(|path| {
                        let available = library::valid_root(&path);
                        RootStat {
                            games: if available {
                                library::count_root(&path)
                            } else {
                                0
                            },
                            free: available
                                .then(|| fs4::available_space(&path).ok())
                                .flatten(),
                            total: available.then(|| fs4::total_space(&path).ok()).flatten(),
                            path,
                        }
                    })
                    .collect();
                (games, stats)
            });
            let _ = sender.send(result);
            repaint.request_repaint();
        });
    }

    fn receive_scan(&mut self) {
        let Some(scan) = &self.scan else { return };
        match scan.try_recv() {
            Ok(Ok((games, stats))) => {
                self.installed = games;
                self.root_stats = stats;
            }
            Ok(Err(error)) => {
                self.installed.clear();
                self.root_stats.clear();
                self.problem = Some(error.to_string());
            }
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.installed.clear();
                self.root_stats.clear();
                self.problem = Some(
                    if self.russian {
                        "Чтение прервано"
                    } else {
                        "Scan interrupted"
                    }
                    .into(),
                );
            }
        }
        self.scan = None;
        if self.view == View::Installed {
            self.refresh_visible();
        }
    }

    fn receive_remove(&mut self, ctx: &egui::Context) {
        let Some(task) = &self.remove_task else {
            return;
        };
        match task.try_recv() {
            Ok(Ok(())) => {
                self.remove_task = None;
                self.selected = None;
                self.scan(ctx);
            }
            Ok(Err(error)) => {
                self.remove_task = None;
                self.problem = Some(error);
            }
            Err(TryRecvError::Disconnected) => {
                self.remove_task = None;
                self.problem = Some("Removal interrupted".into());
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    fn games(&self) -> &[Game] {
        self.view.games(&self.installed, self.account.games())
    }

    fn refresh_visible(&mut self) {
        let games = self.view.games(&self.installed, self.account.games());
        let mut visible = library::matches(games, &self.query);
        if self.favorites_only {
            visible.retain(|index| self.favorite_ids.contains(&games[*index].id));
        }
        match self.sort_order {
            SortOrder::Name => {
                visible.sort_by_key(|index| !self.favorite_ids.contains(&games[*index].id))
            }
            SortOrder::Playtime => {
                let owned_times: HashMap<_, _> = self
                    .account
                    .games()
                    .iter()
                    .filter_map(|game| Some((game.id, game.playtime_minutes?)))
                    .collect();
                visible.sort_by_key(|index| {
                    (
                        !self.favorite_ids.contains(&games[*index].id),
                        std::cmp::Reverse(
                            games[*index]
                                .playtime_minutes
                                .or_else(|| owned_times.get(&games[*index].id).copied())
                                .unwrap_or(0),
                        ),
                    )
                });
            }
        }
        self.visible = visible;
    }

    fn set_view(&mut self, view: View) {
        if self.view != view {
            self.view = view;
            self.selected = None;
            self.pending_remove = None;
            self.pending_cloud_sync = None;
            self.refresh_visible();
        }
    }

    fn selected_game(&self) -> Option<Game> {
        let mut game = self
            .games()
            .iter()
            .find(|game| Some(game.id) == self.selected)?
            .clone();
        if self.view == View::Installed {
            if let Some(owned) = self
                .account
                .games()
                .iter()
                .find(|owned| owned.id == game.id)
            {
                game.developer = owned.developer.clone();
                game.publisher = owned.publisher.clone();
                game.achievements = owned.achievements;
                game.cards = owned.cards;
                game.playtime_minutes = owned.playtime_minutes;
                game.achievement_progress = owned.achievement_progress;
                game.cloud_cached = owned.cloud_cached;
                game.content = owned.content.clone();
            }
        }
        Some(game)
    }

    fn set_show_art(&mut self, enabled: bool) {
        if self.show_art == enabled {
            return;
        }
        self.show_art = enabled;
        if !enabled {
            if let Some((_, _, cancel)) = self.art_task.take() {
                let _ = cancel.send(true);
            }
            self.art_texture = None;
        }
        self.art_loaded = None;
        if let Err(error) = save_show_art(enabled) {
            self.problem = Some(error.to_string());
        }
    }

    fn can_action(&self, action: GameAction, game: &Game) -> bool {
        match action {
            GameAction::Play => {
                !self.account.installing()
                    && !self.running.contains_key(&game.id)
                    && !self.account.cloud_running()
                    && self.pending_launch.is_none()
                    && game.install_dir.as_ref().is_some_and(|path| path.is_dir())
            }
            GameAction::Install => {
                self.view == View::Library
                    && self.account.is_signed_in()
                    && !self.account.installing()
                    && game
                        .content
                        .as_ref()
                        .is_some_and(|app| !app.depots.is_empty())
                    && self
                        .install_target
                        .as_ref()
                        .is_some_and(|path| library::valid_root(path))
                    && !self.installed.iter().any(|item| item.id == game.id)
            }
            GameAction::Update | GameAction::Verify => {
                self.view == View::Installed
                    && self.account.is_signed_in()
                    && !self.account.installing()
                    && !self.running.contains_key(&game.id)
                    && !self.account.verifying()
                    && !self.account.cloud_running()
                    && game.library_root.is_some()
                    && game
                        .content
                        .as_ref()
                        .is_some_and(|app| !app.depots.is_empty())
            }
            GameAction::Remove => {
                self.view == View::Installed
                    && game.install_dir.is_some()
                    && game.library_root.is_some()
                    && self.remove_task.is_none()
                    && !self.account.installing()
                    && !self.running.contains_key(&game.id)
            }
        }
    }

    fn perform_action(&mut self, action: GameAction, game: &Game) {
        if !self.can_action(action, game) {
            return;
        }
        match action {
            GameAction::Play => {
                let compatibility = launch::status(game);
                if compatibility == launch::Status::Direct
                    && self.account.is_signed_in()
                    && game
                        .content
                        .as_ref()
                        .and_then(|app| app.cloud.as_ref())
                        .is_some()
                {
                    if self.account.cloud(game, cloud::Mode::Check) {
                        self.pending_launch = self
                            .account
                            .active_id()
                            .map(|owner| (game.id, owner, Preflight::Check));
                    }
                } else if compatibility == launch::Status::Direct {
                    self.start_direct(game, self.account.active_id());
                } else if let Err(error) = launch::start_steam(game.id) {
                    self.problem = Some(error);
                }
            }
            GameAction::Install => {
                if let Some(root) = &self.install_target {
                    self.account.install(game, root.clone(), self.russian);
                }
            }
            GameAction::Update => self.account.update(game, self.russian),
            GameAction::Verify => self.account.verify(game),
            GameAction::Remove => self.pending_remove = Some(game.id),
        }
    }

    fn receive_art(&mut self, ctx: &egui::Context) {
        let Some((id, receiver, cancel)) = self.art_task.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok(image) => {
                if self.selected == Some(id) {
                    self.art_loaded = Some(id);
                    self.art_texture = image.map(|image| {
                        ctx.load_texture(
                            format!("capsule-{id}"),
                            image,
                            egui::TextureOptions::LINEAR,
                        )
                    });
                }
            }
            Err(TryRecvError::Empty) => self.art_task = Some((id, receiver, cancel)),
            Err(TryRecvError::Disconnected) if self.selected == Some(id) => {
                self.art_loaded = Some(id)
            }
            Err(TryRecvError::Disconnected) => {}
        }
    }

    fn art_ui(&mut self, ui: &mut egui::Ui, id: u32) {
        if !self.show_art {
            return;
        }
        if self
            .art_task
            .as_ref()
            .is_some_and(|(pending, _, _)| *pending != id)
            && let Some((_, _, cancel)) = self.art_task.take()
        {
            let _ = cancel.send(true);
        }
        if self.art_loaded != Some(id) {
            self.art_texture = None;
            if self.art_task.is_none() {
                let (sender, receiver) = channel();
                let (cancel, cancelled) = tokio::sync::watch::channel(false);
                let repaint = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = sender.send(art::capsule(id, cancelled));
                    repaint.request_repaint();
                });
                self.art_task = Some((id, receiver, cancel));
            }
        }
        if let Some(texture) = &self.art_texture {
            let [width, height] = texture.size();
            let scale = (240.0 / height as f32).min(160.0 / width as f32);
            ui.add(egui::Image::new((
                texture.id(),
                egui::vec2(width as f32 * scale, height as f32 * scale),
            )));
        }
    }

    fn add_folder(&mut self, ctx: &egui::Context) {
        let Some(mut path) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        if path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("steamapps"))
        {
            path.pop();
        }
        if !library::valid_root(&path) {
            self.problem = Some(if self.russian {
                "Выбери папку библиотеки Steam, содержащую steamapps".into()
            } else {
                "Choose a Steam library folder containing steamapps".into()
            });
            return;
        }
        if !self.roots.iter().any(|root| {
            root.to_string_lossy()
                .eq_ignore_ascii_case(&path.to_string_lossy())
        }) {
            self.roots.push(path);
            save_roots(&self.roots);
            self.scan(ctx);
        }
    }

    fn folders_ui(&mut self, ui: &mut egui::Ui) {
        let russian = self.russian;
        ui.horizontal(|ui| {
            ui.label(if russian {
                "Папки Steam"
            } else {
                "Steam folders"
            });
            if theme::enabled_button(
                ui,
                self.scan.is_none(),
                if russian {
                    "Обзор…"
                } else {
                    "Browse…"
                },
            )
            .clicked()
            {
                self.add_folder(ui.ctx());
            }
        });
        let mut remove = None;
        for (index, root) in self.roots.iter().enumerate() {
            ui.horizontal(|ui| {
                if theme::enabled_button(ui, self.scan.is_none(), "×")
                    .on_hover_text(if russian {
                        "Убрать из списка; файлы останутся"
                    } else {
                        "Remove from list; files stay"
                    })
                    .clicked()
                {
                    remove = Some(index);
                }
                ui.label(root.display().to_string());
                if let Some(stat) = self.root_stats.iter().find(|stat| &stat.path == root) {
                    if let (Some(free), Some(total)) = (stat.free, stat.total) {
                        ui.label(if russian {
                            format!(
                                "{} игр · свободно {} / {} ГиБ",
                                stat.games,
                                free / 1_073_741_824,
                                total / 1_073_741_824
                            )
                        } else {
                            format!(
                                "{} games · {} / {} GiB free",
                                stat.games,
                                free / 1_073_741_824,
                                total / 1_073_741_824
                            )
                        });
                    } else {
                        ui.label(if russian {
                            "Недоступна"
                        } else {
                            "Unavailable"
                        });
                    }
                } else if !library::valid_root(root) {
                    ui.label(if russian {
                        "Недоступна"
                    } else {
                        "Unavailable"
                    });
                }
            });
        }
        if let Some(index) = remove {
            self.roots.remove(index);
            save_roots(&self.roots);
            self.scan(ui.ctx());
        }
    }

    fn poll_sessions(&mut self, ctx: &egui::Context) {
        let mut finished = Vec::new();
        for (&id, session) in &mut self.running {
            match session.try_wait() {
                Ok(Some(status)) => finished.push((id, session.elapsed(), !status.success())),
                Ok(None) => {}
                Err(error) => {
                    self.problem = Some(format!("Could not check game process: {error}"));
                }
            }
        }
        for (id, duration, failed) in finished {
            self.running.remove(&id);
            self.last_session.insert(id, duration);
            if let Some(owner) = self.running_owner.remove(&id) {
                self.post_queue.push((id, owner));
            }
            if failed {
                self.launch_fallback = Some(id);
                self.problem = Some(format!("Game {id} exited with an error"));
            }
        }
        if !self.running.is_empty() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn poll_cloud_launch(&mut self) {
        if self.account.cloud_running() {
            return;
        }
        if let Some((id, owner, phase)) = self.pending_launch.take() {
            if self.account.active_id() != Some(owner) || !self.account.is_signed_in() {
                return;
            }
            let Some(game) = self.installed.iter().find(|game| game.id == id).cloned() else {
                return;
            };
            let Some(report) = self.account.cloud_report(id) else {
                return;
            };
            if !report.errors.is_empty() || !report.conflicts.is_empty() {
                self.problem = Some("Steam Cloud needs attention before launch".into());
                return;
            }
            match phase {
                Preflight::Check => {
                    if self.account.cloud(&game, cloud::Mode::Sync) {
                        self.pending_launch = Some((id, owner, Preflight::Sync));
                    }
                }
                Preflight::Sync => {
                    if report.pending_download != report.downloaded
                        || report.pending_upload != report.uploaded
                    {
                        self.problem =
                            Some("Steam Cloud sync did not finish; launch stopped".into());
                    } else {
                        self.start_direct(&game, Some(owner));
                    }
                }
            }
        } else if let Some((id, owner)) = self.post_sync.take() {
            if self.account.active_id() == Some(owner)
                && self.account.cloud_report(id).is_some_and(|report| {
                    report.errors.is_empty()
                        && report.conflicts.is_empty()
                        && report.pending_upload == report.uploaded
                })
            {
                if let Err(error) = pending_cloud::clear(owner, id) {
                    self.problem = Some(error);
                }
            }
        }
        if !self.account.cloud_running()
            && self.post_sync.is_none()
            && let Some((id, owner)) = self.post_queue.pop()
            && self.account.active_id() == Some(owner)
            && self.account.is_signed_in()
            && let Some(game) = self.installed.iter().find(|game| game.id == id)
            && self.account.cloud(game, cloud::Mode::Upload)
        {
            self.post_sync = Some((id, owner));
        }
    }

    fn start_direct(&mut self, game: &Game, owner: Option<u64>) {
        if let Some(owner) = owner
            && game
                .content
                .as_ref()
                .and_then(|app| app.cloud.as_ref())
                .is_some()
            && let Err(error) = pending_cloud::mark(owner, game.id)
        {
            self.problem = Some(format!("Could not record pending Cloud sync: {error}"));
            return;
        }
        match launch::start(game) {
            Ok(Some(session)) => {
                self.running.insert(game.id, session);
                if let Some(owner) = owner {
                    self.running_owner.insert(game.id, owner);
                }
                self.launch_fallback = None;
            }
            Ok(None) => {
                self.launch_fallback = None;
            }
            Err(error) => {
                self.problem = Some(error);
                self.launch_fallback = Some(game.id);
            }
        }
    }

    fn details_ui(&mut self, ui: &mut egui::Ui, game: &Game) {
        let russian = self.russian;
        let text = |ru: &'static str, en: &'static str| if russian { ru } else { en };
        ui.horizontal_top(|ui| {
            self.art_ui(ui, game.id);
            ui.vertical(|ui| {
                ui.heading(&game.name);
                if let Some(owner) = self.favorite_owner {
                    let is_favorite = self.favorite_ids.contains(&game.id);
                    let label = if is_favorite {
                        text("Убрать из избранного", "Remove from favorites")
                    } else {
                        text("В избранное", "Add to favorites")
                    };
                    if theme::button(ui, label).clicked() {
                        let mut updated = self.favorite_ids.clone();
                        if !updated.insert(game.id) {
                            updated.remove(&game.id);
                        }
                        if favorites::save(owner, &updated).is_ok() {
                            self.favorite_ids = updated;
                            self.refresh_visible();
                        } else {
                            self.problem = Some(
                                text("Не удалось сохранить избранное", "Could not save favorites")
                                    .into(),
                            );
                        }
                    }
                }
                ui.separator();
                if let Some(developer) = game
                    .developer
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                {
                    ui.label(format!("{}: {developer}", text("Разработчик", "Developer")));
                }
                if let Some(publisher) = game
                    .publisher
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                {
                    ui.label(format!("{}: {publisher}", text("Издатель", "Publisher")));
                }
                ui.label(format!("Steam AppID: {}", game.id));
                if let Some(achievements) = game.achievements {
                    ui.label(format!(
                        "{}: {}",
                        text("Достижения", "Achievements"),
                        if achievements {
                            text("Есть", "Available")
                        } else {
                            text("Нет", "None")
                        }
                    ));
                }
                if let Some(cards) = game.cards {
                    ui.label(format!(
                        "{}: {}",
                        text("Карточки Steam", "Steam Trading Cards"),
                        if cards {
                            text("Есть", "Available")
                        } else {
                            text("Нет", "None")
                        }
                    ));
                }
                if game.cloud_cached
                    || game
                        .content
                        .as_ref()
                        .and_then(|app| app.cloud.as_ref())
                        .is_some()
                {
                    ui.label(text("Steam Cloud: есть", "Steam Cloud: available"));
                }
            });
        });
        if self.view == View::Installed {
            if let Some(minutes) = game.playtime_minutes {
                ui.label(if russian {
                    format!("Время в игре: {} ч {} мин", minutes / 60, minutes % 60)
                } else {
                    format!("Playtime: {} h {} min", minutes / 60, minutes % 60)
                });
            }
            if let Some((unlocked, total)) = game.achievement_progress {
                ui.label(format!(
                    "{}: {unlocked}/{total}",
                    text("Получено достижений", "Unlocked achievements")
                ));
            }
            if self.account.is_signed_in()
                && game
                    .content
                    .as_ref()
                    .and_then(|app| app.cloud.as_ref())
                    .is_some()
            {
                ui.separator();
                let cloud_ready = !self.account.cloud_running()
                    && !self.account.installing()
                    && !self.running.contains_key(&game.id)
                    && self.pending_launch.is_none();
                if theme::enabled_button(
                    ui,
                    cloud_ready,
                    text("Проверить Steam Cloud", "Check Steam Cloud"),
                )
                .clicked()
                {
                    self.account.cloud(game, cloud::Mode::Check);
                    self.pending_cloud_sync = None;
                    self.show_cloud_report = true;
                }
                if self.account.cloud_running() {
                    ui.label(text("Работа с облаком…", "Working with cloud…"));
                }
                if let Some(report) = self.account.cloud_report(game.id).cloned() {
                    if self.show_cloud_report {
                        let ctx = ui.ctx().clone();
                        let mut open = true;
                        egui::Window::new("Steam Cloud")
                            .open(&mut open)
                            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                            .collapsible(false)
                            .resizable(true)
                            .show(&ctx, |ui| {
                                ui.label(format!(
                                    "{}: {}",
                                    text("Файлов в облаке", "Cloud files"),
                                    report.cloud_files
                                ));
                                ui.label(format!(
                                    "{}: {}",
                                    text("Нужна загрузка на устройство", "Need download to device"),
                                    report.pending_download
                                ));
                                ui.label(format!(
                                    "{}: {}",
                                    text("Нужна отправка в облако", "Need upload to cloud"),
                                    report.pending_upload
                                ));
                                ui.label(format!(
                                    "{}: {}",
                                    text("Конфликтов", "Conflicts"),
                                    report.conflicts.len()
                                ));
                                ui.label(format!(
                                    "{}: {} / {}",
                                    text(
                                        "Выполнено: скачано / отправлено",
                                        "Completed: downloaded / uploaded"
                                    ),
                                    report.downloaded,
                                    report.uploaded
                                ));
                                for (_, error) in &report.errors {
                                    ui.label(error);
                                }
                                for conflict in &report.conflicts {
                                    ui.separator();
                                    ui.label(&conflict.name);
                                    ui.label(format!(
                                        "{}: {} B",
                                        text("Локально", "Local"),
                                        conflict.local_size
                                    ));
                                    if conflict.local_time > 0 {
                                        ui.label(format!("Unix: {}", conflict.local_time));
                                    }
                                    ui.label(format!(
                                        "{}: {} B",
                                        text("В облаке", "Cloud"),
                                        conflict.cloud_size
                                    ));
                                    if conflict.cloud_time > 0 {
                                        ui.label(format!("Unix: {}", conflict.cloud_time));
                                    }
                                    if let Some(path) =
                                        self.account.cloud_local_path(game, &conflict.name)
                                    {
                                        ui.label(path.display().to_string());
                                    }
                                    let key = (
                                        self.account.active_id().unwrap_or(0),
                                        game.id,
                                        conflict.name.clone(),
                                    );
                                    if theme::enabled_button(
                                        ui,
                                        cloud_ready,
                                        text("Сохранить локальную версию", "Keep local version"),
                                    )
                                    .clicked()
                                    {
                                        self.cloud_choices.insert(key.clone(), true);
                                    }
                                    if theme::enabled_button(
                                        ui,
                                        cloud_ready,
                                        text("Сохранить версию из облака", "Keep cloud version"),
                                    )
                                    .clicked()
                                    {
                                        self.cloud_choices.insert(key.clone(), false);
                                    }
                                    if theme::button(ui, text("Отложить решение", "Decide later"))
                                        .clicked()
                                    {
                                        self.cloud_choices.remove(&key);
                                    }
                                    if let Some(local) = self.cloud_choices.get(&key) {
                                        ui.label(if *local {
                                            text(
                                                "Выбрана локальная версия",
                                                "Local version selected",
                                            )
                                        } else {
                                            text(
                                                "Выбрана версия из облака",
                                                "Cloud version selected",
                                            )
                                        });
                                    }
                                }
                                if !report.conflicts.is_empty()
                                    && cloud_ready
                                    && report.conflicts.iter().all(|conflict| {
                                        self.cloud_choices.contains_key(&(
                                            self.account.active_id().unwrap_or(0),
                                            game.id,
                                            conflict.name.clone(),
                                        ))
                                    })
                                    && theme::button(ui, text("Применить выбор", "Apply choices"))
                                        .clicked()
                                {
                                    let owner = self.account.active_id().unwrap_or(0);
                                    let (local, remote): (Vec<_>, Vec<_>) =
                                        report.conflicts.iter().partition(|conflict| {
                                            self.cloud_choices.get(&(
                                                owner,
                                                game.id,
                                                conflict.name.clone(),
                                            )) == Some(&true)
                                        });
                                    self.account.cloud_resolve(
                                        game,
                                        cloud::Mode::Sync,
                                        local
                                            .into_iter()
                                            .map(|conflict| conflict.name.clone())
                                            .collect(),
                                        remote
                                            .into_iter()
                                            .map(|conflict| conflict.name.clone())
                                            .collect(),
                                    );
                                    self.cloud_choices
                                        .retain(|(id, app, _), _| *id != owner || *app != game.id);
                                }
                                if cloud_ready
                                    && report.errors.is_empty()
                                    && report.conflicts.is_empty()
                                {
                                    if self.pending_cloud_sync == Some(game.id) {
                                        ui.label(format!(
                                            "{}: {} / {}",
                                            text(
                                                "Подтверди скачивание / отправку",
                                                "Confirm download / upload"
                                            ),
                                            report.pending_download,
                                            report.pending_upload
                                        ));
                                        ui.separator();
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if theme::button(ui, text("Отмена", "Cancel"))
                                                    .clicked()
                                                {
                                                    self.pending_cloud_sync = None;
                                                }
                                                if theme::button(
                                                    ui,
                                                    text(
                                                        "Подтвердить синхронизацию",
                                                        "Confirm sync",
                                                    ),
                                                )
                                                .clicked()
                                                {
                                                    self.account.cloud(game, cloud::Mode::Sync);
                                                    self.pending_cloud_sync = None;
                                                }
                                            },
                                        );
                                    } else if theme::button(ui, text("Синхронизировать", "Sync"))
                                        .clicked()
                                    {
                                        self.pending_cloud_sync = Some(game.id);
                                    }
                                }
                            });
                        self.show_cloud_report = open;
                    } else if theme::button(
                        ui,
                        text("Показать отчёт Steam Cloud", "Show Steam Cloud report"),
                    )
                    .clicked()
                    {
                        self.show_cloud_report = true;
                    }
                }
                if let Some(backups) = self.account.cloud_backups_dir(game)
                    && backups.is_dir()
                    && theme::button(ui, text("Открыть копии сохранений", "Open save backups"))
                        .clicked()
                    && let Err(error) = open::that_detached(backups)
                {
                    self.problem = Some(error.to_string());
                }
            }
            if let Some(path) = &game.install_dir {
                if theme::button(ui, text("Открыть папку", "Open folder")).clicked() {
                    if open::that_detached(path).is_err() {
                        self.problem = Some(
                            text("Не удалось открыть папку", "Could not open the folder").into(),
                        );
                    }
                }
            }
            let can_update = self.account.is_signed_in()
                && !self.account.installing()
                && !self.running.contains_key(&game.id)
                && !self.account.verifying()
                && !self.account.cloud_running()
                && game.library_root.is_some()
                && game
                    .content
                    .as_ref()
                    .is_some_and(|app| !app.depots.is_empty());
            if let Some((installed, current)) = game
                .build_id
                .zip(
                    game.content
                        .as_ref()
                        .and_then(|app| app.branches.iter().find(|branch| branch.name == "public"))
                        .map(|branch| branch.build_id),
                )
                .filter(|(_, current)| *current > 0)
            {
                ui.label(if installed == current {
                    text("BuildID актуален", "BuildID is current")
                } else {
                    text("Доступно обновление по BuildID", "BuildID update available")
                });
            }
            if theme::enabled_button(
                ui,
                can_update,
                text("Проверить целостность", "Verify files"),
            )
            .clicked()
            {
                self.account.verify(game);
            }
            if self.account.verifying() {
                ui.label(text("Проверка файлов…", "Verifying files…"));
            }
            if let Some(result) = self.account.verify_report(game.id).cloned() {
                match result {
                    Ok(report) => {
                        ui.label(if russian {
                            format!("Проверено: {} · повреждено: {} · отсутствует: {} · загрузка до {} МиБ",
                                report.checked, report.damaged, report.missing, report.download_bytes.saturating_add(1_048_575) / 1_048_576)
                        } else {
                            format!("Checked: {} · damaged: {} · missing: {} · download up to {} MiB",
                                report.checked, report.damaged, report.missing, report.download_bytes.saturating_add(1_048_575) / 1_048_576)
                        });
                        if report.damaged + report.missing > 0
                            && theme::enabled_button(
                                ui,
                                can_update,
                                text("Восстановить файлы", "Repair files"),
                            )
                            .clicked()
                        {
                            self.account.update(game, russian);
                        }
                    }
                    Err(error) => {
                        ui.label(error);
                    }
                }
            }
            if theme::enabled_button(
                ui,
                can_update,
                text("Проверить и обновить", "Verify and update"),
            )
            .clicked()
            {
                self.account.update(game, russian);
            }
            let compatibility = launch::status(game);
            ui.label(compatibility.label(russian));
            if let Some(session) = self.running.get(&game.id) {
                let seconds = session.elapsed().as_secs();
                ui.label(format!(
                    "{}: {}:{:02}",
                    text("В игре", "Playing"),
                    seconds / 60,
                    seconds % 60
                ));
            }
            if let Some(duration) = self.last_session.get(&game.id) {
                let seconds = duration.as_secs();
                ui.label(format!(
                    "{}: {}:{:02}",
                    text("Последний сеанс", "Last session"),
                    seconds / 60,
                    seconds % 60
                ));
            }
            let can_launch = !self.account.installing()
                && !self.running.contains_key(&game.id)
                && !self.account.cloud_running()
                && self.pending_launch.is_none()
                && game.install_dir.as_ref().is_some_and(|path| path.is_dir());
            let launch_label = if compatibility != launch::Status::Direct {
                text("Запустить через Steam", "Launch through Steam")
            } else {
                text("Запустить", "Launch")
            };
            if theme::enabled_button(ui, can_launch, launch_label).clicked() {
                if compatibility == launch::Status::Direct
                    && self.account.is_signed_in()
                    && game
                        .content
                        .as_ref()
                        .and_then(|app| app.cloud.as_ref())
                        .is_some()
                {
                    if self.account.cloud(game, cloud::Mode::Check) {
                        self.pending_launch = self
                            .account
                            .active_id()
                            .map(|owner| (game.id, owner, Preflight::Check));
                    }
                } else if compatibility == launch::Status::Direct {
                    self.start_direct(game, self.account.active_id());
                } else if let Err(error) = launch::start_steam(game.id) {
                    self.problem = Some(error);
                }
            }
            if let Some(owner) = self.account.active_id()
                && pending_cloud::exists(owner, game.id)
                && !self.running.contains_key(&game.id)
            {
                ui.label(text(
                    "Ожидается отправка сохранений в Steam Cloud",
                    "Save upload to Steam Cloud is pending",
                ));
                if theme::enabled_button(
                    ui,
                    self.account.is_signed_in()
                        && !self.account.cloud_running()
                        && self.pending_launch.is_none(),
                    text("Повторить отправку", "Retry upload"),
                )
                .clicked()
                {
                    if self.account.cloud(game, cloud::Mode::Upload) {
                        self.post_sync = Some((game.id, owner));
                    }
                }
            }
            if self.launch_fallback == Some(game.id)
                && theme::enabled_button(
                    ui,
                    can_launch,
                    text("Запустить через Steam", "Launch through Steam"),
                )
                .clicked()
            {
                if let Err(error) = launch::start_steam(game.id) {
                    self.problem = Some(error);
                } else {
                    self.launch_fallback = None;
                }
            }
            let can_remove = game.install_dir.is_some()
                && game.library_root.is_some()
                && self.remove_task.is_none()
                && !self.account.installing()
                && !self.running.contains_key(&game.id);
            if self.pending_remove == Some(game.id) {
                let ctx = ui.ctx().clone();
                egui::Window::new(text("Удалить игру", "Remove game"))
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .collapsible(false)
                    .resizable(false)
                    .show(&ctx, |ui| {
                        ui.label(text(
                            "Удалятся файлы игры, включая сохранения внутри её папки.",
                            "Game files, including saves inside its folder, will be deleted.",
                        ));
                        ui.separator();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::button(ui, text("Отмена", "Cancel")).clicked() {
                                self.pending_remove = None;
                            }
                            if theme::enabled_button(
                                ui,
                                can_remove,
                                text("Подтвердить удаление", "Confirm removal"),
                            )
                            .clicked()
                            {
                                let (sender, receiver) = channel();
                                let game = game.clone();
                                let repaint = ui.ctx().clone();
                                std::thread::spawn(move || {
                                    let _ = sender.send(install::remove(&game));
                                    repaint.request_repaint();
                                });
                                self.remove_task = Some(receiver);
                                self.pending_remove = None;
                            }
                        });
                    });
            } else if theme::enabled_button(
                ui,
                can_remove,
                text("Удалить с устройства", "Remove from device"),
            )
            .clicked()
            {
                self.pending_remove = Some(game.id);
            }
        } else {
            ui.separator();
            ui.label(text("Куда установить", "Install location"));
            egui::ComboBox::from_id_salt("install_library")
                .selected_text(self.install_target.as_ref().map_or_else(
                    || text("Выбери папку", "Choose a folder").to_owned(),
                    |path| path.display().to_string(),
                ))
                .show_ui(ui, |ui| {
                    for root in &self.roots {
                        ui.selectable_value(
                            &mut self.install_target,
                            Some(root.clone()),
                            root.display().to_string(),
                        );
                    }
                });
            if theme::button(ui, text("Добавить папку через обзор…", "Add a folder…")).clicked()
            {
                self.add_folder(ui.ctx());
            }
            let already_installed = self
                .installed
                .iter()
                .any(|installed| installed.id == game.id);
            if already_installed {
                ui.label(text(
                    "Уже установлена в другой библиотеке",
                    "Already installed in another library",
                ));
            }
            let ready = self.account.is_signed_in()
                && !self.account.installing()
                && game
                    .content
                    .as_ref()
                    .is_some_and(|app| !app.depots.is_empty())
                && self
                    .install_target
                    .as_ref()
                    .is_some_and(|path| library::valid_root(path))
                && !already_installed;
            if theme::enabled_button(ui, ready, text("Установить", "Install")).clicked() {
                if let Some(root) = &self.install_target {
                    self.account.install(game, root.clone(), russian);
                }
            }
        }
        if theme::button(ui, text("Открыть в браузере", "Open in browser")).clicked()
        {
            let url = format!("https://store.steampowered.com/app/{}/", game.id);
            if open::that_detached(url).is_err() {
                self.problem =
                    Some(text("Не удалось открыть браузер", "Could not open the browser").into());
            }
        }
        if !self.running.contains_key(&game.id)
            && !self.account.cloud_running()
            && self.pending_launch.is_none()
        {
            self.account.stats(game.id);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_sessions(ui.ctx());
        self.receive_scan();
        self.receive_remove(ui.ctx());
        self.receive_art(ui.ctx());
        if self.account.poll(ui.ctx()) {
            self.set_view(if self.account.has_library() {
                View::Library
            } else {
                View::Installed
            });
            if self.account.is_signed_in() {
                self.show_account = false;
            }
        }
        self.poll_cloud_launch();
        if self.favorite_owner != self.account.active_id() {
            self.favorite_owner = self.account.active_id();
            self.favorite_ids = self.favorite_owner.map(favorites::load).unwrap_or_default();
            self.refresh_visible();
        }
        if self.account.take_installed().is_some() {
            self.scan(ui.ctx());
            self.set_view(View::Installed);
        }

        let russian = self.russian;
        let text = |ru: &'static str, en: &'static str| if russian { ru } else { en };
        let menu_game = self.selected_game();
        let mut menu_action = None;
        CentralPanel::default().show(ui, |ui| {
            ui.scope(|ui| {
                let widgets = &mut ui.style_mut().visuals.widgets;
                widgets.inactive.bg_stroke = egui::Stroke::NONE;
                widgets.hovered.bg_stroke = egui::Stroke::NONE;
                widgets.active.bg_stroke = egui::Stroke::NONE;
                ui.horizontal(|ui| {
                ui.menu_button(text("Файл", "File"), |ui| {
                    if theme::menu_item(ui, text("Добавить библиотеку…", "Add library…")).clicked() {
                        self.add_folder(ui.ctx());
                        ui.close();
                    }
                    if theme::menu_item(ui, text("Обновить список", "Refresh list")).clicked() {
                        self.scan(ui.ctx());
                        ui.close();
                    }
                    if theme::menu_item(ui, text("Настройки", "Settings")).clicked() {
                        self.show_settings = true;
                        ui.close();
                    }
                    if theme::menu_item(ui, text("Выход", "Exit")).clicked() {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button(text("Вид", "View"), |ui| {
                    if theme::enabled_menu_item(ui, self.account.has_library(), text("Библиотека Steam", "Steam library")).clicked() {
                        self.set_view(View::Library);
                        ui.close();
                    }
                    if theme::menu_item(ui, text("Установленные", "Installed")).clicked() {
                        self.set_view(View::Installed);
                        ui.close();
                    }
                    if theme::menu_item(ui, format!("{} {}", if self.favorites_only { "✓" } else { " " }, text("Только избранное", "Favorites only"))).clicked() {
                        self.favorites_only = !self.favorites_only;
                        self.refresh_visible();
                    }
                    ui.separator();
                    if theme::menu_item(ui, format!("{} {}", if self.sort_order == SortOrder::Name { "✓" } else { " " }, text("По названию", "Sort by title"))).clicked() {
                        self.sort_order = SortOrder::Name;
                        self.refresh_visible();
                    }
                    if theme::menu_item(ui, format!("{} {}", if self.sort_order == SortOrder::Playtime { "✓" } else { " " }, text("По времени игры", "Sort by playtime"))).clicked() {
                        self.sort_order = SortOrder::Playtime;
                        self.refresh_visible();
                    }
                });
                ui.menu_button(text("Игры", "Games"), |ui| {
                    for action in [GameAction::Play, GameAction::Install, GameAction::Update,
                        GameAction::Verify, GameAction::Remove] {
                        let enabled = menu_game.as_ref().is_some_and(|game| self.can_action(action, game));
                        if theme::enabled_menu_item(ui, enabled, action.label(russian)).clicked() {
                            menu_action = Some(action);
                            ui.close();
                        }
                    }
                });
                ui.menu_button(text("Аккаунт", "Account"), |ui| {
                    ui.menu_button(text("Сохранённые аккаунты", "Saved accounts"), |ui| {
                        let accounts = self.account.saved_sign_ins().to_vec();
                        if accounts.is_empty() {
                            ui.label(text("Нет сохранённых входов", "No saved sign-ins"));
                        }
                        for (id, name) in accounts {
                            if theme::enabled_menu_item(ui, !self.account.installing() && !self.account.cloud_running(), name).clicked() {
                                self.account.select_saved(id, ui.ctx());
                                self.show_account = true;
                                ui.close();
                            }
                        }
                        ui.separator();
                        if theme::enabled_menu_item(ui, self.account.is_signed_in(), text("Выйти из аккаунта", "Sign out")).clicked() {
                            self.account.sign_out();
                            self.show_account = false;
                            ui.close();
                        }
                    });
                    ui.menu_button(text("Добавить аккаунт", "Add account"), |ui| {
                        let ready = !self.account.installing() && !self.account.cloud_running();
                        if theme::enabled_menu_item(ui, ready, text("Войти по QR", "Sign in with QR")).clicked() {
                            self.account.add_account_qr(ui.ctx());
                            self.show_account = true;
                            ui.close();
                        }
                        if theme::enabled_menu_item(ui, ready, text("Логин и пароль…", "Login and password…")).clicked() {
                            self.account.other_sign_in();
                            self.show_account = true;
                            ui.close();
                        }
                    });
                });
                ui.menu_button(text("Справка", "Help"), |ui| {
                    if theme::menu_item(ui, text("Совместимость игр", "Game compatibility")).clicked() {
                        self.show_compat = true;
                        ui.close();
                    }
                    if theme::menu_item(ui, text("О программе", "About")).clicked() {
                        self.show_about = true;
                        ui.close();
                    }
                });
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                for action in [GameAction::Play, GameAction::Install, GameAction::Update,
                    GameAction::Remove] {
                    let enabled = menu_game.as_ref().is_some_and(|game| self.can_action(action, game));
                    if theme::toolbar_button(ui, action.label(russian), action.icon(), enabled).clicked() {
                        menu_action = Some(action);
                    }
                }
                if theme::toolbar_button(ui, text("Настройки", "Settings"), theme::Icon::Settings, true).clicked() {
                    self.show_settings = true;
                }
            });
            if let (Some(action), Some(game)) = (menu_action, &menu_game) {
                self.perform_action(action, game);
            }
            ui.separator();
            if self.show_account {
                let mut open = true;
                egui::Window::new(text("Аккаунт Steam", "Steam account")).open(&mut open).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).collapsible(false).show(ui.ctx(), |ui| {
                    self.account.ui(ui, russian);
                });
                self.show_account = open;
            }
            if self.account.installing() {
                let ctx = ui.ctx().clone();
                egui::Window::new(text("Ход загрузки", "Download progress"))
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .collapsible(false).resizable(false).show(&ctx, |ui| {
                        self.account.install_ui(ui, russian);
                    });
            } else {
                self.account.install_ui(ui, russian);
            }
            ui.horizontal(|ui| {
                if theme::tab(ui, text("Библиотека Steam", "Steam library"),
                    self.view == View::Library, self.account.has_library()).clicked() {
                    self.set_view(View::Library);
                }
                if theme::tab(ui, text("Установленные", "Installed"),
                    self.view == View::Installed, true).clicked() {
                    self.set_view(View::Installed);
                }
                theme::search_row(ui, |ui| {
                    let width = (ui.available_width() - 190.0).clamp(120.0, 300.0);
                    let search = ui.add(TextEdit::singleline(&mut self.query)
                        .hint_text(text("Название или AppID", "Title or AppID")).desired_width(width));
                    if search.changed() { self.refresh_visible(); }
                    ui.label(text("Поиск:", "Search:"));
                    if ui.checkbox(&mut self.favorites_only, text("Только избранное", "Favorites only")).changed() {
                        self.refresh_visible();
                    }
                });
            });
            if self.show_settings {
                let mut open = true;
                egui::Window::new(text("Настройки", "Settings")).open(&mut open).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).collapsible(false).show(ui.ctx(), |ui| {
                    let mut show_art = self.show_art;
                    if ui.checkbox(&mut show_art, text("Показывать обложки", "Show capsules")).changed() {
                        self.set_show_art(show_art);
                    }
                    ui.separator();
                    self.folders_ui(ui);
                });
                self.show_settings = open;
            }
            if self.show_about {
                let mut open = true;
                egui::Window::new(text("О программе", "About")).open(&mut open).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).collapsible(false).show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        ui.image((self.icons.large(theme::Icon::Properties).id(), egui::vec2(32.0, 32.0)));
                        ui.vertical(|ui| {
                            ui.label(format!("SteamUltraLite {}", env!("CARGO_PKG_VERSION")));
                            ui.label(text("Неофициальный клиент Steam", "Unofficial Steam client"));
                        });
                    });
                });
                self.show_about = open;
            }
            if self.show_compat {
                let mut open = true;
                egui::Window::new(text("Совместимость игр", "Game compatibility")).open(&mut open).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).collapsible(false).show(ui.ctx(), |ui| {
                    ui.label(text("Прямой запуск доступен только для проверенных игр и BuildID. Остальные запускаются через официальный Steam.",
                        "Direct launch is limited to verified games and BuildIDs. Others launch through official Steam."));
                });
                self.show_compat = open;
            }
            if let Some(problem) = self.problem.clone() {
                let mut open = true;
                let mut dismiss = false;
                egui::Window::new(text("Сообщение", "Message")).open(&mut open)
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .collapsible(false).resizable(false).show(ui.ctx(), |ui| {
                        ui.label(problem);
                        ui.separator();
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            dismiss = theme::button(ui, text("ОК", "OK")).clicked();
                        });
                    });
                if !open || dismiss { self.problem = None; }
            }
            ui.separator();
            theme::sunken(ui, |ui| {
            ui.columns(2, |columns| {
                let left = &mut columns[0];
                let owned_times = self.account.games();
                let has_size = self.games().iter().any(|game| game.size_on_disk.is_some());
                left.horizontal(|ui| {
                    ui.label(text("Название", "Title"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_sized([68.0, 20.0], egui::Label::new(text("Время", "Playtime")));
                        if has_size {
                            ui.add_sized([68.0, 20.0], egui::Label::new(text("Размер", "Size")));
                        }
                        ui.add_sized([48.0, 20.0], egui::Label::new(text("Статус", "Status")));
                    });
                });
                left.separator();
                if self.view == View::Installed && self.scan.is_some() {
                    left.label(text("Чтение библиотеки…", "Reading library…"));
                } else if self.visible.is_empty() {
                    left.label(text("Игры не найдены", "No games found"));
                } else {
                    let mut picked = None;
                    let mut menu_problem = None;
                    let games = self.games();
                    let installed = &self.installed;
                    let table_width = left.available_width();
                    let title_width = (table_width - 48.0 - 68.0 - if has_size { 68.0 } else { 0.0 } - 16.0).max(80.0);
                    ScrollArea::vertical().id_salt(self.view == View::Library).max_height((left.available_height() - 28.0).max(80.0)).show_rows(left, theme::TABLE_ROW_HEIGHT, self.visible.len(), |ui, range| {
                        for index in range {
                            let game = &games[self.visible[index]];
                            let selected = self.selected == Some(game.id);
                            let background = ui.painter().add(egui::Shape::Noop);
                            let row_ui = ui.horizontal(|ui| {
                                if selected { ui.visuals_mut().override_text_color = Some(theme::WHITE); }
                                let (name_rect, row) = ui.allocate_exact_size(
                                    egui::vec2(title_width, 20.0), egui::Sense::click());
                                let clip = egui::Rect::from_min_max(
                                    egui::pos2(name_rect.left() + 4.0, name_rect.top()),
                                    egui::pos2(name_rect.right() - 4.0, name_rect.bottom()));
                                ui.painter().with_clip_rect(clip).text(
                                    egui::pos2(name_rect.left() + 4.0, name_rect.center().y),
                                    egui::Align2::LEFT_CENTER, &game.name,
                                    egui::FontId::proportional(13.0),
                                    if selected { theme::WHITE } else { theme::DARK });
                                if row.clicked() { picked = Some(game.id); }
                                row.context_menu(|ui| {
                                    if theme::button(ui, text("Открыть в браузере", "Open in browser")).clicked() {
                                        if let Err(error) = open::that_detached(format!("https://store.steampowered.com/app/{}/", game.id)) {
                                            menu_problem = Some(error.to_string());
                                        }
                                        ui.close();
                                    }
                                    if let Some(path) = &game.install_dir {
                                        if theme::button(ui, text("Открыть папку", "Open folder")).clicked() {
                                            if let Err(error) = open::that_detached(path) {
                                                menu_problem = Some(error.to_string());
                                            }
                                            ui.close();
                                        }
                                    }
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        let minutes = game.playtime_minutes.or_else(|| owned_times.iter()
                                            .find(|owned| owned.id == game.id).and_then(|owned| owned.playtime_minutes));
                                        let time = minutes.map_or_else(|| "—".to_owned(), |value| format!("{}:{:02}", value / 60, value % 60));
                                        ui.add_sized([68.0, 20.0], egui::Label::new(time));
                                    if has_size {
                                        let size = game.size_on_disk.or_else(|| installed.iter()
                                            .find(|item| item.id == game.id).and_then(|item| item.size_on_disk));
                                        let size = size.map_or_else(|| "—".to_owned(), |bytes| {
                                            if bytes < 1_048_576 { "<1 МиБ".to_owned() } else { format!("{} МиБ", bytes / 1_048_576) }
                                        });
                                        ui.add_sized([68.0, 20.0], egui::Label::new(size));
                                    }
                                    let status = if installed.iter().any(|item| item.id == game.id) {
                                        text("Уст.", "Installed")
                                    } else { "—" };
                                    ui.add_sized([48.0, 20.0], egui::Label::new(status));
                                });
                            });
                            if selected {
                                let rect = egui::Rect::from_min_size(row_ui.response.rect.min,
                                    egui::vec2(table_width, row_ui.response.rect.height()));
                                ui.painter().set(background, egui::Shape::rect_filled(rect, 0.0, theme::NAVY));
                            }
                        }
                    });
                    if let Some(id) = picked {
                        self.selected = Some(id);
                    }
                    if let Some(error) = menu_problem { self.problem = Some(error); }
                }
                columns[1].separator();
                if let Some(game) = self.selected_game() {
                    ScrollArea::vertical().id_salt("game_details").max_height((columns[1].available_height() - 28.0).max(80.0)).show(&mut columns[1], |ui| {
                        self.details_ui(ui, &game);
                    });
                } else {
                    columns[1].label(text("Выбери игру слева", "Select a game on the left"));
                }
            });
            });
            ui.separator();
            ui.label(format!("{}: {}  ·  {}: {}  ·  {}",
                text("Игр", "Games"), self.games().len(),
                text("Установлено", "Installed"), self.installed.len(),
                if self.account.is_signed_in() { text("В сети", "Online") } else { text("Не в сети", "Offline") }));
        });
    }
}

fn roots_file() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("SteamUltraLite")
            .join("libraries.json"),
    )
}

fn art_setting_path() -> PathBuf {
    store::config_dir().join("show-art.json")
}

fn load_show_art() -> bool {
    std::fs::read(art_setting_path())
        .ok()
        .filter(|bytes| bytes.len() <= 5)
        .and_then(|bytes| serde_json::from_slice::<bool>(&bytes).ok())
        .unwrap_or(true)
}

fn save_show_art(enabled: bool) -> std::io::Result<()> {
    store::write_private(
        &art_setting_path(),
        if enabled { b"true" } else { b"false" },
    )
}

fn load_roots() -> Vec<PathBuf> {
    if let Some(path) = roots_file() {
        if let Ok(bytes) = std::fs::read(&path) {
            if bytes.len() <= 16 * 1024 {
                if let Ok(saved) = serde_json::from_slice::<Vec<PathBuf>>(&bytes) {
                    return saved
                        .into_iter()
                        .filter(|path| library::configured_root(path))
                        .collect();
                }
            }
        }
    }
    library::default_root().into_iter().collect()
}

fn save_roots(roots: &[PathBuf]) {
    let Some(path) = roots_file() else { return };
    if let Ok(bytes) = serde_json::to_vec(roots) {
        let _ = store::write_private(&path, &bytes);
    }
}

fn main() -> eframe::Result {
    let _instance = match single_instance::acquire(TITLE) {
        Ok(Some(guard)) => guard,
        Ok(None) => return Ok(()),
        Err(error) => {
            eprintln!("Could not guard application instance: {error}");
            return Ok(());
        }
    };
    eframe::run_native(
        TITLE,
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1120.0, 760.0])
                .with_min_inner_size([720.0, 420.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playtime_sort_keeps_favorites_first() {
        let mut app = App::new(&egui::Context::default());
        let mut slow = Game::new(1, "Slow");
        slow.playtime_minutes = Some(2);
        let mut fast = Game::new(2, "Fast");
        fast.playtime_minutes = Some(90);
        app.installed = vec![slow, fast];
        app.sort_order = SortOrder::Playtime;
        app.refresh_visible();
        assert_eq!(app.visible, vec![1, 0]);
        app.favorite_ids.insert(1);
        app.refresh_visible();
        assert_eq!(app.visible, vec![0, 1]);
    }

    #[test]
    fn toolbar_disables_actions_without_a_safe_target() {
        let app = App::new(&egui::Context::default());
        let game = Game::new(999_999, "Missing");
        assert!(!app.can_action(GameAction::Play, &game));
        assert!(!app.can_action(GameAction::Install, &game));
        assert!(!app.can_action(GameAction::Remove, &game));
    }

    #[test]
    fn searches_only_the_selected_library() {
        let installed = [Game::new(15, "Local game")];
        let owned = [Game::new(19, "Account game"), Game::new(15, "Steam name")];
        assert_eq!(
            library::matches(View::Library.games(&installed, &owned), "account"),
            [0]
        );
        assert!(library::matches(View::Installed.games(&installed, &owned), "19").is_empty());
        assert_eq!(
            library::matches(View::Installed.games(&installed, &owned), "local"),
            [0]
        );
        assert!(library::matches(View::Library.games(&installed, &owned), "local").is_empty());
    }
}
