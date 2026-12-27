// Без консольного окна в релизной сборке.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod autostart;
mod calendar;
mod config;
mod history;
mod mcp;
mod notify;
mod state;
mod update;
mod weather;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2,
};
use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

const REPO_URL: &str = "https://github.com/rebellious2012/AgenaHub";

/// Как часто обновлять погоду и как быстро повторять попытку после ошибки.
const REFRESH_INTERVAL: Duration = Duration::from_secs(10 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(60);
/// Google Calendar обновляем раз в 2 часа: события меняются не так часто.
const CALENDAR_REFRESH_INTERVAL: Duration = Duration::from_secs(2 * 60 * 60);
/// Ошибку пробуем повторить раньше, но без спешки.
const CALENDAR_RETRY_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// Размер плашки в обычном режиме.
const WINDOW_SIZE: [f32; 2] = [230.0, 96.0];
/// Размер панели настроек (она всегда под плашкой и списком).
const SETTINGS_PANEL_SIZE: [f32; 2] = [320.0, 560.0];
const CARD_GAP: f32 = 8.0;

/// Строка задачи/уведомления: текст переносится, окно растёт вниз.
const LIST_FONT_SIZE: f32 = 12.5;
const LIST_PADDING: f32 = 10.0;
/// Отступ между строками списка.
const LIST_ROW_GAP: f32 = 6.0;
const LIST_MIN_ROW: f32 = 18.0;
/// Сколько ширины панели съедают чекбокс, стрелка, крестик и зазоры.
const LIST_CONTROLS_WIDTH: f32 = 98.0;
/// Ширина стрелки раскрытия описания задачи (справа от текста, перед крестиком).
const TASK_CHEVRON_WIDTH: f32 = 14.0;
/// Зазор между чекбоксом, текстом, стрелкой и крестиком внутри строки задачи.
const TASK_ROW_SPACING: f32 = 4.0;
/// Отступ между заголовком задачи и раскрытым описанием.
const DESC_GAP: f32 = 4.0;
/// Горизонтальный отступ описания относительно заголовка.
const DESC_INDENT: f32 = 6.0;
/// Полоса задачи не должна налезать на панель задач внизу экрана.
const TASKBAR_RESERVE: f32 = 48.0;

const COLOR_TEXT: Color32 = Color32::from_rgb(235, 238, 242);
const COLOR_MUTED: Color32 = Color32::from_rgb(150, 157, 167);
const COLOR_ERROR: Color32 = Color32::from_rgb(228, 128, 128);
const COLOR_NOTIFICATION: Color32 = Color32::from_rgb(240, 190, 90);
const COLOR_CALENDAR: Color32 = Color32::from_rgb(120, 180, 235);

fn card_bg() -> Color32 {
    Color32::from_rgba_unmultiplied(14, 16, 20, 190)
}

fn panel_bg() -> Color32 {
    Color32::from_rgba_unmultiplied(14, 16, 20, 235)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Режим MCP-сервера: тот же exe, но общается по stdio и не открывает окно.
    if args.iter().any(|arg| arg == "--mcp") {
        if let Err(err) = mcp::run() {
            eprintln!("mcp: {err}");
            std::process::exit(1);
        }
        return;
    }

    if args.iter().any(|arg| arg == "--agent-help") {
        println!("{}", api::agent_help());
        return;
    }

    // Автозапуск + ручной запуск не должны плодить два окна.
    let _instance_guard = match single_instance::acquire() {
        Ok(guard) => guard,
        Err(()) => {
            eprintln!("AgenaHub уже запущен");
            return;
        }
    };

    if let Err(err) = run_widget() {
        eprintln!("виджет: {err}");
        std::process::exit(1);
    }
}

fn run_widget() -> Result<(), String> {
    let mut config = config::Config::load();
    config.ensure_api();

    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(WINDOW_SIZE)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false),
        ..Default::default()
    };
    // Позицию задаём только если она уже сохранена. Дефолт считаем от монитора
    // на первом кадре (в логических точках), чтобы на 1366x768/150% DPI окно не
    // улетало за пределы экрана.
    if let Some(pos) = config.position() {
        options.viewport = options.viewport.with_position(pos);
    }
    use_cpu_renderer(&mut options);

    eframe::run_native(
        "AgenaHub",
        options,
        Box::new(|cc| Ok(Box::new(Hub::new(cc, config)))),
    )
    .map_err(|err| err.to_string())
}

/// Рендерим только на CPU, программным растеризатором Windows (WARP).
///
/// Виджету не нужна 3D-графика, а видеодрайвер — лишняя точка отказа: при его
/// падении (TDR, переустановка, отвал GPU) окно не должно исчезать. Поэтому
/// создаём wgpu-устройство на адаптере `DeviceType::Cpu`: он считает всё в
/// оперативной памяти, не занимает видеопамять и не зависит от драйвера
/// дискретной карты.
///
/// Важно: адаптеры не перечисляем, а сразу просим fallback-адаптер — иначе DXGI
/// подгружает пользовательский драйвер видеокарты в наш процесс (проверено:
/// появляется `nvwgf2umx.dll`), а этого мы как раз избегаем.
///
/// Если программного адаптера нет, молча оставляем обычный выбор wgpu, чтобы
/// виджет всё равно запустился.
#[cfg(target_os = "windows")]
fn use_cpu_renderer(options: &mut eframe::NativeOptions) {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupExisting};
    use eframe::wgpu;

    // Аварийный выход для отладки: AGENA_HUB_GPU=1 оставляет рендер на видеокарте.
    if std::env::var_os("AGENA_HUB_GPU").is_some() {
        return;
    }

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        // Только DX12: WARP есть именно там, а Vulkan/GL — это снова GPU.
        backends: wgpu::Backends::DX12,
        flags: wgpu::InstanceFlags::from_build_config().with_env(),
        backend_options: wgpu::BackendOptions::default(),
        memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
        display: None,
    });

    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::None,
        compatible_surface: None,
        force_fallback_adapter: true,
        apply_limit_buckets: false,
    }));
    let Ok(adapter) = adapter else {
        return;
    };
    if adapter.get_info().device_type != wgpu::DeviceType::Cpu {
        return;
    }

    let device = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("AgenaHub (cpu)"),
        required_limits: wgpu::Limits {
            max_texture_dimension_2d: 8192,
            ..Default::default()
        },
        ..Default::default()
    }));
    let Ok((device, queue)) = device else {
        return;
    };

    options.wgpu_options.wgpu_setup = WgpuSetup::Existing(WgpuSetupExisting {
        instance,
        adapter,
        device,
        queue,
    });
}

#[cfg(not(target_os = "windows"))]
fn use_cpu_renderer(_options: &mut eframe::NativeOptions) {}

/// Состояние панели настроек: город и iCal-адрес календаря.
#[derive(Default)]
struct SettingsPanel {
    open: bool,
    query: String,
    results: Vec<weather::Place>,
    error: Option<String>,
    /// Поиск города в фоне: UI не должен ждать сеть.
    rx: Option<Receiver<Result<Vec<weather::Place>, String>>>,
    /// Черновик поля «iCal-адрес», сохраняется кнопкой.
    calendar_url: String,
}

/// Размеры списка на текущий кадр. Считаются до отрисовки, чтобы окно
/// успело вырасти и текст не обрезался.
#[derive(Debug, Clone, Default)]
struct ListLayout {
    /// Высота каждой строки: сначала задачи, потом уведомления.
    heights: Vec<f32>,
    /// Фактическая высота панели: меньше полной, если упёрлись в экран.
    visible: f32,
    /// Не влезло по высоте экрана — список можно прокручивать.
    scrollable: bool,
}

impl ListLayout {
    fn is_empty(&self) -> bool {
        self.heights.is_empty()
    }
}

#[derive(Debug, Clone)]
enum UpdateStatus {
    Checking,
    UpToDate,
    Available { version: String, url: String },
    Error(String),
}

struct Hub {
    config: config::Config,
    weather: Option<weather::Weather>,
    error: Option<String>,
    /// Канал фонового запроса погоды.
    rx: Option<Receiver<Result<weather::Weather, String>>>,
    next_refresh: Instant,
    updated_at: Option<String>,
    /// Последняя известная позиция окна — чтобы сохранить её при любом способе выхода.
    last_position: Option<Pos2>,
    settings: SettingsPanel,
    /// Позиция окна до раскрытия настроек/списка — вернём её, когда всё влезет.
    original_position: Option<Pos2>,
    /// Задачи и уведомления, общие с потоком API.
    shared: state::SharedState,
    /// Снимок состояния на текущий кадр.
    snapshot: state::Snapshot,
    /// Геометрия списка задач/уведомлений на текущий кадр.
    list: ListLayout,
    /// Ближайшие события Google Calendar.
    calendar_events: Vec<calendar::Event>,
    calendar_error: Option<String>,
    /// Канал фонового запроса календаря.
    calendar_rx: Option<Receiver<Result<Vec<calendar::Event>, String>>>,
    next_calendar_refresh: Instant,
    /// Проверка обновлений на GitHub.
    update_rx: Option<Receiver<Result<Option<update::ReleaseInfo>, String>>>,
    update_status: Option<UpdateStatus>,
    /// Включён ли автозапуск с Windows (HKCU Run).
    autostart_enabled: bool,
    autostart_error: Option<String>,
    /// Однократная проверка позиции на старте (кламп/дефолт от монитора).
    startup_position_checked: bool,
    /// Задача, у которой по клику раскрыто описание (одновременно только одна).
    expanded_task: Option<String>,
    /// Уже виденные id задач и уведомлений — чтобы замечать только новые.
    known_tasks: HashSet<String>,
    known_notifications: HashSet<String>,
    state_synced: bool,
    /// Желаемый размер окна: меняется вместе с числом строк.
    last_size: [f32; 2],
}

impl Hub {
    fn new(cc: &eframe::CreationContext<'_>, mut config: config::Config) -> Self {
        // Прозрачный фон окна: плашку рисуем сами.
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = Color32::TRANSPARENT;
        cc.egui_ctx.set_visuals(visuals);

        let shared: state::SharedState = Arc::new(RwLock::new(state::AppState::load()));
        let token = config.api_token.clone().unwrap_or_default();
        let preferred_port = config.api_port.unwrap_or(config::DEFAULT_API_PORT);

        match api::spawn(cc.egui_ctx.clone(), shared.clone(), token, preferred_port) {
            Ok(port) => {
                if config.api_port != Some(port) {
                    config.api_port = Some(port);
                    config.save();
                }
                eprintln!("AgenaHub API: http://127.0.0.1:{port}/api");
            }
            Err(err) => eprintln!("API виджета не запустился: {err}"),
        }

        let calendar_url = config.calendar_ics_url.clone().unwrap_or_default();
        let autostart_enabled = autostart::is_enabled();
        let mut hub = Self {
            config,
            weather: None,
            error: None,
            rx: None,
            next_refresh: Instant::now(),
            updated_at: None,
            last_position: None,
            settings: SettingsPanel {
                calendar_url,
                ..Default::default()
            },
            original_position: None,
            shared,
            snapshot: state::Snapshot::default(),
            list: ListLayout::default(),
            calendar_events: Vec::new(),
            calendar_error: None,
            calendar_rx: None,
            next_calendar_refresh: Instant::now(),
            update_rx: None,
            update_status: None,
            autostart_enabled,
            autostart_error: None,
            startup_position_checked: false,
            expanded_task: None,
            known_tasks: HashSet::new(),
            known_notifications: HashSet::new(),
            state_synced: false,
            last_size: WINDOW_SIZE,
        };
        hub.spawn_update_check(&cc.egui_ctx);
        hub
    }

    fn spawn_update_check(&mut self, ctx: &egui::Context) {
        if self.update_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.update_rx = Some(rx);
        self.update_status = Some(UpdateStatus::Checking);
        let ctx = ctx.clone();
        let current = env!("CARGO_PKG_VERSION").to_owned();
        std::thread::spawn(move || {
            let result = update::check_latest(&current);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    fn poll_update(&mut self) {
        let Some(rx) = self.update_rx.take() else { return; };
        match rx.try_recv() {
            Ok(Ok(Some(info))) => {
                self.update_status = Some(UpdateStatus::Available {
                    version: info.version,
                    url: info.url,
                });
            }
            Ok(Ok(None)) => {
                self.update_status = Some(UpdateStatus::UpToDate);
            }
            Ok(Err(message)) => {
                self.update_status = Some(UpdateStatus::Error(message));
            }
            Err(TryRecvError::Empty) => {
                self.update_rx = Some(rx);
            }
            Err(TryRecvError::Disconnected) => {
                self.update_status = Some(UpdateStatus::Error("проверка обновлений прервана".to_owned()));
            }
        }
    }

    fn open_url(&self, ctx: &egui::Context, url: &str) {
        ctx.open_url(egui::OpenUrl::new_tab(url));
    }

    fn toggle_autostart(&mut self) {
        let target = !self.autostart_enabled;
        match autostart::set_enabled(target) {
            Ok(()) => {
                self.autostart_enabled = target;
                self.autostart_error = None;
            }
            Err(err) => {
                self.autostart_error = Some(err);
                // перечитаем фактическое состояние
                self.autostart_enabled = autostart::is_enabled();
            }
        }
    }

    fn spawn_fetch(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        let ctx = ctx.clone();
        let (latitude, longitude) = (self.config.latitude, self.config.longitude);
        std::thread::spawn(move || {
            let result = weather::fetch(latitude, longitude);
            let _ = tx.send(result);
            // Разбудить UI, когда данные пришли.
            ctx.request_repaint();
        });
    }

    fn spawn_calendar_fetch(&mut self, ctx: &egui::Context) {
        let Some(url) = self.config.calendar_ics_url.clone() else {
            return;
        };

        let (tx, rx) = mpsc::channel();
        self.calendar_rx = Some(rx);

        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = calendar::fetch(&url, calendar::DEFAULT_DAYS);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    fn poll_calendar(&mut self) {
        let Some(rx) = self.calendar_rx.take() else {
            return;
        };

        match rx.try_recv() {
            Ok(Ok(events)) => {
                self.calendar_events = events;
                self.calendar_error = None;
                self.next_calendar_refresh = Instant::now() + CALENDAR_REFRESH_INTERVAL;
            }
            Ok(Err(message)) => {
                self.calendar_error = Some(message);
                self.next_calendar_refresh = Instant::now() + CALENDAR_RETRY_INTERVAL;
            }
            Err(TryRecvError::Empty) => {
                self.calendar_rx = Some(rx);
            }
            Err(TryRecvError::Disconnected) => {
                self.calendar_error = Some("фоновый поток календаря завершился".to_owned());
                self.next_calendar_refresh = Instant::now() + CALENDAR_RETRY_INTERVAL;
            }
        }
    }

    fn close(&mut self, ctx: &egui::Context) {
        if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
            self.last_position = Some(rect.min);
        }
        self.save_config();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Позиция окна — часть тех же настроек, что и город.
    fn save_config(&mut self) {
        if let Some(pos) = self.last_position {
            self.config.x = Some(pos.x);
            self.config.y = Some(pos.y);
        }
        self.config.save();
    }

    fn poll_fetch(&mut self) {
        let Some(rx) = self.rx.take() else { return };

        match rx.try_recv() {
            Ok(Ok(data)) => {
                self.updated_at = Some(chrono::Local::now().format("%H:%M").to_string());
                self.weather = Some(data);
                self.error = None;
                self.next_refresh = Instant::now() + REFRESH_INTERVAL;
            }
            Ok(Err(message)) => {
                self.error = Some(message);
                self.next_refresh = Instant::now() + RETRY_INTERVAL;
            }
            Err(TryRecvError::Empty) => {
                // Ещё грузится — вернуть канал на место.
                self.rx = Some(rx);
            }
            Err(TryRecvError::Disconnected) => {
                self.error = Some("фоновый поток завершился".to_owned());
                self.next_refresh = Instant::now() + RETRY_INTERVAL;
            }
        }
    }

    fn set_settings_open(&mut self, ctx: &egui::Context, open: bool) {
        if self.settings.open == open {
            return;
        }
        self.settings.open = open;
        if open {
            self.settings.error = None;
            self.settings.results.clear();
            self.settings.calendar_url = self
                .config
                .calendar_ics_url
                .clone()
                .unwrap_or_default();
        }
        // Размер окна подстроит logic() в следующем кадре.
        ctx.request_repaint();
    }

    fn start_search(&mut self, ctx: &egui::Context) {
        if self.settings.rx.is_some() {
            return;
        }

        let query = self.settings.query.trim().to_owned();
        if query.is_empty() {
            self.settings.error = Some("введите название города".to_owned());
            return;
        }

        let (tx, rx) = mpsc::channel();
        self.settings.rx = Some(rx);
        self.settings.results.clear();
        self.settings.error = None;

        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(weather::geocode(&query));
            ctx.request_repaint();
        });
    }

    fn poll_search(&mut self) {
        let Some(rx) = self.settings.rx.take() else { return };

        match rx.try_recv() {
            Ok(Ok(places)) => {
                if places.is_empty() {
                    self.settings.error = Some("город не найден".to_owned());
                } else {
                    self.settings.results = places;
                }
            }
            Ok(Err(message)) => self.settings.error = Some(message),
            Err(TryRecvError::Empty) => self.settings.rx = Some(rx),
            Err(TryRecvError::Disconnected) => {
                self.settings.error = Some("поиск прерван".to_owned());
            }
        }
    }

    /// Сохраняет iCal-адрес и сразу перезапрашивает календарь.
    fn save_calendar_url(&mut self, ctx: &egui::Context) {
        let url = self.settings.calendar_url.trim().to_owned();
        let new = if url.is_empty() { None } else { Some(url) };
        if self.config.calendar_ics_url == new {
            return;
        }

        self.config.calendar_ics_url = new;
        self.save_config();
        self.calendar_events.clear();
        self.calendar_error = None;
        self.calendar_rx = None;
        self.next_calendar_refresh = Instant::now();
        ctx.request_repaint();
    }

    fn apply_place(&mut self, place: weather::Place, ctx: &egui::Context) {
        self.config.city = place.name;
        self.config.latitude = place.latitude;
        self.config.longitude = place.longitude;
        self.save_config();

        // Старые данные относятся к прошлому городу: сбрасываем и грузим заново.
        self.weather = None;
        self.error = None;
        self.updated_at = None;
        self.rx = None;
        self.next_refresh = Instant::now();

        self.settings.results.clear();
        self.settings.error = None;
        self.settings.query.clear();
        ctx.request_repaint();
    }

    fn layout_width(&self) -> f32 {
        if self.settings.open {
            SETTINGS_PANEL_SIZE[0]
        } else {
            WINDOW_SIZE[0]
        }
    }

    fn settings_extra(&self) -> f32 {
        if self.settings.open {
            CARD_GAP + SETTINGS_PANEL_SIZE[1]
        } else {
            0.0
        }
    }

    /// Считает высоты строк и панели. Ширина и шрифт те же, что при отрисовке,
    /// поэтому текст переносится на столько же строк и ничего не обрезается.
    fn measure_list(&self, ctx: &egui::Context) -> ListLayout {
        let total = self.calendar_events.len() + self.snapshot.row_count();
        if total == 0 {
            return ListLayout::default();
        }

        let text_width = list_text_width(self.layout_width());
        let title_width = text_width;
        let desc_width = (text_width - DESC_INDENT).max(20.0);
        let calendar_width = calendar_text_width(self.layout_width());
        let title_font = FontId::proportional(LIST_FONT_SIZE);
        let desc_font = FontId::proportional(LIST_FONT_SIZE - 1.0);

        let heights: Vec<f32> = ctx.fonts_mut(|fonts| {
            let mut measure = |text: &str, width: f32, font: &FontId| {
                let galley = fonts.layout(
                    text.to_owned(),
                    font.clone(),
                    Color32::PLACEHOLDER,
                    width,
                );
                galley.size().y.max(LIST_MIN_ROW)
            };

            let mut heights = Vec::with_capacity(total);
            for event in &self.calendar_events {
                heights.push(measure(&event.row_text(), calendar_width, &title_font));
            }
            for task in &self.snapshot.tasks {
                let mut h = measure(&task.title, title_width, &title_font);
                if self.expanded_task.as_deref() == Some(task.id.as_str()) {
                    if let Some(desc) = task.description.as_deref().filter(|d| !d.is_empty()) {
                        h += DESC_GAP + measure(desc, desc_width, &desc_font);
                    }
                }
                heights.push(h);
            }
            for note in &self.snapshot.notifications {
                heights.push(measure(&note.text, text_width, &title_font));
            }
            heights
        });

        let natural = heights.iter().sum::<f32>()
            + LIST_ROW_GAP * total.saturating_sub(1) as f32
            + LIST_PADDING * 2.0;

        let settings = self.settings_extra();
        let natural_window = WINDOW_SIZE[1] + CARD_GAP + natural + settings;
        let max_window = max_window_height(ctx);
        let window_height = natural_window.min(max_window);

        // Если всё не влезает на экран — панель ужимается, а список прокручивается.
        let visible = if natural_window > max_window {
            (window_height - WINDOW_SIZE[1] - CARD_GAP - settings)
                .max(LIST_PADDING * 2.0 + LIST_MIN_ROW)
                .min(natural)
        } else {
            natural
        };

        ListLayout {
            heights,
            visible,
            scrollable: visible + 0.5 < natural,
        }
    }

    fn desired_size(&self) -> [f32; 2] {
        let list = if self.list.is_empty() {
            0.0
        } else {
            CARD_GAP + self.list.visible
        };

        [self.layout_width(), WINDOW_SIZE[1] + list + self.settings_extra()]
    }

    /// Отправляет размер окна, только когда он реально изменился.
    fn sync_window_size(&mut self, ctx: &egui::Context, desired: [f32; 2]) {
        if desired == self.last_size {
            return;
        }
        self.last_size = desired;
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::from(desired)));
        self.fit_on_screen(ctx, desired);
    }

    /// Окно не должно вылезать за экран; при возврате к меньшему размеру — назад.
    fn fit_on_screen(&mut self, ctx: &egui::Context, size: [f32; 2]) {
        let viewport = ctx.input(|i| i.viewport().clone());
        let Some(outer) = viewport.outer_rect else {
            return;
        };
        let Some(monitor) = viewport.monitor_size else {
            return;
        };
        if monitor.x < 1.0 || monitor.y < 1.0 {
            return;
        }

        // Если окно временно раздвинули (настройки/список) и теперь оно снова влезает
        // в исходное место — вернуть его.
        if let Some(original) = self.original_position {
            let fits = original.x >= 0.0
                && original.y >= 0.0
                && original.x + size[0] <= monitor.x - CARD_GAP
                && original.y + size[1] <= monitor.y - CARD_GAP;
            if fits {
                self.original_position = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(original));
                self.last_position = Some(original);
                return;
            }
        }

        let mut target = outer.min;
        target.x = target.x.min(monitor.x - size[0] - CARD_GAP).max(CARD_GAP);
        target.y = target.y.min(monitor.y - size[1] - CARD_GAP).max(CARD_GAP);

        if (target - outer.min).length() > 0.5 {
            self.original_position.get_or_insert(outer.min);
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(target));
            self.last_position = Some(target);
        }
    }

    /// Дефолтная позиция: верхний правый угол рабочего монитора (логические точки).
    fn default_position(monitor: Vec2, size: [f32; 2]) -> Pos2 {
        Pos2::new(
            (monitor.x - size[0] - 24.0).max(CARD_GAP),
            40.0_f32.min((monitor.y - size[1] - CARD_GAP).max(CARD_GAP)).max(CARD_GAP),
        )
    }

    /// Кламп произвольной позиции в видимую область монитора.
    fn clamp_to_monitor(pos: Pos2, monitor: Vec2, size: [f32; 2]) -> Pos2 {
        Pos2::new(
            pos.x.min(monitor.x - size[0] - CARD_GAP).max(CARD_GAP),
            pos.y.min(monitor.y - size[1] - CARD_GAP).max(CARD_GAP),
        )
    }

    /// Первый кадр: выбрать безопасную стартовую позицию и сохранить её.
    /// Возвращает true, когда решение принято (есть данные монитора).
    fn ensure_initial_position(&mut self, ctx: &egui::Context) -> bool {
        let viewport = ctx.input(|i| i.viewport().clone());
        let Some(monitor) = viewport.monitor_size else { return false; };
        if monitor.x < 1.0 || monitor.y < 1.0 { return false; }

        let size = self.last_size;
        let saved = self.config.position().map(|[x, y]| Pos2::new(x, y));
        let outer = viewport.outer_rect.map(|r| r.min);

        let target = if let Some(pos) = saved {
            Self::clamp_to_monitor(pos, monitor, size)
        } else if let Some(pos) = outer {
            // Позиция не сохранена, но ОС/композитор уже поставил окно — клампим её.
            let clamped = Self::clamp_to_monitor(pos, monitor, size);
            // Если окно оказалось совсем вне экрана (типичный случай "улетело вправо"),
            // берём дефолт от монитора, а не мусорную координату.
            let far_offscreen = pos.x > monitor.x || pos.y > monitor.y || pos.x + size[0] < 0.0 || pos.y + size[1] < 0.0;
            if far_offscreen { Self::default_position(monitor, size) } else { clamped }
        } else {
            Self::default_position(monitor, size)
        };

        let need_move = outer.map(|p| (p - target).length() > 0.5).unwrap_or(true);
        if need_move {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(target));
        }
        self.last_position = Some(target);
        // Сохраняем сразу, чтобы после смены разрешения не потерять исправленную позицию.
        if saved.map(|p| (p - target).length() > 0.5).unwrap_or(true) {
            self.config.x = Some(target.x);
            self.config.y = Some(target.y);
            self.config.save();
        }
        true
    }

    fn paint_widget(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        let card = Rect::from_min_size(full.min, Vec2::from(WINDOW_SIZE));
        let response = ui.allocate_rect(card, egui::Sense::click_and_drag());

        self.paint_card(ui, card);

        // Кнопка настроек: шестерёнка в правом верхнем углу плашки.
        let gear_rect =
            Rect::from_center_size(Pos2::new(card.max.x - 20.0, card.min.y + 20.0), Vec2::splat(26.0));
        let gear = ui.interact(
            gear_rect,
            ui.scope_id().with("settings_button"),
            egui::Sense::click(),
        );
        if gear.hovered() {
            ui.painter().rect_filled(
                gear_rect,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(255, 255, 255, 22),
            );
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        paint_gear(
            ui.painter(),
            gear_rect.center(),
            if self.settings.open {
                COLOR_TEXT
            } else {
                COLOR_MUTED
            },
        );
        if gear.clicked() {
            self.set_settings_open(&ctx, !self.settings.open);
        }
        let gear_hint = if self.settings.open {
            "Закрыть настройки"
        } else {
            "Настройки"
        };
        gear.on_hover_text(gear_hint);

        // Перетаскивание безрамочного окна за плашку, но не за кнопку настроек.
        let press_on_gear = ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|pos| gear_rect.contains(pos));
        if response.drag_started() && !press_on_gear {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if response.drag_stopped()
            && let Some(rect) = ctx.input(|i| i.viewport().outer_rect)
        {
            self.last_position = Some(rect.min);
            // Пользователь сам выбрал место — не возвращаем старое.
            self.original_position = None;
            self.save_config();
        }

        // Подробности по наведению, чтобы плашка оставалась компактной.
        if let Some(w) = &self.weather {
            let detail = format!(
                "ощущается {:.0}°, ветер {:.0} км/ч\nданные на {}",
                w.feels_like,
                w.wind_kmh,
                w.time.replace('T', " ")
            );
            response.clone().on_hover_text(detail);
        }

        response.context_menu(|ui| {
            let settings_label = if self.settings.open {
                "Закрыть настройки"
            } else {
                "Настройки…"
            };
            if ui.button(settings_label).clicked() {
                self.set_settings_open(&ctx, !self.settings.open);
                ui.close();
            }
            if ui.button("Обновить погоду").clicked() {
                self.next_refresh = Instant::now();
                self.rx = None;
                ui.close();
            }

            ui.separator();
            match &self.update_status {
                Some(UpdateStatus::Available { version, url }) => {
                    let url = url.clone();
                    let label = format!("Скачать обновление v{version}");
                    if ui.button(egui::RichText::new(label).color(COLOR_NOTIFICATION)).clicked() {
                        self.open_url(&ctx, &url);
                        ui.close();
                    }
                }
                Some(UpdateStatus::Checking) => {
                    ui.add_enabled(false, egui::Button::new("Проверка обновлений…"));
                }
                _ => {
                    if ui.button("Проверить обновления").clicked() {
                        self.spawn_update_check(&ctx);
                        ui.close();
                    }
                }
            }
            if ui.button("Открыть страницу проекта").clicked() {
                self.open_url(&ctx, REPO_URL);
                ui.close();
            }

            ui.separator();
            if ui.button("Выход").clicked() {
                self.close(&ctx);
                ui.close();
            }
        });

        self.paint_items(ui, card.max.y);
        if self.settings.open {
            self.paint_settings(ui, card.max.y);
        }
    }

    fn paint_card(&self, ui: &egui::Ui, rect: Rect) {
        let painter = ui.painter();
        let rounded = CornerRadius::same(16);
        painter.rect_filled(rect, rounded, card_bg());
        painter.rect_stroke(
            rect,
            rounded,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
            StrokeKind::Inside,
        );

        let (icon, description) = match &self.weather {
            Some(w) => weather::describe(w.code),
            None if self.error.is_some() => ("•", "нет связи"),
            None => ("•", "загрузка…"),
        };
        let temp = match &self.weather {
            Some(w) => format!("{:.0}°", w.temp),
            None => "—".to_owned(),
        };

        let origin = rect.min;
        painter.text(
            Pos2::new(origin.x + 18.0, origin.y + 18.0),
            Align2::LEFT_TOP,
            icon,
            FontId::proportional(24.0),
            COLOR_TEXT,
        );
        painter.text(
            Pos2::new(origin.x + 52.0, origin.y + 10.0),
            Align2::LEFT_TOP,
            temp,
            FontId::proportional(32.0),
            Color32::from_rgb(244, 246, 249),
        );
        painter.text(
            Pos2::new(origin.x + 52.0, origin.y + 48.0),
            Align2::LEFT_TOP,
            format!("{} · {description}", self.config.city),
            FontId::proportional(12.0),
            Color32::from_rgb(186, 192, 201),
        );

        let footer = if let Some(error) = &self.error {
            let short: String = error.chars().take(34).collect();
            format!("ошибка: {short}")
        } else if let Some(time) = &self.updated_at {
            format!("обновлено в {time}")
        } else {
            String::new()
        };
        painter.text(
            Pos2::new(origin.x + 18.0, origin.y + 72.0),
            Align2::LEFT_TOP,
            footer,
            FontId::proportional(10.5),
            Color32::from_rgb(122, 129, 140),
        );
    }

    fn paint_items(&mut self, ui: &mut egui::Ui, card_bottom: f32) {
        let snapshot = self.snapshot.clone();
        if (snapshot.is_empty() && self.calendar_events.is_empty()) || self.list.is_empty() {
            return;
        }

        let heights = self.list.heights.clone();
        let calendar_events = self.calendar_events.clone();
        let full = ui.max_rect();
        let panel = Rect::from_min_max(
            Pos2::new(full.min.x, card_bottom + CARD_GAP),
            Pos2::new(
                full.min.x + self.last_size[0],
                card_bottom + CARD_GAP + self.list.visible,
            ),
        );

        let painter = ui.painter();
        painter.rect_filled(panel, CornerRadius::same(16), panel_bg());
        painter.rect_stroke(
            panel,
            CornerRadius::same(16),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
            StrokeKind::Inside,
        );

        let inner = panel.shrink2(Vec2::new(14.0, LIST_PADDING));
        let text_width = list_text_width(self.last_size[0]);
        let calendar_width = calendar_text_width(self.last_size[0]);
        let ctx = ui.ctx().clone();
        let scrollable = self.list.scrollable;
        let mut expanded_task = self.expanded_task.clone();
        let mut rows = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.y = LIST_ROW_GAP;

            let mut index = 0;
            for event in &calendar_events {
                paint_calendar_row(
                    ui,
                    event,
                    calendar_width,
                    row_height(&heights, index),
                );
                index += 1;
            }
            for task in &snapshot.tasks {
                paint_task_row(
                    ui,
                    &self.shared,
                    task,
                    &ctx,
                    text_width,
                    row_height(&heights, index),
                    &mut expanded_task,
                );
                index += 1;
            }
            for note in &snapshot.notifications {
                paint_notification_row(
                    ui,
                    &self.shared,
                    note,
                    &ctx,
                    text_width,
                    row_height(&heights, index),
                );
                index += 1;
            }
        };

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                if scrollable {
                    egui::ScrollArea::vertical()
                        .max_height(inner.height())
                        .auto_shrink([false, false])
                        .show(ui, &mut rows);
                } else {
                    rows(ui);
                }
            },
        );
        self.expanded_task = expanded_task;
    }

    fn paint_settings(&mut self, ui: &mut egui::Ui, card_bottom: f32) {
        let full = ui.max_rect();
        let list = if self.list.is_empty() {
            0.0
        } else {
            CARD_GAP + self.list.visible
        };
        let top = card_bottom + list + CARD_GAP;
        let panel = Rect::from_min_max(
            Pos2::new(full.min.x, top),
            Pos2::new(
                full.min.x + SETTINGS_PANEL_SIZE[0],
                top + SETTINGS_PANEL_SIZE[1],
            ),
        );

        let painter = ui.painter();
        painter.rect_filled(panel, CornerRadius::same(16), panel_bg());
        painter.rect_stroke(
            panel,
            CornerRadius::same(16),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
            StrokeKind::Inside,
        );

        let inner = panel.shrink2(Vec2::new(14.0, 12.0));
        let ctx = ui.ctx().clone();
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| self.settings_ui(ui, &ctx),
        );
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut close = false;

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Настройки")
                    .size(14.0)
                    .strong()
                    .color(COLOR_TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close_button = ui.add(
                    egui::Button::new(egui::RichText::new("×").size(16.0))
                        .frame(false)
                        .min_size(Vec2::new(20.0, 20.0)),
                );
                if close_button.on_hover_text("Закрыть").clicked() {
                    close = true;
                }
            });
        });

        ui.add_space(8.0);
        ui.label(egui::RichText::new("Город").size(11.0).color(COLOR_MUTED));
        ui.label(
            egui::RichText::new(&self.config.city)
                .size(13.5)
                .color(COLOR_TEXT),
        );
        ui.add_space(8.0);

        let mut submit = false;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 68.0).max(90.0);
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.settings.query)
                    .hint_text("название города")
                    .desired_width(width)
                    .margin(Vec2::new(6.0, 4.0)),
            );
            submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui
                .add_sized([62.0, 26.0], egui::Button::new("Найти"))
                .clicked()
            {
                submit = true;
            }
        });
        if submit {
            self.start_search(ctx);
        }

        ui.add_space(8.0);
        if self.settings.rx.is_some() {
            ui.label(egui::RichText::new("поиск…").size(11.5).color(COLOR_MUTED));
        } else if let Some(error) = &self.settings.error {
            ui.add(egui::Label::new(
                egui::RichText::new(error).size(11.5).color(COLOR_ERROR),
            ));
        } else if self.settings.results.is_empty() {
            ui.add(egui::Label::new(
                egui::RichText::new("введите город и нажмите «Найти»")
                    .size(11.0)
                    .color(COLOR_MUTED),
            ));
        } else {
            // Клон, чтобы можно было менять настройки прямо из цикла.
            let results = self.settings.results.clone();
            egui::ScrollArea::vertical()
                .max_height(150.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for place in &results {
                        let label = ellipsize(&place.label(), 36);
                        let clicked = ui
                            .add_sized(
                                [ui.available_width(), 24.0],
                                egui::Button::new(egui::RichText::new(label).size(11.5))
                                    .truncate(),
                            )
                            .on_hover_text(place.label())
                            .clicked();
                        if clicked {
                            self.apply_place(place.clone(), ctx);
                            break;
                        }
                    }
                });
        }

        ui.add_space(10.0);
        ui.label(
            egui::RichText::new("Google Calendar")
                .size(11.0)
                .color(COLOR_MUTED),
        );
        let (status, status_color) = if self.config.calendar_ics_url.is_none() {
            ("не подключён: вставьте секретный iCal-адрес".to_owned(), COLOR_MUTED)
        } else if let Some(error) = &self.calendar_error {
            (ellipsize(error, 48), COLOR_ERROR)
        } else {
            (
                format!("подключён · событий: {}", self.calendar_events.len()),
                COLOR_MUTED,
            )
        };
        ui.label(egui::RichText::new(status).size(11.0).color(status_color));
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 76.0).max(80.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.calendar_url)
                    .hint_text("https://…/basic.ics")
                    .desired_width(width)
                    .margin(Vec2::new(6.0, 4.0)),
            )
            .on_hover_text(
                "Google Calendar → Настройки календаря → «Секретный адрес в формате iCal»",
            );
            if ui
                .add_sized([70.0, 26.0], egui::Button::new("Сохранить"))
                .clicked()
            {
                self.save_calendar_url(ctx);
            }
        });

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Приложение").size(11.0).color(COLOR_MUTED));
        let mut autostart = self.autostart_enabled;
        if ui.checkbox(&mut autostart, "Запускать вместе с Windows").changed() {
            self.toggle_autostart();
        }
        if let Some(err) = &self.autostart_error {
            ui.label(egui::RichText::new(err).size(10.5).color(COLOR_ERROR));
        }

        let mut bring_to_front = self.config.bring_to_front;
        if ui
            .checkbox(&mut bring_to_front, "Выводить окно на передний план")
            .on_hover_text("При появлении новой задачи или уведомления показывать виджет поверх окон")
            .changed()
        {
            self.config.bring_to_front = bring_to_front;
            self.save_config();
        }

        let mut sound = self.config.sound_enabled;
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut sound, "Звук")
                .on_hover_text("Звук ICQ при появлении новой задачи или уведомления")
                .changed()
            {
                self.config.sound_enabled = sound;
                self.save_config();
            }
            if ui
                .small_button("Проверить")
                .on_hover_text("Проверить звук ICQ")
                .clicked()
            {
                notify::play_icq();
            }
        });

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("Версия v{}", env!("CARGO_PKG_VERSION"))).size(10.5).color(COLOR_MUTED));
            if ui.small_button("Проверить обновления").clicked() {
                self.spawn_update_check(ctx);
            }
        });

        match &self.update_status {
            Some(UpdateStatus::Checking) => {
                ui.label(egui::RichText::new("Проверка обновлений…").size(10.5).color(COLOR_MUTED));
            }
            Some(UpdateStatus::UpToDate) => {
                ui.label(egui::RichText::new("Установлена последняя версия.").size(10.5).color(COLOR_MUTED));
            }
            Some(UpdateStatus::Available { version, url }) => {
                let url = url.clone();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("Доступна v{version}")).size(10.5).color(COLOR_NOTIFICATION));
                    if ui.small_button("Скачать").clicked() {
                        self.open_url(ctx, &url);
                    }
                });
            }
            Some(UpdateStatus::Error(err)) => {
                ui.label(egui::RichText::new(ellipsize(err, 60)).size(10.5).color(COLOR_ERROR));
            }
            None => {}
        }

        if ui.small_button("Открыть страницу проекта на GitHub").clicked() {
            self.open_url(ctx, REPO_URL);
        }

        ui.add_space(8.0);
        if ui
            .add_sized([ui.available_width(), 26.0], egui::Button::new("Закрыть"))
            .clicked()
        {
            close = true;
        }

        if close {
            self.set_settings_open(ctx, false);
        }
    }

    /// Замечает появление новой задачи/уведомления и привлекает внимание:
    /// выводит окно на передний план и играет звук ICQ (по настройкам).
    fn check_new_items(&mut self, ctx: &egui::Context) {
        let tasks: HashSet<String> = self
            .snapshot
            .tasks
            .iter()
            .map(|task| task.id.clone())
            .collect();
        let notes: HashSet<String> = self
            .snapshot
            .notifications
            .iter()
            .map(|note| note.id.clone())
            .collect();

        let first_sync = !self.state_synced;
        let has_new = !first_sync
            && (tasks.iter().any(|id| !self.known_tasks.contains(id))
                || notes.iter().any(|id| !self.known_notifications.contains(id)));

        self.known_tasks = tasks;
        self.known_notifications = notes;
        if first_sync {
            self.state_synced = true;
            return;
        }
        if !has_new {
            return;
        }

        if self.config.bring_to_front {
            notify::bring_to_front(ctx);
        }
        if self.config.sound_enabled {
            notify::play_icq();
        }
    }
}

impl eframe::App for Hub {
    /// Таймеры, опрос сети и закрытие — всё, что не рисует.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.last_position = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min);

        // Первый кадр(ы): если позиция не сохранена — ставим дефолт от текущего монитора;
        // если сохранена/пришла от ОС — клампим в видимую область (смена разрешения,
        // отключение второго монитора, DPI). Сохраняем фактическую позицию сразу,
        // а не только после перетаскивания.
        if !self.startup_position_checked {
            self.startup_position_checked = self.ensure_initial_position(ctx);
        }

        // Закончившееся событие не должно висеть до следующего опроса календаря.
        let now = chrono::Local::now();
        self.calendar_events.retain(|event| event.end > now);

        self.snapshot = state::snapshot(&self.shared);
        self.check_new_items(ctx);
        self.list = self.measure_list(ctx);

        let desired = self.desired_size();
        self.sync_window_size(ctx, desired);

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.settings.open {
                self.set_settings_open(ctx, false);
            } else {
                self.close(ctx);
            }
        }

        self.poll_fetch();
        self.poll_search();
        self.poll_calendar();
        self.poll_update();

        if self.rx.is_none() && Instant::now() >= self.next_refresh {
            self.spawn_fetch(ctx);
        }
        if self.calendar_rx.is_none()
            && self.config.calendar_ics_url.is_some()
            && Instant::now() >= self.next_calendar_refresh
        {
            self.spawn_calendar_fetch(ctx);
        }

        // На программном рендере (WARP) каждый кадр стоит дорого, поэтому рисуем
        // только когда есть повод: идёт сетевой запрос или истёк ближайший таймер.
        let wake_in = if self.rx.is_some()
            || self.settings.rx.is_some()
            || self.calendar_rx.is_some()
            || self.update_rx.is_some()
        {
            Duration::from_millis(120)
        } else {
            let now = Instant::now();
            // Ближайший дедлайн опроса, но не реже раза в минуту: событие
            // календаря может закончиться, и карточка должна это заметить.
            let mut wake = Duration::from_secs(60);
            let mut deadlines = vec![self.next_refresh];
            if self.config.calendar_ics_url.is_some() {
                deadlines.push(self.next_calendar_refresh);
            }
            for deadline in deadlines {
                if let Some(left) = deadline.checked_duration_since(now) {
                    wake = wake.min(left.max(Duration::from_millis(50)));
                }
            }
            wake
        };
        ctx.request_repaint_after(wake_in);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.paint_widget(ui);
    }

    /// Сохранить позицию при закрытии любым способом (Alt+F4, меню, Esc).
    fn on_exit(&mut self) {
        self.save_config();
    }

    /// Полностью прозрачный фон: видна только наша карточка.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

fn toggle_task_description(expanded: &mut Option<String>, id: &str, ctx: &egui::Context) {
    if expanded.as_deref() == Some(id) {
        *expanded = None;
    } else {
        *expanded = Some(id.to_owned());
    }
    ctx.request_repaint();
}

fn paint_task_row(
    ui: &mut egui::Ui,
    shared: &state::SharedState,
    task: &state::Task,
    ctx: &egui::Context,
    text_width: f32,
    row_height: f32,
    expanded: &mut Option<String>,
) {
    ui.push_id(&task.id, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = TASK_ROW_SPACING;

            let mut done = task.done;
            if ui.add(egui::Checkbox::new(&mut done, "")).changed() {
                state::set_task_done(shared, &task.id, done);
                ctx.request_repaint();
            }

            let description = task.description.as_deref().filter(|d| !d.is_empty());
            let has_desc = description.is_some();
            let is_expanded = has_desc && expanded.as_deref() == Some(task.id.as_str());

            // Текст начинается сразу после чекбокса — так же близко к левому краю,
            // как текст уведомления. Стрелка раскрытия ушла вправо, к крестику.
            ui.allocate_ui_with_layout(
                Vec2::new(text_width, row_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = DESC_GAP;

                    let title = egui::RichText::new(&task.title).size(LIST_FONT_SIZE);
                    let title = if task.done {
                        title.strikethrough().color(COLOR_MUTED)
                    } else {
                        title.color(COLOR_TEXT)
                    };
                    let response = ui.add(
                        egui::Label::new(title)
                            .wrap()
                            .selectable(false)
                            .sense(if has_desc {
                                egui::Sense::click()
                            } else {
                                egui::Sense::hover()
                            }),
                    );
                    if has_desc {
                        let response = response.on_hover_text("Нажмите, чтобы раскрыть описание");
                        if response.clicked() {
                            toggle_task_description(expanded, &task.id, ctx);
                        }
                    }

                    if let (true, Some(desc)) = (is_expanded, description) {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.add_space(DESC_INDENT);
                            let desc_width = (text_width - DESC_INDENT).max(20.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(desc_width, 0.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(desc)
                                                .size(LIST_FONT_SIZE - 1.0)
                                                .color(COLOR_MUTED),
                                        )
                                        .wrap()
                                        .selectable(false),
                                    );
                                },
                            );
                        });
                    }
                },
            );

            if has_desc {
                let chevron = egui::RichText::new(if is_expanded { "▾" } else { "▸" })
                    .size(10.0)
                    .color(COLOR_MUTED);
                if ui
                    .add_sized(
                        Vec2::new(TASK_CHEVRON_WIDTH, 18.0),
                        egui::Label::new(chevron).sense(egui::Sense::click()),
                    )
                    .on_hover_text("Показать описание")
                    .clicked()
                {
                    toggle_task_description(expanded, &task.id, ctx);
                }
            } else {
                ui.add_space(TASK_CHEVRON_WIDTH);
            }

            if ui
                .add(
                    egui::Button::new(egui::RichText::new("×").size(13.0))
                        .frame(false)
                        .min_size(Vec2::new(18.0, 18.0)),
                )
                .on_hover_text("Удалить задачу")
                .clicked()
            {
                state::delete_task(shared, &task.id);
                if expanded.as_deref() == Some(task.id.as_str()) {
                    *expanded = None;
                }
                ctx.request_repaint();
            }
        });
    });
}

fn paint_calendar_row(
    ui: &mut egui::Ui,
    event: &calendar::Event,
    text_width: f32,
    row_height: f32,
) {
    let font = FontId::proportional(LIST_FONT_SIZE);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = text_width;
    job.append(
        &format!("{} · ", event.when()),
        0.0,
        egui::TextFormat::simple(font.clone(), COLOR_CALENDAR),
    );
    job.append(
        &event.summary,
        0.0,
        egui::TextFormat::simple(font, COLOR_TEXT),
    );

    ui.allocate_ui_with_layout(
        Vec2::new(text_width, row_height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.add(egui::Label::new(job).wrap().selectable(false));
        },
    );
}

fn paint_notification_row(
    ui: &mut egui::Ui,
    shared: &state::SharedState,
    note: &state::Notification,
    ctx: &egui::Context,
    text_width: f32,
    row_height: f32,
) {
    ui.push_id(&note.id, |ui| {
        ui.horizontal_top(|ui| {
            ui.label(
                egui::RichText::new("•")
                    .size(LIST_FONT_SIZE)
                    .color(COLOR_NOTIFICATION),
            );

            ui.allocate_ui_with_layout(
                Vec2::new(text_width, row_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&note.text)
                                .size(LIST_FONT_SIZE)
                                .color(COLOR_TEXT),
                        )
                        .wrap()
                        .selectable(false),
                    );
                },
            );

            if ui
                .add(
                    egui::Button::new(egui::RichText::new("×").size(13.0))
                        .frame(false)
                        .min_size(Vec2::new(18.0, 18.0)),
                )
                .on_hover_text("Убрать уведомление")
                .clicked()
            {
                state::delete_notification(shared, &note.id);
                ctx.request_repaint();
            }
        });
    });
}

/// Ширина, которую реально может занять текст строки (чекбокс, крестик, зазоры).
fn list_text_width(panel_width: f32) -> f32 {
    (panel_width - LIST_CONTROLS_WIDTH).max(80.0)
}

/// У событий календаря нет чекбокса и крестика — доступна почти вся ширина.
fn calendar_text_width(panel_width: f32) -> f32 {
    (panel_width - 28.0).max(80.0)
}

fn row_height(heights: &[f32], index: usize) -> f32 {
    heights.get(index).copied().unwrap_or(LIST_MIN_ROW)
}

/// Предел высоты окна: экран минус панель задач и поля.
fn max_window_height(ctx: &egui::Context) -> f32 {
    match ctx.input(|i| i.viewport().monitor_size) {
        Some(size) => (size.y - TASKBAR_RESERVE - CARD_GAP * 2.0)
            .max(WINDOW_SIZE[1] + LIST_PADDING * 2.0 + LIST_MIN_ROW),
        None => f32::INFINITY,
    }
}

/// Шестерёнка без зависимости от того, есть ли нужный глиф в шрифте.
fn paint_gear(painter: &egui::Painter, center: Pos2, color: Color32) {
    let radius = 5.0;
    let stroke = Stroke::new(1.4, color);

    painter.circle_stroke(center, radius, stroke);
    painter.circle_stroke(center, 1.7, stroke);
    for step in 0..8 {
        let dir = Vec2::angled(step as f32 * std::f32::consts::TAU / 8.0);
        painter.line_segment(
            [center + dir * (radius + 1.2), center + dir * (radius + 2.8)],
            stroke,
        );
    }
}

/// Обрезает длинную подпись, чтобы она влезала в кнопку/строку.
fn ellipsize(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

mod single_instance {
    /// Гарантия одного экземпляра GUI (Windows named mutex).
    /// Освобождается ОС автоматически при выходе процесса, даже при крэше.
    #[cfg(target_os = "windows")]
    pub struct Guard(*mut std::ffi::c_void);
    #[cfg(not(target_os = "windows"))]
    pub struct Guard;

    #[cfg(target_os = "windows")]
    mod win {
        use std::ffi::c_void;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            pub fn CreateMutexW(
                attrs: *mut c_void,
                initial_owner: i32,
                name: *const u16,
            ) -> *mut c_void;
            pub fn CloseHandle(handle: *mut c_void) -> i32;
            pub fn GetLastError() -> u32;
        }
        pub const ERROR_ALREADY_EXISTS: u32 = 183;
    }

    #[cfg(target_os = "windows")]
    pub fn acquire() -> Result<Guard, ()> {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = std::ffi::OsStr::new("Local\\AgenaHub-SingleInstance-v1")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe { win::CreateMutexW(std::ptr::null_mut(), 0, wide.as_ptr()) };
        if handle.is_null() {
            return Err(());
        }
        let already = unsafe { win::GetLastError() } == win::ERROR_ALREADY_EXISTS;
        if already {
            unsafe { win::CloseHandle(handle); }
            return Err(());
        }
        Ok(Guard(handle))
    }

    #[cfg(not(target_os = "windows"))]
    pub fn acquire() -> Result<Guard, ()> {
        Ok(Guard)
    }

    #[cfg(target_os = "windows")]
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { win::CloseHandle(self.0); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_not_ellipsized() {
        assert_eq!(ellipsize("Дрезденко", 10), "Дрезденко");
    }

    #[test]
    fn long_text_is_ellipsized() {
        let out = ellipsize("Дрезденко, Любушское, Польша", 10);
        assert_eq!(out, "Дрезденко,…");
        assert_eq!(out.chars().count(), 11);
    }

    #[test]
    fn text_width_shrinks_with_panel() {
        assert!(list_text_width(WINDOW_SIZE[0]) > 100.0);
        assert!(list_text_width(SETTINGS_PANEL_SIZE[0]) > list_text_width(WINDOW_SIZE[0]));
        assert_eq!(list_text_width(10.0), 80.0);
    }

    #[test]
    fn long_text_measures_taller_than_short() {
        let ctx = egui::Context::default();
        let width = list_text_width(WINDOW_SIZE[0]);
        let font = FontId::proportional(LIST_FONT_SIZE);

        let measure = |text: &str| {
            ctx.fonts_mut(|fonts| {
                fonts
                    .layout(
                        text.to_owned(),
                        font.clone(),
                        Color32::PLACEHOLDER,
                        width,
                    )
                    .size()
                    .y
            })
        };

        let short = measure("Проверить логи");
        let long = measure(&"Очень длинная задача с подробностями. ".repeat(8));
        assert!(long > short * 3.0, "short={short}, long={long}");
    }

    #[test]
    fn missing_row_height_falls_back_to_minimum() {
        assert_eq!(row_height(&[], 3), LIST_MIN_ROW);
    }

    #[test]
    fn measured_height_matches_painted_task_title() {
        let ctx = egui::Context::default();
        let width = list_text_width(WINDOW_SIZE[0]);
        let text = "#57 GG-P0: блок-пазл — rename Tetris → Block Puzzle, publish + \
                    how-to/scoring — просрочка 1 дн.";
        let font = FontId::proportional(LIST_FONT_SIZE);

        let measured = ctx.fonts_mut(|fonts| {
            fonts
                .layout(text.to_owned(), font.clone(), Color32::PLACEHOLDER, width)
                .size()
                .y
        });

        let mut painted = 0.0;
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(WINDOW_SIZE[0], 1000.0),
                    ))
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = TASK_ROW_SPACING;
                        let mut done = false;
                        ui.add(egui::Checkbox::new(&mut done, ""));
                        ui.allocate_ui_with_layout(
                            Vec2::new(width, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                let resp = ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(text).size(LIST_FONT_SIZE),
                                    )
                                    .wrap(),
                                );
                                painted = resp.rect.height();
                            },
                        );
                        ui.add_space(TASK_CHEVRON_WIDTH);
                        ui.add(
                            egui::Button::new("×")
                                .frame(false)
                                .min_size(Vec2::new(18.0, 18.0)),
                        );
                    });
                },
            );
        });
        output.drop_without_applying_deltas();

        assert!(
            (measured - painted).abs() <= 0.5,
            "measured={measured}, painted={painted}"
        );
    }

    #[test]
    fn default_position_is_inside_monitor() {
        let monitor = Vec2::new(1366.0, 768.0);
        let pos = Hub::default_position(monitor, WINDOW_SIZE);
        assert!(pos.x >= 0.0 && pos.y >= 0.0);
        assert!(pos.x + WINDOW_SIZE[0] <= monitor.x);
        assert!(pos.y + WINDOW_SIZE[1] <= monitor.y);
    }

    #[test]
    fn clamp_keeps_offscreen_position_visible() {
        let monitor = Vec2::new(1920.0, 1080.0);
        let pos = Hub::clamp_to_monitor(Pos2::new(2075.0, 40.0), monitor, WINDOW_SIZE);
        assert!(pos.x + WINDOW_SIZE[0] <= monitor.x);
        assert!(pos.x >= 0.0);
    }
}
