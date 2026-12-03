use crate::theme;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage, TextureHandle};
use net::{Connection, Packet, emsg, eresult};
use proto::*;
use tokio::sync::{mpsc, oneshot};
use zeroize::{Zeroize, Zeroizing};

use crate::{
    cache, catalog, cloud, download, install,
    library::{self, Game},
    operations, store, verify,
};

const SERVICE: &str = "dev.SteamUltraLite";
const DEVICE: &str = "SteamUltraLite";
const PROTOCOL_VERSION: u32 = 65580;
const OS_TYPE_WIN11: u32 = 20;
const DEADLINE: Duration = Duration::from_secs(30);

enum Mode {
    Qr {
        remember: bool,
    },
    Saved(u64),
    Password {
        name: String,
        password: Zeroizing<String>,
        remember: bool,
    },
}

impl Mode {
    fn remembers(&self) -> bool {
        matches!(
            self,
            Self::Saved(_) | Self::Qr { remember: true } | Self::Password { remember: true, .. }
        )
    }
}

#[derive(Clone, Copy)]
enum Failure {
    Connect,
    Confirm,
    Logon,
    Library,
    Credentials,
    Disconnected,
}

type SessionResult<T = ()> = Result<T, Failure>;

enum Event {
    Qr(ColorImage),
    Authorizing,
    Guard(auth::Guard),
    GuardRejected,
    CacheFailed,
    Loading,
    Library(Vec<Game>, mpsc::UnboundedSender<Command>, u64, String),
    Preview(Vec<Game>, u64, String),
    Stats(u32, Option<(u32, u32)>),
    Installed(u32, Result<depot::Report, String>),
    Verified(u32, Result<verify::Report, String>),
    CloudReport(model::CloudReport),
    Finished(SessionResult),
}

enum Command {
    Install {
        app: model::OwnedApp,
        library: PathBuf,
        update_dir: Option<PathBuf>,
        russian: bool,
        progress: Arc<depot::Progress>,
    },
    Verify {
        app: model::OwnedApp,
        library: PathBuf,
        dir: PathBuf,
    },
    Cloud {
        app_id: u32,
        install_dir: PathBuf,
        config: model::CloudConfig,
        mode: cloud::Mode,
        keep_local: Vec<String>,
        keep_cloud: Vec<String>,
    },
    Stats(u32),
}

enum State {
    SignedOut,
    Connecting,
    Authorizing,
    Qr(TextureHandle),
    Guard(auth::Guard),
    Loading,
    SignedIn,
    Offline,
    Reconnecting,
    Reauth,
    Closing,
    Failed(Failure),
}

pub struct Account {
    games: Vec<Game>,
    state: State,
    remember: bool,
    login_name: String,
    login_password: String,
    guard_code: String,
    guard_error: bool,
    code_sender: Option<mpsc::UnboundedSender<String>>,
    saved_accounts: Vec<(u64, String)>,
    active_id: Option<u64>,
    active_name: Option<String>,
    cached_at: Option<u64>,
    cache_loaded: bool,
    cache_error: bool,
    retry_at: Option<Instant>,
    retry_attempt: u32,
    next: Option<Mode>,
    worker: Option<(Receiver<Event>, Option<oneshot::Sender<bool>>)>,
    commands: Option<mpsc::UnboundedSender<Command>>,
    progress: Option<Arc<depot::Progress>>,
    install_id: Option<u32>,
    install_result: Option<String>,
    installed_id: Option<u32>,
    install_russian: bool,
    install_is_update: bool,
    pending_op: Option<operations::Pending>,
    verify_id: Option<u32>,
    verify_report_id: Option<u32>,
    verify_report: Option<Result<verify::Report, String>>,
    cloud_id: Option<u32>,
    cloud_report: Option<model::CloudReport>,
    stats_id: Option<u32>,
    stats_requested: HashSet<u32>,
}

impl Default for Account {
    fn default() -> Self {
        Self {
            games: Vec::new(),
            state: State::SignedOut,
            remember: false,
            login_name: String::new(),
            login_password: String::new(),
            guard_code: String::new(),
            guard_error: false,
            code_sender: None,
            saved_accounts: saved_accounts(),
            active_id: None,
            active_name: None,
            cached_at: None,
            cache_loaded: false,
            cache_error: false,
            retry_at: None,
            retry_attempt: 0,
            next: None,
            worker: None,
            commands: None,
            progress: None,
            install_id: None,
            install_result: None,
            installed_id: None,
            install_russian: false,
            install_is_update: false,
            pending_op: None,
            verify_id: None,
            verify_report_id: None,
            verify_report: None,
            cloud_id: None,
            cloud_report: None,
            stats_id: None,
            stats_requested: HashSet::new(),
        }
    }
}

impl Account {
    fn start(&mut self, mode: Mode, ctx: &egui::Context) {
        self.login_password.zeroize();
        self.stats_id = None;
        self.stats_requested.clear();
        self.retry_at = None;
        self.cache_error = false;
        if let Mode::Saved(id) = &mode {
            if self.active_id != Some(*id) {
                self.games.clear();
                self.cached_at = None;
            }
            self.active_id = Some(*id);
            self.pending_op = operations::load(*id);
            self.active_name = self
                .saved_accounts
                .iter()
                .find(|(saved, _)| saved == id)
                .map(|(_, name)| name.clone());
            if let Some((games, synced_at)) = cache::load(*id) {
                self.games = games;
                self.cached_at = Some(synced_at);
                self.cache_loaded = true;
            }
        } else {
            self.games.clear();
            self.active_id = None;
            self.pending_op = None;
            self.active_name = None;
            self.cached_at = None;
        }
        let (updates, receiver) = channel();
        let (stop, cancelled) = oneshot::channel();
        let (code_sender, codes) = mpsc::unbounded_channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let status = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Failure::Connect)
                .and_then(|runtime| {
                    runtime.block_on(run(mode, codes, cancelled, &updates, &repaint))
                });
            emit(&updates, &repaint, Event::Finished(status));
        });

        self.worker = Some((receiver, Some(stop)));
        self.code_sender = Some(code_sender);
        self.guard_code.zeroize();
        self.guard_error = false;
        self.state = State::Connecting;
    }

    fn stop(&mut self, forget: bool) {
        self.retry_at = None;
        if let Some((_, stop)) = &mut self.worker
            && let Some(stop) = stop.take()
        {
            let _ = stop.send(forget);
        }
        self.state = State::Closing;
    }

    pub fn saved_sign_ins(&self) -> &[(u64, String)] {
        &self.saved_accounts
    }

    pub fn select_saved(&mut self, id: u64, ctx: &egui::Context) {
        if !self.saved_accounts.iter().any(|(saved, _)| *saved == id)
            || self.installing()
            || self.cloud_running()
        {
            return;
        }
        let mode = Mode::Saved(id);
        if self.is_signed_in() {
            self.next = Some(mode);
            self.stop(false);
        } else if self.is_waiting_for_sign_in() {
            self.start(mode, ctx);
        }
    }

    pub fn add_account_qr(&mut self, ctx: &egui::Context) {
        if self.installing() || self.cloud_running() {
            return;
        }
        let mode = Mode::Qr { remember: true };
        if self.is_signed_in() {
            self.next = Some(mode);
            self.stop(false);
        } else if self.is_waiting_for_sign_in() {
            self.start(mode, ctx);
        }
    }

    pub fn other_sign_in(&mut self) {
        if self.is_signed_in() && !self.installing() && !self.cloud_running() {
            self.stop(false);
        }
    }

    pub fn sign_out(&mut self) {
        if self.is_signed_in() {
            self.stop(true);
        }
    }

    pub fn is_waiting_for_sign_in(&self) -> bool {
        matches!(
            self.state,
            State::SignedOut | State::Failed(_) | State::Offline | State::Reauth
        )
    }

    pub fn is_signed_in(&self) -> bool {
        matches!(self.state, State::SignedIn)
    }

    pub fn has_library(&self) -> bool {
        self.is_signed_in() || !self.games.is_empty()
    }

    pub fn active_id(&self) -> Option<u64> {
        self.active_id
    }

    pub fn games(&self) -> &[Game] {
        &self.games
    }

    pub fn stats(&mut self, id: u32) {
        if !self.is_signed_in()
            || self.stats_id.is_some()
            || self.stats_requested.contains(&id)
            || !self.games.iter().any(|game| game.id == id)
        {
            return;
        }
        if self
            .commands
            .as_ref()
            .is_some_and(|commands| commands.send(Command::Stats(id)).is_ok())
        {
            self.stats_id = Some(id);
            self.stats_requested.insert(id);
        }
    }

    pub fn install(&mut self, game: &Game, library: PathBuf, russian: bool) {
        self.start_download(game, library, None, russian);
    }

    pub fn update(&mut self, game: &Game, russian: bool) {
        let (Some(library), Some(dir)) = (&game.library_root, &game.install_dir) else {
            return;
        };
        self.start_download(game, library.clone(), Some(dir.clone()), russian);
    }

    fn start_download(
        &mut self,
        game: &Game,
        library: PathBuf,
        update_dir: Option<PathBuf>,
        russian: bool,
    ) {
        let Some(app) = game.content.clone() else {
            return;
        };
        let Some(owner) = self.active_id else { return };
        let Some(commands) = &self.commands else {
            return;
        };
        if self.progress.is_some() || self.verify_id.is_some() {
            return;
        }
        if self.pending_op.as_ref().is_some_and(|pending| {
            pending.app_id != game.id
                || pending.library != library
                || pending.update_dir != update_dir
        }) {
            self.install_result = Some("Finish or forget the previous download first".into());
            return;
        }
        let folder = if let Some(dir) = &update_dir {
            dir.file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
        } else {
            download::install_folder_name(&app).ok()
        };
        let Some(item) = folder.and_then(|folder| {
            operations::Pending::new(owner, game.id, library.clone(), update_dir.clone(), folder)
        }) else {
            self.install_result = Some("Invalid download folder".into());
            return;
        };
        if operations::save(&item).is_err() {
            self.install_result = Some("Could not save download state".into());
            return;
        }
        let progress = Arc::new(depot::Progress::default());
        progress.concurrency.store(4, Ordering::Relaxed);
        let is_update = update_dir.is_some();
        if commands
            .send(Command::Install {
                app,
                library,
                update_dir,
                russian,
                progress: progress.clone(),
            })
            .is_ok()
        {
            self.install_russian = russian;
            self.install_is_update = is_update;
            self.install_id = Some(game.id);
            self.install_result = None;
            self.verify_report_id = None;
            self.verify_report = None;
            self.progress = Some(progress);
            self.pending_op = Some(item);
        }
    }

    pub fn take_installed(&mut self) -> Option<u32> {
        self.installed_id.take()
    }

    pub fn installing(&self) -> bool {
        self.progress.is_some()
    }

    pub fn verify(&mut self, game: &Game) {
        let (Some(app), Some(library), Some(dir), Some(commands)) = (
            &game.content,
            &game.library_root,
            &game.install_dir,
            &self.commands,
        ) else {
            return;
        };
        if self.progress.is_some() || self.verify_id.is_some() || self.cloud_id.is_some() {
            return;
        }
        if commands
            .send(Command::Verify {
                app: app.clone(),
                library: library.clone(),
                dir: dir.clone(),
            })
            .is_ok()
        {
            self.verify_id = Some(game.id);
            self.verify_report_id = None;
            self.verify_report = None;
        }
    }

    pub fn verifying(&self) -> bool {
        self.verify_id.is_some()
    }

    pub fn verify_report(&self, id: u32) -> Option<&Result<verify::Report, String>> {
        self.verify_report
            .as_ref()
            .filter(|_| self.verify_report_id == Some(id) && self.verify_id.is_none())
    }

    pub fn cloud(&mut self, game: &Game, mode: cloud::Mode) -> bool {
        self.cloud_resolve(game, mode, Vec::new(), Vec::new())
    }

    pub fn cloud_resolve(
        &mut self,
        game: &Game,
        mode: cloud::Mode,
        keep_local: Vec<String>,
        keep_cloud: Vec<String>,
    ) -> bool {
        if !matches!(crate::steam_process::running(), Ok(false)) {
            self.cloud_report = Some(model::CloudReport {
                app_id: game.id,
                errors: vec![(
                    String::new(),
                    "Close official Steam before using UltraLite Cloud".into(),
                )],
                ..Default::default()
            });
            return false;
        }
        let Some(config) = game.content.as_ref().and_then(|app| app.cloud.clone()) else {
            return false;
        };
        let Some(install_dir) = game.install_dir.clone() else {
            return false;
        };
        let Some(commands) = &self.commands else {
            return false;
        };
        if self.cloud_id.is_some() || self.verify_id.is_some() || self.progress.is_some() {
            return false;
        }
        if commands
            .send(Command::Cloud {
                app_id: game.id,
                install_dir,
                config,
                mode,
                keep_local,
                keep_cloud,
            })
            .is_ok()
        {
            self.cloud_id = Some(game.id);
            self.cloud_report = None;
            true
        } else {
            false
        }
    }

    pub fn cloud_local_path(&self, game: &Game, name: &str) -> Option<PathBuf> {
        let target = cloud::Target {
            app_id: game.id,
            steam_id: self.active_id?,
            install_dir: game.install_dir.clone()?,
            steam_root: local::find_steam_root(),
            config: game.content.as_ref()?.cloud.clone(),
            cell_id: 0,
        };
        target.local_path(name)
    }

    pub fn cloud_backups_dir(&self, game: &Game) -> Option<PathBuf> {
        Some(cloud::backups_dir(&cloud::Target {
            app_id: game.id,
            steam_id: self.active_id?,
            install_dir: game.install_dir.clone()?,
            steam_root: None,
            config: None,
            cell_id: 0,
        }))
    }

    pub fn cloud_running(&self) -> bool {
        self.cloud_id.is_some()
    }

    pub fn cloud_report(&self, id: u32) -> Option<&model::CloudReport> {
        self.cloud_report
            .as_ref()
            .filter(|report| report.app_id == id)
    }

    pub fn install_ui(&mut self, ui: &mut egui::Ui, russian: bool) {
        if let Some(progress) = &self.progress {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
            let id = self.install_id.unwrap_or(0);
            let done = progress.downloaded.load(Ordering::Relaxed);
            let total = progress.download_total.load(Ordering::Relaxed);
            ui.label(if russian {
                format!("Загрузка {id}: {done}/{total} байт")
            } else {
                format!("Download {id}: {done}/{total} bytes")
            });
            if total > 0 {
                ui.add(egui::ProgressBar::new(
                    (done as f32 / total as f32).clamp(0.0, 1.0),
                ));
            }
            let paused = progress.paused.load(Ordering::Relaxed);
            if theme::button(
                ui,
                if paused {
                    if russian {
                        "Продолжить"
                    } else {
                        "Resume"
                    }
                } else if russian {
                    "Пауза"
                } else {
                    "Pause"
                },
            )
            .clicked()
            {
                progress.paused.store(!paused, Ordering::Relaxed);
            }
            if theme::button(
                ui,
                if russian {
                    "Отменить загрузку"
                } else {
                    "Cancel download"
                },
            )
            .clicked()
            {
                progress.cancel.store(true, Ordering::Relaxed);
            }
        }
        if let Some(message) = &self.install_result {
            ui.label(message);
        }
        if let Some(item) = self.pending_op.clone() {
            ui.label(if russian {
                format!("Незавершённая загрузка: {}", item.app_id)
            } else {
                format!("Unfinished download: {}", item.app_id)
            });
            let can_resume = self.is_signed_in()
                && self.progress.is_none()
                && self.games.iter().any(|game| game.id == item.app_id)
                && library::valid_root(&item.library);
            if theme::enabled_button(
                ui,
                can_resume,
                if russian {
                    "Продолжить загрузку"
                } else {
                    "Resume download"
                },
            )
            .clicked()
            {
                if let Some(game) = self
                    .games
                    .iter()
                    .find(|game| game.id == item.app_id)
                    .cloned()
                {
                    let current = game
                        .content
                        .as_ref()
                        .and_then(|app| download::install_folder_name(app).ok());
                    if item.update_dir.is_some() || current.as_deref() == Some(item.folder.as_str())
                    {
                        self.start_download(&game, item.library, item.update_dir, russian);
                    } else {
                        self.install_result = Some("Game folder changed; resume refused".into());
                    }
                }
            }
            if self.progress.is_none()
                && theme::button(
                    ui,
                    if russian {
                        "Забыть загрузку"
                    } else {
                        "Forget download"
                    },
                )
                .clicked()
            {
                if operations::clear(item.steam_id).is_ok() {
                    self.pending_op = None;
                } else {
                    self.install_result = Some("Could not clear download state".into());
                }
            }
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        if self.cache_loaded {
            self.cache_loaded = false;
            return true;
        }
        let Some((updates, _)) = &self.worker else {
            if let (Some(at), Some(id)) = (self.retry_at, self.active_id)
                && Instant::now() >= at
            {
                self.start(Mode::Saved(id), ctx);
                self.state = State::Reconnecting;
            }
            return false;
        };
        let mut changed = false;
        loop {
            let event = match updates.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Empty) => return changed,
                Err(TryRecvError::Disconnected) => Event::Finished(Err(Failure::Disconnected)),
            };
            match event {
                Event::Finished(result) => {
                    changed = true;
                    let closing = matches!(self.state, State::Closing);
                    self.code_sender = None;
                    self.guard_code.zeroize();
                    self.commands = None;
                    self.progress = None;
                    self.install_id = None;
                    self.cloud_id = None;
                    self.cloud_report = None;
                    self.stats_id = None;
                    self.stats_requested.clear();
                    self.verify_id = None;
                    self.verify_report_id = None;
                    self.verify_report = None;
                    self.worker = None;
                    self.saved_accounts = saved_accounts();
                    if closing || matches!(result, Ok(())) {
                        self.games.clear();
                        self.active_id = None;
                        self.active_name = None;
                        self.cached_at = None;
                        self.retry_at = None;
                        self.retry_attempt = 0;
                        self.pending_op = None;
                        self.state = State::SignedOut;
                    } else if let Some(id) = self.active_id {
                        if let Some((games, synced_at)) = cache::load(id) {
                            self.games = games;
                            self.cached_at = Some(synced_at);
                        }
                        let error = result.err().unwrap_or(Failure::Disconnected);
                        if matches!(
                            error,
                            Failure::Connect | Failure::Disconnected | Failure::Library
                        ) && self.saved_accounts.iter().any(|(saved, _)| *saved == id)
                        {
                            self.retry_attempt = self.retry_attempt.saturating_add(1);
                            let delay = retry_delay(self.retry_attempt);
                            self.retry_at = Some(Instant::now() + delay);
                            ctx.request_repaint_after(delay);
                            self.state = State::Offline;
                        } else {
                            self.retry_at = None;
                            self.state = State::Reauth;
                        }
                    } else {
                        self.state = State::Failed(result.err().unwrap_or(Failure::Disconnected));
                    }
                    if let Some(mode) = self.next.take() {
                        self.start(mode, ctx);
                    }
                    return changed;
                }
                _ if matches!(self.state, State::Closing) => {}
                Event::Qr(image) => {
                    self.state = State::Qr(ctx.load_texture(
                        "Steam Guard",
                        image,
                        egui::TextureOptions::NEAREST,
                    ))
                }
                Event::Authorizing => self.state = State::Authorizing,
                Event::Guard(guard) => self.state = State::Guard(guard),
                Event::GuardRejected => self.guard_error = true,
                Event::CacheFailed => self.cache_error = true,
                Event::Loading => self.state = State::Loading,
                Event::Installed(id, result) => {
                    let clear_pending = result.is_ok()
                        || result
                            .as_ref()
                            .err()
                            .is_some_and(|error| error == "cancelled");
                    self.progress = None;
                    self.install_id = None;
                    self.install_result = Some(match result {
                        Ok(report) => {
                            self.installed_id = Some(id);
                            if self.install_is_update {
                                if report.downloaded_bytes == 0 && report.files == report.skipped {
                                    if self.install_russian {
                                        "Файлы актуальны"
                                    } else {
                                        "Files are current"
                                    }
                                    .into()
                                } else if self.install_russian {
                                    "Проверка и обновление завершены".into()
                                } else {
                                    "Verification and update complete".into()
                                }
                            } else if self.install_russian {
                                "Установка завершена".into()
                            } else {
                                "Installation complete".into()
                            }
                        }
                        Err(error) => {
                            if self.install_russian {
                                format!("Установка не завершена: {error}")
                            } else {
                                format!("Install incomplete: {error}")
                            }
                        }
                    });
                    if clear_pending && let Some(owner) = self.active_id {
                        if operations::clear(owner).is_ok() {
                            self.pending_op = None;
                        }
                    }
                }
                Event::Verified(id, result) => {
                    self.verify_id = None;
                    self.verify_report_id = Some(id);
                    self.verify_report = Some(result);
                }
                Event::CloudReport(report) => {
                    self.cloud_id = None;
                    self.cloud_report = Some(report);
                }
                Event::Library(games, commands, steam_id, name) => {
                    self.code_sender = None;
                    self.commands = Some(commands);
                    self.games = games;
                    self.active_id = Some(steam_id);
                    self.active_name = Some(name);
                    self.cached_at = None;
                    self.retry_attempt = 0;
                    self.retry_at = None;
                    self.saved_accounts = saved_accounts();
                    self.pending_op = operations::load(steam_id);
                    self.state = State::SignedIn;
                    changed = true;
                }
                Event::Preview(games, steam_id, name) => {
                    if self.games.is_empty() {
                        self.games = games;
                    }
                    self.active_id = Some(steam_id);
                    self.active_name = Some(name);
                    changed = true;
                }
                Event::Stats(id, progress) => {
                    self.stats_id = None;
                    if let Some(game) = self.games.iter_mut().find(|game| game.id == id) {
                        game.achievement_progress = progress;
                        if progress.is_some_and(|(_, total)| total > 0) {
                            game.achievements = Some(true);
                        }
                    }
                }
            }
        }
    }

    fn clear_cache(&mut self, id: u64) {
        if cache::clear(id).is_err() {
            self.cache_error = true;
        } else if self.active_id == Some(id) && !self.is_signed_in() {
            self.games.clear();
            self.cached_at = None;
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, russian: bool) {
        let text = |ru: &'static str, en: &'static str| if russian { ru } else { en };
        let mut next = None;
        match &self.state {
            State::SignedOut | State::Failed(_) | State::Offline | State::Reauth => {
                if matches!(self.state, State::Offline | State::Reauth) {
                    ui.label(if matches!(self.state, State::Offline) {
                        text("Автономный режим: сохранённая библиотека. Повторное подключение запланировано.", "Offline: saved library. Reconnection scheduled.")
                    } else {
                        text("Требуется повторный вход. Сохранённая библиотека доступна.", "Sign in again. Saved library is available.")
                    });
                }
                if let Some(synced_at) = self.cached_at {
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(synced_at, |time| time.as_secs());
                    let minutes = now.saturating_sub(synced_at) / 60;
                    ui.label(if russian {
                        format!("Кэш библиотеки обновлён {minutes} мин назад")
                    } else {
                        format!("Library cache updated {minutes} min ago")
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    if theme::button(ui, text("Войти по QR", "Sign in with QR")).clicked() {
                        next = Some(Mode::Qr {
                            remember: self.remember,
                        });
                    }
                    ui.checkbox(
                        &mut self.remember,
                        text("Запомнить вход", "Remember sign-in"),
                    );
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.login_name)
                            .hint_text(text("Логин Steam", "Steam login"))
                            .desired_width(160.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.login_password)
                            .password(true)
                            .hint_text(text("Пароль", "Password"))
                            .desired_width(160.0),
                    );
                    let valid = !self.login_name.trim().is_empty()
                        && !self.login_password.is_empty()
                        && self.login_name.len() <= 128
                        && self.login_password.len() <= 1024;
                    if theme::enabled_button(
                        ui,
                        valid,
                        text("Войти по паролю", "Sign in with password"),
                    )
                    .clicked()
                    {
                        next = Some(Mode::Password {
                            name: self.login_name.trim().to_owned(),
                            password: Zeroizing::new(std::mem::take(&mut self.login_password)),
                            remember: self.remember,
                        });
                    }
                });
                if let State::Failed(error) = self.state {
                    ui.label(match error {
                        Failure::Connect => text(
                            "Не удалось подключиться к Steam",
                            "Could not connect to Steam",
                        ),
                        Failure::Confirm => text(
                            "Steam Guard не подтвердил вход",
                            "Steam Guard did not confirm sign-in",
                        ),
                        Failure::Logon => text("Steam отклонил вход", "Steam rejected the sign-in"),
                        Failure::Library => text(
                            "Не удалось получить библиотеку Steam",
                            "Could not load your Steam library",
                        ),
                        Failure::Credentials => text(
                            "Сохранённый вход недоступен",
                            "The saved sign-in is unavailable",
                        ),
                        Failure::Disconnected => text(
                            "Соединение со Steam потеряно",
                            "Connection to Steam was lost",
                        ),
                    });
                }
                if let Some(id) = self.active_id {
                    if theme::button(ui, text("Очистить кэш аккаунта", "Clear account cache"))
                        .clicked()
                    {
                        self.clear_cache(id);
                    }
                }
            }
            State::Connecting | State::Authorizing | State::Loading | State::Reconnecting => {
                let loading = matches!(self.state, State::Loading);
                ui.label(if loading {
                    text("Получение библиотеки Steam…", "Loading your Steam library…")
                } else {
                    if matches!(self.state, State::Reconnecting) {
                        text("Переподключение к Steam…", "Reconnecting to Steam…")
                    } else if matches!(self.state, State::Authorizing) {
                        text("Авторизация Steam…", "Signing in to Steam…")
                    } else {
                        text("Подключение к Steam…", "Connecting to Steam…")
                    }
                });
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::button(ui, text("Отмена", "Cancel")).clicked() {
                        self.stop(false);
                    }
                });
            }
            State::Qr(texture) => {
                ui.label(text(
                    "Отсканируй код в Steam Guard на телефоне",
                    "Scan this code with Steam Guard on your phone",
                ));
                ui.add(egui::Image::new((texture.id(), egui::vec2(192.0, 192.0))));
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::button(ui, text("Отмена", "Cancel")).clicked() {
                        self.stop(false);
                    }
                });
            }
            State::Guard(guard) => {
                match guard {
                    auth::Guard::DeviceCode => {
                        ui.label(text(
                            "Введи код Steam Guard или подтверди вход в приложении",
                            "Enter a Steam Guard code or approve in the app",
                        ));
                    }
                    auth::Guard::EmailCode { hint } => {
                        ui.label(format!(
                            "{} {hint}",
                            text("Код отправлен на почту:", "Email code sent to:")
                        ));
                    }
                    auth::Guard::DeviceConfirmation => {
                        ui.label(text(
                            "Подтверди вход в Steam Mobile",
                            "Approve sign-in in Steam Mobile",
                        ));
                    }
                    auth::Guard::EmailConfirmation => {
                        ui.label(text(
                            "Подтверди вход по ссылке из письма",
                            "Approve sign-in from the email link",
                        ));
                    }
                    auth::Guard::None => {}
                }
                if guard.needs_code() {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.guard_code)
                                .hint_text(text("Код Steam Guard", "Steam Guard code"))
                                .desired_width(160.0),
                        );
                        let valid =
                            !self.guard_code.trim().is_empty() && self.guard_code.len() <= 32;
                        if theme::enabled_button(ui, valid, text("Отправить код", "Submit code"))
                            .clicked()
                        {
                            if let Some(sender) = &self.code_sender {
                                let _ = sender.send(std::mem::take(&mut self.guard_code));
                                self.guard_error = false;
                            }
                        }
                    });
                }
                if self.guard_error {
                    ui.label(text("Код не принят Steam", "Steam rejected the code"));
                }
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::button(ui, text("Отмена", "Cancel")).clicked() {
                        self.stop(false);
                    }
                });
            }
            State::SignedIn => {
                if let Some(name) = &self.active_name {
                    ui.label(name);
                }
                if let Some(id) = self.active_id
                    && theme::button(ui, text("Очистить кэш аккаунта", "Clear account cache"))
                        .clicked()
                {
                    self.clear_cache(id);
                }
            }
            State::Closing => {
                ui.label(text("Закрытие сессии…", "Closing session…"));
            }
        }
        if let Some(mode) = next {
            if self.is_signed_in() {
                self.next = Some(mode);
                self.stop(false);
            } else {
                self.start(mode, ui.ctx());
            }
        }
        if self.cache_error {
            ui.label(text(
                "Не удалось сохранить или очистить кэш библиотеки",
                "Could not save or clear library cache",
            ));
        }
    }
}

fn emit(updates: &Sender<Event>, ctx: &egui::Context, event: Event) {
    let _ = updates.send(event);
    ctx.request_repaint();
}

async fn run(
    mode: Mode,
    mut codes: mpsc::UnboundedReceiver<String>,
    mut cancel: oneshot::Receiver<bool>,
    updates: &Sender<Event>,
    ctx: &egui::Context,
) -> SessionResult {
    let save_new = matches!(
        &mode,
        Mode::Qr { remember: true } | Mode::Password { remember: true, .. }
    );
    let (conn, mut events, account, heartbeat, cell_id) = tokio::select! {
        result = authorize(mode, &mut codes, updates, ctx) => result?,
        _ = &mut cancel => return Ok(()),
    };
    let maintain = conn.clone();
    let heartbeat_task = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(heartbeat);
        loop {
            ticker.tick().await;
            if maintain
                .send(emsg::CLIENT_HEARTBEAT, &CMsgClientHeartBeat::default())
                .is_err()
            {
                break;
            }
        }
    });
    emit(updates, ctx, Event::Loading);
    let games = tokio::select! {
        result = tokio::time::timeout(Duration::from_secs(180), load_library(&conn, &mut events, account.steam_id, &account.name, updates, ctx)) => {
            result.map_err(|_| Failure::Library)??
        }
        _ = &mut cancel => return Ok(()),
    };
    if save_new {
        save(&account)?;
    }
    if cache::save(account.steam_id, &games).is_err() {
        emit(updates, ctx, Event::CacheFailed);
    }
    let owned: HashSet<u32> = games.iter().map(|game| game.id).collect();
    let (commands, mut requests) = mpsc::unbounded_channel();
    emit(
        updates,
        ctx,
        Event::Library(games, commands, account.steam_id, account.name.clone()),
    );
    let outcome = loop {
        tokio::select! {
            forget = &mut cancel => break forget.unwrap_or(false),
            _ = wait_event(&mut events, emsg::CLIENT_LOGGED_OFF) => return Err(Failure::Disconnected),
            Some(command) = requests.recv() => match command {
            Command::Install { mut app, library, update_dir, russian, progress } => {
                let id = app.app_id;
                let request = if let Some(dir) = &update_dir {
                    install::update_request(&app, &library, dir, russian)
                } else {
                    install::request(&app, &library, russian)
                };
                let result = match request {
                    Ok(request) if owned.contains(&id) => {
                        if let Some(dir) = update_dir {
                            app.install_dir = dir.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_owned();
                        }
                        let downloaded = tokio::select! {
                            result = download::run(conn.clone(), app, owned.clone(), request, cell_id, None, account.steam_id, progress.clone()) => result,
                            _ = wait_event(&mut events, emsg::CLIENT_LOGGED_OFF) => return Err(Failure::Disconnected),
                            remove_saved = &mut cancel => {
                                progress.stop.store(true, Ordering::Relaxed);
                                let _ = conn.send(emsg::CLIENT_LOG_OFF, &CMsgClientLogOff::default());
                                return if remove_saved.unwrap_or(false) { forget(account.steam_id) } else { Ok(()) };
                            }
                        };
                        downloaded
                    }
                    Ok(_) => Err("This account does not own the game".into()),
                    Err(error) => Err(error),
                };
                emit(updates, ctx, Event::Installed(id, result));
            }
            Command::Verify { mut app, library, dir } => {
                let id = app.app_id;
                let result = if owned.contains(&id) {
                    match install::update_request(&app, &library, &dir, false) {
                        Ok(request) => {
                            app.install_dir = dir.file_name().and_then(|name| name.to_str()).unwrap_or_default().to_owned();
                            tokio::select! {
                                result = verify::run(&conn, &app, &request, &owned, cell_id) => result,
                                _ = wait_event(&mut events, emsg::CLIENT_LOGGED_OFF) => return Err(Failure::Disconnected),
                                _ = &mut cancel => return Ok(()),
                            }
                        }
                        Err(error) => Err(error),
                    }
                } else { Err("This account does not own the game".into()) };
                emit(updates, ctx, Event::Verified(id, result));
            }
            Command::Cloud { app_id, install_dir, config, mode, keep_local, keep_cloud } => {
                let target = cloud::Target {
                    app_id,
                    steam_id: account.steam_id,
                    install_dir,
                    steam_root: local::find_steam_root(),
                    config: Some(config),
                    cell_id,
                };
                let mut report = if owned.contains(&app_id) {
                    tokio::select! {
                        report = cloud::sync(&conn, &target, mode, &keep_local, &keep_cloud) => report,
                        _ = wait_event(&mut events, emsg::CLIENT_LOGGED_OFF) => return Err(Failure::Disconnected),
                        remove_saved = &mut cancel => {
                            let _ = conn.send(emsg::CLIENT_LOG_OFF, &CMsgClientLogOff::default());
                            return if remove_saved.unwrap_or(false) { forget(account.steam_id) } else { Ok(()) };
                        },
                    }
                } else {
                    model::CloudReport { app_id, errors: vec![(String::new(), "Game not owned by this account".into())], ..Default::default() }
                };
                if mode != cloud::Mode::Check {
                    if let Err(error) = cloud::save_report(&target, &report) {
                        report.errors.push((String::new(), format!("Could not save Cloud result: {error}")));
                    }
                }
                emit(updates, ctx, Event::CloudReport(report));
            }
            Command::Stats(app_id) => {
                let progress = if owned.contains(&app_id) {
                    let request = CPlayerGetAchievementsProgressRequest {
                        steamid: Some(account.steam_id),
                        language: Some("english".into()),
                        appids: vec![app_id],
                        ..Default::default()
                    };
                    tokio::time::timeout(Duration::from_secs(6),
                        conn.call::<_, CPlayerGetAchievementsProgressResponse>("Player.GetAchievementsProgress#1", &request))
                        .await.ok().and_then(Result::ok)
                        .and_then(|reply| reply.achievement_progress.into_iter().find(|item| item.appid() == app_id))
                        .map(|item| (item.unlocked(), item.total()))
                } else { None };
                if progress.is_some() && cache::update_progress(account.steam_id, app_id, progress).is_err() {
                    emit(updates, ctx, Event::CacheFailed);
                }
                emit(updates, ctx, Event::Stats(app_id, progress));
            }
            },
        }
    };
    heartbeat_task.abort();
    let _ = conn.send(emsg::CLIENT_LOG_OFF, &CMsgClientLogOff::default());
    let _ = tokio::time::timeout(
        Duration::from_secs(2),
        wait_event(&mut events, emsg::CLIENT_LOGGED_OFF),
    )
    .await;
    if outcome {
        forget(account.steam_id)?;
    }
    Ok(())
}

#[derive(serde::Deserialize, serde::Serialize)]
struct SavedAccount {
    name: String,
    steam_id: u64,
    refresh_token: String,
}

impl SavedAccount {
    fn valid(&self) -> bool {
        !self.name.is_empty() && self.steam_id != 0 && !self.refresh_token.is_empty()
    }
}

fn legacy_credential() -> SessionResult<keyring::Entry> {
    keyring::Entry::new(SERVICE, "steam-refresh-session").map_err(|_| Failure::Credentials)
}

fn credential(id: u64) -> SessionResult<keyring::Entry> {
    keyring::Entry::new(SERVICE, &credential_name(id)).map_err(|_| Failure::Credentials)
}

fn credential_name(id: u64) -> String {
    format!("steam-refresh-{id}")
}

fn legacy_account() -> SessionResult<Option<SavedAccount>> {
    match legacy_credential()?.get_password() {
        Ok(value) => serde_json::from_str::<SavedAccount>(&value)
            .map(Some)
            .map_err(|_| Failure::Credentials),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(Failure::Credentials),
    }
}

fn index_path() -> PathBuf {
    store::config_dir().join("accounts.json")
}

fn parse_ids(bytes: &[u8]) -> Vec<u64> {
    if bytes.len() > 4096 {
        return Vec::new();
    }
    let Ok(ids) = serde_json::from_slice::<Vec<u64>>(bytes) else {
        return Vec::new();
    };
    let mut unique = Vec::new();
    for id in ids.into_iter().filter(|id| *id != 0) {
        if !unique.contains(&id) {
            unique.push(id);
        }
    }
    unique
}

fn saved_ids() -> Vec<u64> {
    let mut ids =
        std::fs::read(index_path()).map_or_else(|_| Vec::new(), |bytes| parse_ids(&bytes));
    if let Ok(Some(account)) = legacy_account()
        && account.valid()
        && !ids.contains(&account.steam_id)
    {
        ids.push(account.steam_id);
    }
    ids
}

fn saved_accounts() -> Vec<(u64, String)> {
    saved_ids()
        .into_iter()
        .map(|id| {
            let name = load(id)
                .ok()
                .map(|account| account.name)
                .unwrap_or_else(|| format!("SteamID {id}"));
            (id, name)
        })
        .collect()
}

fn retry_delay(attempt: u32) -> Duration {
    let base = 2_u64.saturating_pow(attempt.min(5)).min(60);
    let jitter = u64::from_str_radix(&auth::random_hex(2), 16).unwrap_or(0) % 1000;
    Duration::from_secs(base) + Duration::from_millis(jitter)
}

fn write_ids(ids: &[u64]) -> SessionResult {
    let bytes = serde_json::to_vec(ids).map_err(|_| Failure::Credentials)?;
    store::write_private(&index_path(), &bytes).map_err(|_| Failure::Credentials)
}

fn load(id: u64) -> SessionResult<SavedAccount> {
    let value = match credential(id)?.get_password() {
        Ok(value) => value,
        Err(keyring::Error::NoEntry) => {
            let legacy = legacy_account()?.ok_or(Failure::Credentials)?;
            if legacy.steam_id == id && legacy.valid() {
                return Ok(legacy);
            }
            return Err(Failure::Credentials);
        }
        Err(_) => return Err(Failure::Credentials),
    };
    parse_account(id, &value)
}

fn parse_account(id: u64, value: &str) -> SessionResult<SavedAccount> {
    let account: SavedAccount = serde_json::from_str(value).map_err(|_| Failure::Credentials)?;
    if account.steam_id != id || !account.valid() {
        return Err(Failure::Credentials);
    }
    Ok(account)
}

fn save(account: &SavedAccount) -> SessionResult {
    let value = serde_json::to_string(account).map_err(|_| Failure::Credentials)?;
    credential(account.steam_id)?
        .set_password(&value)
        .map_err(|_| Failure::Credentials)?;
    let mut ids = saved_ids();
    if !ids.contains(&account.steam_id) {
        ids.push(account.steam_id);
    }
    write_ids(&ids)
}

fn forget(id: u64) -> SessionResult {
    let legacy_matches = legacy_account()?.is_some_and(|account| account.steam_id == id);
    match credential(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(Failure::Credentials),
    }?;
    if legacy_matches {
        legacy_credential()?
            .delete_credential()
            .map_err(|_| Failure::Credentials)?;
    }
    let mut ids = saved_ids();
    ids.retain(|saved| *saved != id);
    write_ids(&ids)
}

async fn authorize(
    mode: Mode,
    codes: &mut mpsc::UnboundedReceiver<String>,
    updates: &Sender<Event>,
    ctx: &egui::Context,
) -> SessionResult<(
    Connection,
    net::connection::Events,
    SavedAccount,
    Duration,
    u32,
)> {
    let remember = mode.remembers();
    let (conn, mut events) = connect().await?;
    conn.send(
        emsg::CLIENT_HELLO,
        &CMsgClientHello {
            protocol_version: Some(PROTOCOL_VERSION),
        },
    )
    .map_err(|_| Failure::Connect)?;
    emit(updates, ctx, Event::Authorizing);
    let account = match mode {
        Mode::Saved(id) => load(id)?,
        Mode::Qr { .. } => {
            tokio::time::timeout(Duration::from_secs(180), qr_login(&conn, updates, ctx))
                .await
                .map_err(|_| Failure::Confirm)??
        }
        Mode::Password { name, password, .. } => tokio::time::timeout(
            Duration::from_secs(180),
            password_login(&conn, name, password, codes, updates, ctx),
        )
        .await
        .map_err(|_| Failure::Confirm)??,
    };
    if !account.valid() {
        return Err(Failure::Logon);
    }
    conn.set_session(account.steam_id, 0);
    conn.send(
        emsg::CLIENT_LOGON,
        &CMsgClientLogon {
            protocol_version: Some(PROTOCOL_VERSION),
            client_os_type: Some(OS_TYPE_WIN11),
            client_language: Some("english".into()),
            should_remember_password: Some(remember),
            account_name: Some(account.name.clone()),
            access_token: Some(account.refresh_token.clone()),
            machine_name: Some(DEVICE.into()),
            chat_mode: Some(2),
            obfuscated_private_ip: Some(CMsgIpAddress {
                ip: Some(c_msg_ip_address::Ip::V4(
                    (u32::from_str_radix(&auth::random_hex(4), 16).unwrap_or(1) ^ 0xBAAD_F00D)
                        .max(1),
                )),
            }),
            ..Default::default()
        },
    )
    .map_err(|_| Failure::Logon)?;
    let reply = tokio::time::timeout(
        DEADLINE,
        wait_event(&mut events, emsg::CLIENT_LOGON_RESPONSE),
    )
    .await
    .map_err(|_| Failure::Logon)??;
    let response: CMsgClientLogonResponse = reply.body().map_err(|_| Failure::Logon)?;
    if response.eresult() != eresult::OK {
        return Err(Failure::Logon);
    }
    let session = reply.session_for(account.steam_id).ok_or(Failure::Logon)?;
    conn.set_session(account.steam_id, session);
    let heartbeat = Duration::from_secs(response.heartbeat_seconds().clamp(5, 60) as u64);
    Ok((conn, events, account, heartbeat, response.cell_id()))
}

async fn connect() -> SessionResult<(Connection, net::connection::Events)> {
    let servers = net::directory::websocket_servers()
        .await
        .map_err(|_| Failure::Connect)?;
    for endpoint in servers.iter().filter(|item| item.ends_with(":443")).take(6) {
        if let Ok(Ok(session)) =
            tokio::time::timeout(Duration::from_secs(8), Connection::connect_steam(endpoint)).await
        {
            return Ok(session);
        }
    }
    Err(Failure::Connect)
}

async fn password_login(
    conn: &Connection,
    name: String,
    password: Zeroizing<String>,
    codes: &mut mpsc::UnboundedReceiver<String>,
    updates: &Sender<Event>,
    ctx: &egui::Context,
) -> SessionResult<SavedAccount> {
    let result = auth::begin(
        conn,
        &name,
        &password,
        None,
        &auth::Device {
            name: DEVICE.into(),
        },
    )
    .await;
    drop(password);
    let mut pending = result.map_err(|_| Failure::Logon)?;
    let guard = pending
        .code_guard()
        .cloned()
        .unwrap_or_else(|| pending.preferred());
    if guard != auth::Guard::None {
        emit(updates, ctx, Event::Guard(guard.clone()));
    }
    loop {
        tokio::select! {
            code = codes.recv(), if guard.needs_code() => {
                let code = Zeroizing::new(code.ok_or(Failure::Confirm)?);
                if pending.submit_code(conn, &code).await.is_err() {
                    emit(updates, ctx, Event::GuardRejected);
                }
            }
            _ = tokio::time::sleep(pending.interval) => {
                if let Some(tokens) = pending.poll(conn).await.map_err(|_| Failure::Confirm)? {
                    return Ok(SavedAccount { name: tokens.account_name, steam_id: tokens.steam_id, refresh_token: tokens.refresh_token });
                }
            }
        }
    }
}

async fn qr_login(
    conn: &Connection,
    updates: &Sender<Event>,
    ctx: &egui::Context,
) -> SessionResult<SavedAccount> {
    let mut pending = auth::begin_qr(
        conn,
        &auth::Device {
            name: DEVICE.into(),
        },
    )
    .await
    .map_err(|_| Failure::Confirm)?;
    let mut shown = String::new();
    loop {
        let url = pending.challenge_url.as_deref().ok_or(Failure::Confirm)?;
        if url != shown {
            let image = qr_image(url).ok_or(Failure::Confirm)?;
            emit(updates, ctx, Event::Qr(image));
            shown = url.to_owned();
        }
        tokio::time::sleep(pending.interval).await;
        if let Some(tokens) = pending.poll(conn).await.map_err(|_| Failure::Confirm)? {
            return Ok(SavedAccount {
                name: tokens.account_name,
                steam_id: tokens.steam_id,
                refresh_token: tokens.refresh_token,
            });
        }
    }
}

fn qr_image(url: &str) -> Option<ColorImage> {
    let path = url.strip_prefix("https://s.team/q/")?;
    if path.is_empty()
        || path.len() > 100
        || path.split('/').any(|part| {
            part.is_empty()
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
    {
        return None;
    }
    let code = qrcode::QrCode::new(url).ok()?;
    let width = code.width();
    let edge = width + 8;
    let mut pixels = vec![Color32::WHITE; edge * edge];
    for (index, color) in code.into_colors().into_iter().enumerate() {
        if color == qrcode::Color::Dark {
            pixels[(index / width + 4) * edge + index % width + 4] = Color32::BLACK;
        }
    }
    Some(ColorImage::new([edge, edge], pixels))
}

async fn wait_event(events: &mut net::connection::Events, emsg: u32) -> SessionResult<Packet> {
    while let Some(packet) = events.recv().await {
        if packet.emsg == emsg {
            return Ok(packet);
        }
        if packet.emsg == emsg::CLIENT_LOGGED_OFF {
            break;
        }
    }
    Err(Failure::Disconnected)
}

async fn load_library(
    conn: &Connection,
    events: &mut net::connection::Events,
    steam_id: u64,
    account_name: &str,
    updates: &Sender<Event>,
    ctx: &egui::Context,
) -> SessionResult<Vec<Game>> {
    let reply = wait_event(events, emsg::CLIENT_LICENSE_LIST).await?;
    let list: CMsgClientLicenseList = reply.body().map_err(|_| Failure::Library)?;
    if list.eresult() != eresult::OK {
        return Err(Failure::Library);
    }
    let packages: Vec<_> = list
        .licenses
        .iter()
        .map(|license| (license.package_id(), license.access_token()))
        .collect();
    let request = CPlayerGetOwnedGamesRequest {
        steamid: Some(conn.steam_id()),
        include_appinfo: Some(true),
        include_played_free_games: Some(true),
        ..Default::default()
    };
    let owned = tokio::time::timeout(
        Duration::from_secs(6),
        conn.call::<_, CPlayerGetOwnedGamesResponse>("Player.GetOwnedGames#1", &request),
    )
    .await
    .ok()
    .and_then(Result::ok);
    if let Some(owned) = &owned {
        let mut seen = HashSet::new();
        let mut preview = Vec::new();
        for item in &owned.games {
            let id = item.appid();
            if id <= 0 || !seen.insert(id) {
                continue;
            }
            let title = item
                .name
                .as_deref()
                .filter(|name| !name.is_empty() && name.len() <= 1024)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("AppID {id}"));
            preview.push(Game::new(id as u32, &title));
        }
        if !preview.is_empty() {
            crate::library::sort(&mut preview);
            emit(
                updates,
                ctx,
                Event::Preview(preview, steam_id, account_name.to_owned()),
            );
        }
    }
    let mut games = catalog::resolve(conn, &packages)
        .await
        .map_err(|_| Failure::Library)?;
    if let Some(owned) = owned {
        let times: std::collections::HashMap<_, _> = owned
            .games
            .iter()
            .map(|item| (item.appid() as u32, item.playtime_forever().max(0) as u64))
            .collect();
        for game in &mut games {
            game.playtime_minutes = times.get(&game.id).copied();
        }
    }
    if let Some((cached, _)) = cache::load(steam_id) {
        let old: std::collections::HashMap<_, _> = cached
            .into_iter()
            .map(|game| (game.id, (game.achievement_progress, game.playtime_minutes)))
            .collect();
        for game in &mut games {
            if let Some((progress, minutes)) = old.get(&game.id) {
                game.achievement_progress = *progress;
                if game.playtime_minutes.is_none() {
                    game.playtime_minutes = *minutes;
                }
                if progress.is_some_and(|(_, total)| total > 0) {
                    game.achievements = Some(true);
                }
            }
        }
    }
    Ok(games)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "contacts Valve without signing in"]
    async fn steam_provides_a_valid_qr_challenge() {
        let result = connect().await;
        let (conn, _events) = result
            .ok()
            .expect("could not connect to a trusted Steam CM");
        conn.send(
            emsg::CLIENT_HELLO,
            &CMsgClientHello {
                protocol_version: Some(PROTOCOL_VERSION),
            },
        )
        .ok()
        .expect("could not start Steam CM session");
        let result = auth::begin_qr(
            &conn,
            &auth::Device {
                name: DEVICE.into(),
            },
        )
        .await;
        let pending = result.ok().expect("Valve did not return a QR challenge");
        assert!(
            pending
                .challenge_url
                .as_deref()
                .and_then(qr_image)
                .is_some()
        );
    }

    #[test]
    fn accepts_only_steam_guard_challenges() {
        assert!(qr_image("https://s.team/q/1/123456").is_some());
        assert!(qr_image("https://s.team.example/q/1/123456").is_none());
        assert!(qr_image("https://s.team/q/../example").is_none());
        assert!(qr_image("https://s.team/q/1/123456?next=example").is_none());
    }

    #[test]
    fn saved_accounts_are_scoped_by_steam_id() {
        assert_eq!(
            parse_ids(br#"[76561197960287930,76561197960287931,76561197960287930,0]"#),
            [76561197960287930, 76561197960287931]
        );
        assert!(parse_ids(&vec![b'0'; 4097]).is_empty());
        assert_ne!(
            credential_name(76561197960287930),
            credential_name(76561197960287931)
        );
        let account = SavedAccount {
            name: "example".into(),
            steam_id: 76561197960287930,
            refresh_token: "private-token".into(),
        };
        let encoded = serde_json::to_string(&account).unwrap();
        assert!(parse_account(76561197960287931, &encoded).is_err());
        assert!(parse_account(76561197960287930, &encoded).is_ok());
        assert!(
            !serde_json::to_string(&parse_ids(br#"[76561197960287930]"#))
                .unwrap()
                .contains("private-token")
        );
    }

    #[test]
    fn remember_password_controls_only_refresh_token_storage() {
        assert!(
            !Mode::Password {
                name: "example".into(),
                password: Zeroizing::new("secret".into()),
                remember: false
            }
            .remembers()
        );
        assert!(
            Mode::Password {
                name: "example".into(),
                password: Zeroizing::new("secret".into()),
                remember: true
            }
            .remembers()
        );
    }

    #[test]
    fn closing_one_account_clears_its_library_before_another_opens() {
        let ctx = egui::Context::default();
        let mut account = Account::default();
        account.state = State::SignedIn;
        account.active_id = Some(76561197960265729);
        account.games = vec![Game::new(10, "First account")];
        let (events, receiver) = channel();
        account.worker = Some((receiver, None));
        events.send(Event::Finished(Ok(()))).unwrap();
        assert!(account.poll(&ctx));
        assert!(account.games().is_empty());
        assert!(account.active_id.is_none());
        assert!(account.active_name.is_none());

        let (events, receiver) = channel();
        let (commands, _requests) = mpsc::unbounded_channel();
        account.worker = Some((receiver, None));
        events
            .send(Event::Library(
                vec![Game::new(20, "Second account")],
                commands,
                76561197960265730,
                "second_login".into(),
            ))
            .unwrap();
        assert!(account.poll(&ctx));
        assert_eq!(
            account
                .games()
                .iter()
                .map(|game| game.id)
                .collect::<Vec<_>>(),
            [20]
        );
        assert_eq!(account.active_id, Some(76561197960265730));
        assert_eq!(account.active_name.as_deref(), Some("second_login"));
    }

    #[test]
    fn preview_shows_titles_early_without_downgrading_cached_metadata() {
        let ctx = egui::Context::default();
        let mut account = Account::default();
        account.state = State::Loading;
        let (events, receiver) = channel();
        account.worker = Some((receiver, None));
        events
            .send(Event::Preview(
                vec![Game::new(7, "Early title")],
                7,
                "test".into(),
            ))
            .unwrap();
        assert!(account.poll(&ctx));
        assert_eq!(account.games()[0].name, "Early title");
        assert!(account.has_library());

        account.games[0].developer = Some("Cached studio".into());
        events
            .send(Event::Preview(
                vec![Game::new(7, "Placeholder")],
                7,
                "test".into(),
            ))
            .unwrap();
        assert!(account.poll(&ctx));
        assert_eq!(
            account.games()[0].developer.as_deref(),
            Some("Cached studio")
        );
    }

    #[test]
    fn reconnect_delay_is_bounded_and_old_session_events_are_ignored() {
        assert!(retry_delay(1) >= Duration::from_secs(2));
        assert!(retry_delay(100) < Duration::from_secs(61));
        let ctx = egui::Context::default();
        let mut account = Account::default();
        account.state = State::Closing;
        let (events, receiver) = channel();
        let (commands, _requests) = mpsc::unbounded_channel();
        account.worker = Some((receiver, None));
        events
            .send(Event::Library(
                vec![Game::new(10, "stale")],
                commands,
                1,
                "stale".into(),
            ))
            .unwrap();
        events.send(Event::Finished(Ok(()))).unwrap();
        assert!(account.poll(&ctx));
        assert!(account.games.is_empty());
        assert!(account.active_id.is_none());
    }

    #[test]
    fn expired_token_requires_new_sign_in_and_failed_first_connection_stays_signed_out() {
        let ctx = egui::Context::default();
        let mut account = Account::default();
        account.active_id = Some(76561197960265729);
        account.games = vec![Game::new(10, "Cached game")];
        account.state = State::Authorizing;
        let (events, receiver) = channel();
        account.worker = Some((receiver, None));
        events.send(Event::Finished(Err(Failure::Logon))).unwrap();
        assert!(account.poll(&ctx));
        assert!(matches!(account.state, State::Reauth));
        assert_eq!(account.games[0].id, 10);
        assert!(account.retry_at.is_none());

        account.active_id = None;
        let (events, receiver) = channel();
        account.worker = Some((receiver, None));
        events.send(Event::Finished(Err(Failure::Connect))).unwrap();
        assert!(account.poll(&ctx));
        assert!(matches!(account.state, State::Failed(Failure::Connect)));
    }
}
