// Р‘РµР· РєРѕРЅСЃРѕР»СЊРЅРѕРіРѕ РѕРєРЅР° РІ СЂРµР»РёР·РЅРѕР№ СЃР±РѕСЂРєРµ.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod autostart;
mod calendar;
mod config;
mod history;
mod mcp;
mod state;
mod update;
mod weather;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2,
};
use std::sync::{Arc, RwLock};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

const REPO_URL: &str = "https://github.com/rebellious2012/AgenaHub";

/// РљР°Рє С‡Р°СЃС‚Рѕ РѕР±РЅРѕРІР»СЏС‚СЊ РїРѕРіРѕРґСѓ Рё РєР°Рє Р±С‹СЃС‚СЂРѕ РїРѕРІС‚РѕСЂСЏС‚СЊ РїРѕРїС‹С‚РєСѓ РїРѕСЃР»Рµ РѕС€РёР±РєРё.
const REFRESH_INTERVAL: Duration = Duration::from_secs(10 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(60);
/// Google Calendar РѕР±РЅРѕРІР»СЏРµРј СЂР°Р· РІ 2 С‡Р°СЃР°: СЃРѕР±С‹С‚РёСЏ РјРµРЅСЏСЋС‚СЃСЏ РЅРµ С‚Р°Рє С‡Р°СЃС‚Рѕ.
const CALENDAR_REFRESH_INTERVAL: Duration = Duration::from_secs(2 * 60 * 60);
/// РћС€РёР±РєСѓ РїСЂРѕР±СѓРµРј РїРѕРІС‚РѕСЂРёС‚СЊ СЂР°РЅСЊС€Рµ, РЅРѕ Р±РµР· СЃРїРµС€РєРё.
const CALENDAR_RETRY_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// Р Р°Р·РјРµСЂ РїР»Р°С€РєРё РІ РѕР±С‹С‡РЅРѕРј СЂРµР¶РёРјРµ.
const WINDOW_SIZE: [f32; 2] = [230.0, 96.0];
/// Р Р°Р·РјРµСЂ РїР°РЅРµР»Рё РЅР°СЃС‚СЂРѕРµРє (РѕРЅР° РІСЃРµРіРґР° РїРѕРґ РїР»Р°С€РєРѕР№ Рё СЃРїРёСЃРєРѕРј).
const SETTINGS_PANEL_SIZE: [f32; 2] = [320.0, 560.0];
const CARD_GAP: f32 = 8.0;

/// РЎС‚СЂРѕРєР° Р·Р°РґР°С‡Рё/СѓРІРµРґРѕРјР»РµРЅРёСЏ: С‚РµРєСЃС‚ РїРµСЂРµРЅРѕСЃРёС‚СЃСЏ, РѕРєРЅРѕ СЂР°СЃС‚С‘С‚ РІРЅРёР·.
const LIST_FONT_SIZE: f32 = 12.5;
const LIST_PADDING: f32 = 10.0;
/// РћС‚СЃС‚СѓРї РјРµР¶РґСѓ СЃС‚СЂРѕРєР°РјРё СЃРїРёСЃРєР°.
const LIST_ROW_GAP: f32 = 6.0;
const LIST_MIN_ROW: f32 = 18.0;
/// РЎРєРѕР»СЊРєРѕ С€РёСЂРёРЅС‹ РїР°РЅРµР»Рё СЃСЉРµРґР°СЋС‚ С‡РµРєР±РѕРєСЃ, РєСЂРµСЃС‚РёРє Рё Р·Р°Р·РѕСЂС‹.
const LIST_CONTROLS_WIDTH: f32 = 98.0;
/// РџРѕР»РѕСЃР° Р·Р°РґР°С‡Рё РЅРµ РґРѕР»Р¶РЅР° РЅР°Р»РµР·Р°С‚СЊ РЅР° РїР°РЅРµР»СЊ Р·Р°РґР°С‡ РІРЅРёР·Сѓ СЌРєСЂР°РЅР°.
const TASKBAR_RESERVE: f32 = 48.0;

/// РЎС‚Р°СЂС‚РѕРІР°СЏ РїРѕР·РёС†РёСЏ, РµСЃР»Рё СЃРѕС…СЂР°РЅС‘РЅРЅРѕР№ РµС‰С‘ РЅРµС‚ (РїСЂР°РІС‹Р№ РІРµСЂС…РЅРёР№ СѓРіРѕР» 1920x1080).
const DEFAULT_POS: [f32; 2] = [1660.0, 40.0];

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

    // Р РµР¶РёРј MCP-СЃРµСЂРІРµСЂР°: С‚РѕС‚ Р¶Рµ exe, РЅРѕ РѕР±С‰Р°РµС‚СЃСЏ РїРѕ stdio Рё РЅРµ РѕС‚РєСЂС‹РІР°РµС‚ РѕРєРЅРѕ.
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

    // РђРІС‚РѕР·Р°РїСѓСЃРє + СЂСѓС‡РЅРѕР№ Р·Р°РїСѓСЃРє РЅРµ РґРѕР»Р¶РЅС‹ РїР»РѕРґРёС‚СЊ РґРІР° РѕРєРЅР°.
    let _instance_guard = match single_instance::acquire() {
        Ok(guard) => guard,
        Err(()) => {
            eprintln!("AgenaHub СѓР¶Рµ Р·Р°РїСѓС‰РµРЅ");
            return;
        }
    };

    if let Err(err) = run_widget() {
        eprintln!("РІРёРґР¶РµС‚: {err}");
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
    // РџРѕР·РёС†РёСЋ Р·Р°РґР°С‘Рј С‚РѕР»СЊРєРѕ РµСЃР»Рё РѕРЅР° СѓР¶Рµ СЃРѕС…СЂР°РЅРµРЅР°. Р”РµС„РѕР»С‚ СЃС‡РёС‚Р°РµРј РѕС‚ РјРѕРЅРёС‚РѕСЂР°
    // РЅР° РїРµСЂРІРѕРј РєР°РґСЂРµ (РІ Р»РѕРіРёС‡РµСЃРєРёС… С‚РѕС‡РєР°С…), С‡С‚РѕР±С‹ РЅР° 1366x768/150% DPI РѕРєРЅРѕ РЅРµ
    // СѓР»РµС‚Р°Р»Рѕ Р·Р° РїСЂРµРґРµР»С‹ СЌРєСЂР°РЅР°.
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

/// Р РµРЅРґРµСЂРёРј С‚РѕР»СЊРєРѕ РЅР° CPU, РїСЂРѕРіСЂР°РјРјРЅС‹Рј СЂР°СЃС‚РµСЂРёР·Р°С‚РѕСЂРѕРј Windows (WARP).
///
/// Р’РёРґР¶РµС‚Сѓ РЅРµ РЅСѓР¶РЅР° 3D-РіСЂР°С„РёРєР°, Р° РІРёРґРµРѕРґСЂР°Р№РІРµСЂ вЂ” Р»РёС€РЅСЏСЏ С‚РѕС‡РєР° РѕС‚РєР°Р·Р°: РїСЂРё РµРіРѕ
/// РїР°РґРµРЅРёРё (TDR, РїРµСЂРµСѓСЃС‚Р°РЅРѕРІРєР°, РѕС‚РІР°Р» GPU) РѕРєРЅРѕ РЅРµ РґРѕР»Р¶РЅРѕ РёСЃС‡РµР·Р°С‚СЊ. РџРѕСЌС‚РѕРјСѓ
/// СЃРѕР·РґР°С‘Рј wgpu-СѓСЃС‚СЂРѕР№СЃС‚РІРѕ РЅР° Р°РґР°РїС‚РµСЂРµ `DeviceType::Cpu`: РѕРЅ СЃС‡РёС‚Р°РµС‚ РІСЃС‘ РІ
/// РѕРїРµСЂР°С‚РёРІРЅРѕР№ РїР°РјСЏС‚Рё, РЅРµ Р·Р°РЅРёРјР°РµС‚ РІРёРґРµРѕРїР°РјСЏС‚СЊ Рё РЅРµ Р·Р°РІРёСЃРёС‚ РѕС‚ РґСЂР°Р№РІРµСЂР°
/// РґРёСЃРєСЂРµС‚РЅРѕР№ РєР°СЂС‚С‹.
///
/// Р’Р°Р¶РЅРѕ: Р°РґР°РїС‚РµСЂС‹ РЅРµ РїРµСЂРµС‡РёСЃР»СЏРµРј, Р° СЃСЂР°Р·Сѓ РїСЂРѕСЃРёРј fallback-Р°РґР°РїС‚РµСЂ вЂ” РёРЅР°С‡Рµ DXGI
/// РїРѕРґРіСЂСѓР¶Р°РµС‚ РїРѕР»СЊР·РѕРІР°С‚РµР»СЊСЃРєРёР№ РґСЂР°Р№РІРµСЂ РІРёРґРµРѕРєР°СЂС‚С‹ РІ РЅР°С€ РїСЂРѕС†РµСЃСЃ (РїСЂРѕРІРµСЂРµРЅРѕ:
/// РїРѕСЏРІР»СЏРµС‚СЃСЏ `nvwgf2umx.dll`), Р° СЌС‚РѕРіРѕ РјС‹ РєР°Рє СЂР°Р· РёР·Р±РµРіР°РµРј.
///
/// Р•СЃР»Рё РїСЂРѕРіСЂР°РјРјРЅРѕРіРѕ Р°РґР°РїС‚РµСЂР° РЅРµС‚, РјРѕР»С‡Р° РѕСЃС‚Р°РІР»СЏРµРј РѕР±С‹С‡РЅС‹Р№ РІС‹Р±РѕСЂ wgpu, С‡С‚РѕР±С‹
/// РІРёРґР¶РµС‚ РІСЃС‘ СЂР°РІРЅРѕ Р·Р°РїСѓСЃС‚РёР»СЃСЏ.
#[cfg(target_os = "windows")]
fn use_cpu_renderer(options: &mut eframe::NativeOptions) {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupExisting};
    use eframe::wgpu;

    // РђРІР°СЂРёР№РЅС‹Р№ РІС‹С…РѕРґ РґР»СЏ РѕС‚Р»Р°РґРєРё: AGENA_HUB_GPU=1 РѕСЃС‚Р°РІР»СЏРµС‚ СЂРµРЅРґРµСЂ РЅР° РІРёРґРµРѕРєР°СЂС‚Рµ.
    if std::env::var_os("AGENA_HUB_GPU").is_some() {
        return;
    }

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        // РўРѕР»СЊРєРѕ DX12: WARP РµСЃС‚СЊ РёРјРµРЅРЅРѕ С‚Р°Рј, Р° Vulkan/GL вЂ” СЌС‚Рѕ СЃРЅРѕРІР° GPU.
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

/// РЎРѕСЃС‚РѕСЏРЅРёРµ РїР°РЅРµР»Рё РЅР°СЃС‚СЂРѕРµРє: РіРѕСЂРѕРґ Рё iCal-Р°РґСЂРµСЃ РєР°Р»РµРЅРґР°СЂСЏ.
#[derive(Default)]
struct SettingsPanel {
    open: bool,
    query: String,
    results: Vec<weather::Place>,
    error: Option<String>,
    /// РџРѕРёСЃРє РіРѕСЂРѕРґР° РІ С„РѕРЅРµ: UI РЅРµ РґРѕР»Р¶РµРЅ Р¶РґР°С‚СЊ СЃРµС‚СЊ.
    rx: Option<Receiver<Result<Vec<weather::Place>, String>>>,
    /// Р§РµСЂРЅРѕРІРёРє РїРѕР»СЏ В«iCal-Р°РґСЂРµСЃВ», СЃРѕС…СЂР°РЅСЏРµС‚СЃСЏ РєРЅРѕРїРєРѕР№.
    calendar_url: String,
}

/// Р Р°Р·РјРµСЂС‹ СЃРїРёСЃРєР° РЅР° С‚РµРєСѓС‰РёР№ РєР°РґСЂ. РЎС‡РёС‚Р°СЋС‚СЃСЏ РґРѕ РѕС‚СЂРёСЃРѕРІРєРё, С‡С‚РѕР±С‹ РѕРєРЅРѕ
/// СѓСЃРїРµР»Рѕ РІС‹СЂР°СЃС‚Рё Рё С‚РµРєСЃС‚ РЅРµ РѕР±СЂРµР·Р°Р»СЃСЏ.
#[derive(Debug, Clone, Default)]
struct ListLayout {
    /// Р’С‹СЃРѕС‚Р° РєР°Р¶РґРѕР№ СЃС‚СЂРѕРєРё: СЃРЅР°С‡Р°Р»Р° Р·Р°РґР°С‡Рё, РїРѕС‚РѕРј СѓРІРµРґРѕРјР»РµРЅРёСЏ.
    heights: Vec<f32>,
    /// Р¤Р°РєС‚РёС‡РµСЃРєР°СЏ РІС‹СЃРѕС‚Р° РїР°РЅРµР»Рё: РјРµРЅСЊС€Рµ РїРѕР»РЅРѕР№, РµСЃР»Рё СѓРїС‘СЂР»РёСЃСЊ РІ СЌРєСЂР°РЅ.
    visible: f32,
    /// РќРµ РІР»РµР·Р»Рѕ РїРѕ РІС‹СЃРѕС‚Рµ СЌРєСЂР°РЅР° вЂ” СЃРїРёСЃРѕРє РјРѕР¶РЅРѕ РїСЂРѕРєСЂСѓС‡РёРІР°С‚СЊ.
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
    /// РљР°РЅР°Р» С„РѕРЅРѕРІРѕРіРѕ Р·Р°РїСЂРѕСЃР° РїРѕРіРѕРґС‹.
    rx: Option<Receiver<Result<weather::Weather, String>>>,
    next_refresh: Instant,
    updated_at: Option<String>,
    /// РџРѕСЃР»РµРґРЅСЏСЏ РёР·РІРµСЃС‚РЅР°СЏ РїРѕР·РёС†РёСЏ РѕРєРЅР° вЂ” С‡С‚РѕР±С‹ СЃРѕС…СЂР°РЅРёС‚СЊ РµС‘ РїСЂРё Р»СЋР±РѕРј СЃРїРѕСЃРѕР±Рµ РІС‹С…РѕРґР°.
    last_position: Option<Pos2>,
    settings: SettingsPanel,
    /// РџРѕР·РёС†РёСЏ РѕРєРЅР° РґРѕ СЂР°СЃРєСЂС‹С‚РёСЏ РЅР°СЃС‚СЂРѕРµРє/СЃРїРёСЃРєР° вЂ” РІРµСЂРЅС‘Рј РµС‘, РєРѕРіРґР° РІСЃС‘ РІР»РµР·РµС‚.
    original_position: Option<Pos2>,
    /// Р—Р°РґР°С‡Рё Рё СѓРІРµРґРѕРјР»РµРЅРёСЏ, РѕР±С‰РёРµ СЃ РїРѕС‚РѕРєРѕРј API.
    shared: state::SharedState,
    /// РЎРЅРёРјРѕРє СЃРѕСЃС‚РѕСЏРЅРёСЏ РЅР° С‚РµРєСѓС‰РёР№ РєР°РґСЂ.
    snapshot: state::Snapshot,
    /// Р“РµРѕРјРµС‚СЂРёСЏ СЃРїРёСЃРєР° Р·Р°РґР°С‡/СѓРІРµРґРѕРјР»РµРЅРёР№ РЅР° С‚РµРєСѓС‰РёР№ РєР°РґСЂ.
    list: ListLayout,
    /// Р‘Р»РёР¶Р°Р№С€РёРµ СЃРѕР±С‹С‚РёСЏ Google Calendar.
    calendar_events: Vec<calendar::Event>,
    calendar_error: Option<String>,
    /// РљР°РЅР°Р» С„РѕРЅРѕРІРѕРіРѕ Р·Р°РїСЂРѕСЃР° РєР°Р»РµРЅРґР°СЂСЏ.
    calendar_rx: Option<Receiver<Result<Vec<calendar::Event>, String>>>,
    next_calendar_refresh: Instant,
    /// РџСЂРѕРІРµСЂРєР° РѕР±РЅРѕРІР»РµРЅРёР№ РЅР° GitHub.
    update_rx: Option<Receiver<Result<Option<update::ReleaseInfo>, String>>>,
    update_status: Option<UpdateStatus>,
    /// Р’РєР»СЋС‡С‘РЅ Р»Рё Р°РІС‚РѕР·Р°РїСѓСЃРє СЃ Windows (HKCU Run).
    autostart_enabled: bool,
    autostart_error: Option<String>,
    /// РћРґРЅРѕРєСЂР°С‚РЅР°СЏ РїСЂРѕРІРµСЂРєР° РїРѕР·РёС†РёРё РЅР° СЃС‚Р°СЂС‚Рµ (РєР»Р°РјРї/РґРµС„РѕР»С‚ РѕС‚ РјРѕРЅРёС‚РѕСЂР°).
    startup_position_checked: bool,
    /// Р–РµР»Р°РµРјС‹Р№ СЂР°Р·РјРµСЂ РѕРєРЅР°: РјРµРЅСЏРµС‚СЃСЏ РІРјРµСЃС‚Рµ СЃ С‡РёСЃР»РѕРј СЃС‚СЂРѕРє.
    last_size: [f32; 2],
}

impl Hub {
    fn new(cc: &eframe::CreationContext<'_>, mut config: config::Config) -> Self {
        // РџСЂРѕР·СЂР°С‡РЅС‹Р№ С„РѕРЅ РѕРєРЅР°: РїР»Р°С€РєСѓ СЂРёСЃСѓРµРј СЃР°РјРё.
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
            Err(err) => eprintln!("API РІРёРґР¶РµС‚Р° РЅРµ Р·Р°РїСѓСЃС‚РёР»СЃСЏ: {err}"),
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
                self.update_status = Some(UpdateStatus::Error("РїСЂРѕРІРµСЂРєР° РѕР±РЅРѕРІР»РµРЅРёР№ РїСЂРµСЂРІР°РЅР°".to_owned()));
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
                // РїРµСЂРµС‡РёС‚Р°РµРј С„Р°РєС‚РёС‡РµСЃРєРѕРµ СЃРѕСЃС‚РѕСЏРЅРёРµ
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
            // Р Р°Р·Р±СѓРґРёС‚СЊ UI, РєРѕРіРґР° РґР°РЅРЅС‹Рµ РїСЂРёС€Р»Рё.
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
                self.calendar_error = Some("С„РѕРЅРѕРІС‹Р№ РїРѕС‚РѕРє РєР°Р»РµРЅРґР°СЂСЏ Р·Р°РІРµСЂС€РёР»СЃСЏ".to_owned());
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

    /// РџРѕР·РёС†РёСЏ РѕРєРЅР° вЂ” С‡Р°СЃС‚СЊ С‚РµС… Р¶Рµ РЅР°СЃС‚СЂРѕРµРє, С‡С‚Рѕ Рё РіРѕСЂРѕРґ.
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
                // Р•С‰С‘ РіСЂСѓР·РёС‚СЃСЏ вЂ” РІРµСЂРЅСѓС‚СЊ РєР°РЅР°Р» РЅР° РјРµСЃС‚Рѕ.
                self.rx = Some(rx);
            }
            Err(TryRecvError::Disconnected) => {
                self.error = Some("С„РѕРЅРѕРІС‹Р№ РїРѕС‚РѕРє Р·Р°РІРµСЂС€РёР»СЃСЏ".to_owned());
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
        // Р Р°Р·РјРµСЂ РѕРєРЅР° РїРѕРґСЃС‚СЂРѕРёС‚ logic() РІ СЃР»РµРґСѓСЋС‰РµРј РєР°РґСЂРµ.
        ctx.request_repaint();
    }

    fn start_search(&mut self, ctx: &egui::Context) {
        if self.settings.rx.is_some() {
            return;
        }

        let query = self.settings.query.trim().to_owned();
        if query.is_empty() {
            self.settings.error = Some("РІРІРµРґРёС‚Рµ РЅР°Р·РІР°РЅРёРµ РіРѕСЂРѕРґР°".to_owned());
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
                    self.settings.error = Some("РіРѕСЂРѕРґ РЅРµ РЅР°Р№РґРµРЅ".to_owned());
                } else {
                    self.settings.results = places;
                }
            }
            Ok(Err(message)) => self.settings.error = Some(message),
            Err(TryRecvError::Empty) => self.settings.rx = Some(rx),
            Err(TryRecvError::Disconnected) => {
                self.settings.error = Some("РїРѕРёСЃРє РїСЂРµСЂРІР°РЅ".to_owned());
            }
        }
    }

    /// РЎРѕС…СЂР°РЅСЏРµС‚ iCal-Р°РґСЂРµСЃ Рё СЃСЂР°Р·Сѓ РїРµСЂРµР·Р°РїСЂР°С€РёРІР°РµС‚ РєР°Р»РµРЅРґР°СЂСЊ.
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

        // РЎС‚Р°СЂС‹Рµ РґР°РЅРЅС‹Рµ РѕС‚РЅРѕСЃСЏС‚СЃСЏ Рє РїСЂРѕС€Р»РѕРјСѓ РіРѕСЂРѕРґСѓ: СЃР±СЂР°СЃС‹РІР°РµРј Рё РіСЂСѓР·РёРј Р·Р°РЅРѕРІРѕ.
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

    /// РЎС‡РёС‚Р°РµС‚ РІС‹СЃРѕС‚С‹ СЃС‚СЂРѕРє Рё РїР°РЅРµР»Рё. РЁРёСЂРёРЅР° Рё С€СЂРёС„С‚ С‚Рµ Р¶Рµ, С‡С‚Рѕ РїСЂРё РѕС‚СЂРёСЃРѕРІРєРµ,
    /// РїРѕСЌС‚РѕРјСѓ С‚РµРєСЃС‚ РїРµСЂРµРЅРѕСЃРёС‚СЃСЏ РЅР° СЃС‚РѕР»СЊРєРѕ Р¶Рµ СЃС‚СЂРѕРє Рё РЅРёС‡РµРіРѕ РЅРµ РѕР±СЂРµР·Р°РµС‚СЃСЏ.
    fn measure_list(&self, ctx: &egui::Context) -> ListLayout {
        let total = self.calendar_events.len() + self.snapshot.row_count();
        if total == 0 {
            return ListLayout::default();
        }

        let text_width = list_text_width(self.layout_width());
        let calendar_width = calendar_text_width(self.layout_width());
        let font = FontId::proportional(LIST_FONT_SIZE);
        let texts = self
            .snapshot
            .tasks
            .iter()
            .map(|task| &task.text)
            .chain(self.snapshot.notifications.iter().map(|note| &note.text));

        let heights: Vec<f32> = ctx.fonts_mut(|fonts| {
            let mut measure = |text: &str, width: f32| {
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
                heights.push(measure(&event.row_text(), calendar_width));
            }
            for text in texts {
                heights.push(measure(text, text_width));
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

        // Р•СЃР»Рё РІСЃС‘ РЅРµ РІР»РµР·Р°РµС‚ РЅР° СЌРєСЂР°РЅ вЂ” РїР°РЅРµР»СЊ СѓР¶РёРјР°РµС‚СЃСЏ, Р° СЃРїРёСЃРѕРє РїСЂРѕРєСЂСѓС‡РёРІР°РµС‚СЃСЏ.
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

    /// РћС‚РїСЂР°РІР»СЏРµС‚ СЂР°Р·РјРµСЂ РѕРєРЅР°, С‚РѕР»СЊРєРѕ РєРѕРіРґР° РѕРЅ СЂРµР°Р»СЊРЅРѕ РёР·РјРµРЅРёР»СЃСЏ.
    fn sync_window_size(&mut self, ctx: &egui::Context, desired: [f32; 2]) {
        if desired == self.last_size {
            return;
        }
        self.last_size = desired;
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::from(desired)));
        self.fit_on_screen(ctx, desired);
    }

    /// РћРєРЅРѕ РЅРµ РґРѕР»Р¶РЅРѕ РІС‹Р»РµР·Р°С‚СЊ Р·Р° СЌРєСЂР°РЅ; РїСЂРё РІРѕР·РІСЂР°С‚Рµ Рє РјРµРЅСЊС€РµРјСѓ СЂР°Р·РјРµСЂСѓ вЂ” РЅР°Р·Р°Рґ.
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

        // Р•СЃР»Рё РѕРєРЅРѕ РІСЂРµРјРµРЅРЅРѕ СЂР°Р·РґРІРёРЅСѓР»Рё (РЅР°СЃС‚СЂРѕР№РєРё/СЃРїРёСЃРѕРє) Рё С‚РµРїРµСЂСЊ РѕРЅРѕ СЃРЅРѕРІР° РІР»РµР·Р°РµС‚
        // РІ РёСЃС…РѕРґРЅРѕРµ РјРµСЃС‚Рѕ вЂ” РІРµСЂРЅСѓС‚СЊ РµРіРѕ.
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

    /// Р”РµС„РѕР»С‚РЅР°СЏ РїРѕР·РёС†РёСЏ: РІРµСЂС…РЅРёР№ РїСЂР°РІС‹Р№ СѓРіРѕР» СЂР°Р±РѕС‡РµРіРѕ РјРѕРЅРёС‚РѕСЂР° (Р»РѕРіРёС‡РµСЃРєРёРµ С‚РѕС‡РєРё).
    fn default_position(monitor: Vec2, size: [f32; 2]) -> Pos2 {
        Pos2::new(
            (monitor.x - size[0] - 24.0).max(CARD_GAP),
            40.0_f32.min((monitor.y - size[1] - CARD_GAP).max(CARD_GAP)).max(CARD_GAP),
        )
    }

    /// РљР»Р°РјРї РїСЂРѕРёР·РІРѕР»СЊРЅРѕР№ РїРѕР·РёС†РёРё РІ РІРёРґРёРјСѓСЋ РѕР±Р»Р°СЃС‚СЊ РјРѕРЅРёС‚РѕСЂР°.
    fn clamp_to_monitor(pos: Pos2, monitor: Vec2, size: [f32; 2]) -> Pos2 {
        Pos2::new(
            pos.x.min(monitor.x - size[0] - CARD_GAP).max(CARD_GAP),
            pos.y.min(monitor.y - size[1] - CARD_GAP).max(CARD_GAP),
        )
    }

    /// РџРµСЂРІС‹Р№ РєР°РґСЂ: РІС‹Р±СЂР°С‚СЊ Р±РµР·РѕРїР°СЃРЅСѓСЋ СЃС‚Р°СЂС‚РѕРІСѓСЋ РїРѕР·РёС†РёСЋ Рё СЃРѕС…СЂР°РЅРёС‚СЊ РµС‘.
    /// Р’РѕР·РІСЂР°С‰Р°РµС‚ true, РєРѕРіРґР° СЂРµС€РµРЅРёРµ РїСЂРёРЅСЏС‚Рѕ (РµСЃС‚СЊ РґР°РЅРЅС‹Рµ РјРѕРЅРёС‚РѕСЂР°).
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
            // РџРѕР·РёС†РёСЏ РЅРµ СЃРѕС…СЂР°РЅРµРЅР°, РЅРѕ РћРЎ/РєРѕРјРїРѕР·РёС‚РѕСЂ СѓР¶Рµ РїРѕСЃС‚Р°РІРёР» РѕРєРЅРѕ вЂ” РєР»Р°РјРїРёРј РµС‘.
            let clamped = Self::clamp_to_monitor(pos, monitor, size);
            // Р•СЃР»Рё РѕРєРЅРѕ РѕРєР°Р·Р°Р»РѕСЃСЊ СЃРѕРІСЃРµРј РІРЅРµ СЌРєСЂР°РЅР° (С‚РёРїРёС‡РЅС‹Р№ СЃР»СѓС‡Р°Р№ "СѓР»РµС‚РµР»Рѕ РІРїСЂР°РІРѕ"),
            // Р±РµСЂС‘Рј РґРµС„РѕР»С‚ РѕС‚ РјРѕРЅРёС‚РѕСЂР°, Р° РЅРµ РјСѓСЃРѕСЂРЅСѓСЋ РєРѕРѕСЂРґРёРЅР°С‚Сѓ.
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
        // РЎРѕС…СЂР°РЅСЏРµРј СЃСЂР°Р·Сѓ, С‡С‚РѕР±С‹ РїРѕСЃР»Рµ СЃРјРµРЅС‹ СЂР°Р·СЂРµС€РµРЅРёСЏ РЅРµ РїРѕС‚РµСЂСЏС‚СЊ РёСЃРїСЂР°РІР»РµРЅРЅСѓСЋ РїРѕР·РёС†РёСЋ.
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

        // РљРЅРѕРїРєР° РЅР°СЃС‚СЂРѕРµРє: С€РµСЃС‚РµСЂС‘РЅРєР° РІ РїСЂР°РІРѕРј РІРµСЂС…РЅРµРј СѓРіР»Сѓ РїР»Р°С€РєРё.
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
            "Р—Р°РєСЂС‹С‚СЊ РЅР°СЃС‚СЂРѕР№РєРё"
        } else {
            "РќР°СЃС‚СЂРѕР№РєРё"
        };
        gear.on_hover_text(gear_hint);

        // РџРµСЂРµС‚Р°СЃРєРёРІР°РЅРёРµ Р±РµР·СЂР°РјРѕС‡РЅРѕРіРѕ РѕРєРЅР° Р·Р° РїР»Р°С€РєСѓ, РЅРѕ РЅРµ Р·Р° РєРЅРѕРїРєСѓ РЅР°СЃС‚СЂРѕРµРє.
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
            // РџРѕР»СЊР·РѕРІР°С‚РµР»СЊ СЃР°Рј РІС‹Р±СЂР°Р» РјРµСЃС‚Рѕ вЂ” РЅРµ РІРѕР·РІСЂР°С‰Р°РµРј СЃС‚Р°СЂРѕРµ.
            self.original_position = None;
            self.save_config();
        }

        // РџРѕРґСЂРѕР±РЅРѕСЃС‚Рё РїРѕ РЅР°РІРµРґРµРЅРёСЋ, С‡С‚РѕР±С‹ РїР»Р°С€РєР° РѕСЃС‚Р°РІР°Р»Р°СЃСЊ РєРѕРјРїР°РєС‚РЅРѕР№.
        if let Some(w) = &self.weather {
            let detail = format!(
                "РѕС‰СѓС‰Р°РµС‚СЃСЏ {:.0}В°, РІРµС‚РµСЂ {:.0} РєРј/С‡\nРґР°РЅРЅС‹Рµ РЅР° {}",
                w.feels_like,
                w.wind_kmh,
                w.time.replace('T', " ")
            );
            response.clone().on_hover_text(detail);
        }

        response.context_menu(|ui| {
            let settings_label = if self.settings.open {
                "Р—Р°РєСЂС‹С‚СЊ РЅР°СЃС‚СЂРѕР№РєРё"
            } else {
                "РќР°СЃС‚СЂРѕР№РєРёвЂ¦"
            };
            if ui.button(settings_label).clicked() {
                self.set_settings_open(&ctx, !self.settings.open);
                ui.close();
            }
            if ui.button("РћР±РЅРѕРІРёС‚СЊ РїРѕРіРѕРґСѓ").clicked() {
                self.next_refresh = Instant::now();
                self.rx = None;
                ui.close();
            }

            ui.separator();
            match &self.update_status {
                Some(UpdateStatus::Available { version, url }) => {
                    let url = url.clone();
                    let label = format!("РЎРєР°С‡Р°С‚СЊ РѕР±РЅРѕРІР»РµРЅРёРµ v{version}");
                    if ui.button(egui::RichText::new(label).color(COLOR_NOTIFICATION)).clicked() {
                        self.open_url(&ctx, &url);
                        ui.close();
                    }
                }
                Some(UpdateStatus::Checking) => {
                    ui.add_enabled(false, egui::Button::new("РџСЂРѕРІРµСЂРєР° РѕР±РЅРѕРІР»РµРЅРёР№вЂ¦"));
                }
                _ => {
                    if ui.button("РџСЂРѕРІРµСЂРёС‚СЊ РѕР±РЅРѕРІР»РµРЅРёСЏ").clicked() {
                        self.spawn_update_check(&ctx);
                        ui.close();
                    }
                }
            }
            if ui.button("РћС‚РєСЂС‹С‚СЊ СЃС‚СЂР°РЅРёС†Сѓ РїСЂРѕРµРєС‚Р°").clicked() {
                self.open_url(&ctx, REPO_URL);
                ui.close();
            }

            ui.separator();
            if ui.button("Р’С‹С…РѕРґ").clicked() {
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
            None if self.error.is_some() => ("вЂў", "РЅРµС‚ СЃРІСЏР·Рё"),
            None => ("вЂў", "Р·Р°РіСЂСѓР·РєР°вЂ¦"),
        };
        let temp = match &self.weather {
            Some(w) => format!("{:.0}В°", w.temp),
            None => "вЂ”".to_owned(),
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
            format!("{} В· {description}", self.config.city),
            FontId::proportional(12.0),
            Color32::from_rgb(186, 192, 201),
        );

        let footer = if let Some(error) = &self.error {
            let short: String = error.chars().take(34).collect();
            format!("РѕС€РёР±РєР°: {short}")
        } else if let Some(time) = &self.updated_at {
            format!("РѕР±РЅРѕРІР»РµРЅРѕ РІ {time}")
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
                egui::RichText::new("РќР°СЃС‚СЂРѕР№РєРё")
                    .size(14.0)
                    .strong()
                    .color(COLOR_TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close_button = ui.add(
                    egui::Button::new(egui::RichText::new("Г—").size(16.0))
                        .frame(false)
                        .min_size(Vec2::new(20.0, 20.0)),
                );
                if close_button.on_hover_text("Р—Р°РєСЂС‹С‚СЊ").clicked() {
                    close = true;
                }
            });
        });

        ui.add_space(8.0);
        ui.label(egui::RichText::new("Р“РѕСЂРѕРґ").size(11.0).color(COLOR_MUTED));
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
                    .hint_text("РЅР°Р·РІР°РЅРёРµ РіРѕСЂРѕРґР°")
                    .desired_width(width)
                    .margin(Vec2::new(6.0, 4.0)),
            );
            submit = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui
                .add_sized([62.0, 26.0], egui::Button::new("РќР°Р№С‚Рё"))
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
            ui.label(egui::RichText::new("РїРѕРёСЃРєвЂ¦").size(11.5).color(COLOR_MUTED));
        } else if let Some(error) = &self.settings.error {
            ui.add(egui::Label::new(
                egui::RichText::new(error).size(11.5).color(COLOR_ERROR),
            ));
        } else if self.settings.results.is_empty() {
            ui.add(egui::Label::new(
                egui::RichText::new("РІРІРµРґРёС‚Рµ РіРѕСЂРѕРґ Рё РЅР°Р¶РјРёС‚Рµ В«РќР°Р№С‚РёВ»")
                    .size(11.0)
                    .color(COLOR_MUTED),
            ));
        } else {
            // РљР»РѕРЅ, С‡С‚РѕР±С‹ РјРѕР¶РЅРѕ Р±С‹Р»Рѕ РјРµРЅСЏС‚СЊ РЅР°СЃС‚СЂРѕР№РєРё РїСЂСЏРјРѕ РёР· С†РёРєР»Р°.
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
            ("РЅРµ РїРѕРґРєР»СЋС‡С‘РЅ: РІСЃС‚Р°РІСЊС‚Рµ СЃРµРєСЂРµС‚РЅС‹Р№ iCal-Р°РґСЂРµСЃ".to_owned(), COLOR_MUTED)
        } else if let Some(error) = &self.calendar_error {
            (ellipsize(error, 48), COLOR_ERROR)
        } else {
            (
                format!("РїРѕРґРєР»СЋС‡С‘РЅ В· СЃРѕР±С‹С‚РёР№: {}", self.calendar_events.len()),
                COLOR_MUTED,
            )
        };
        ui.label(egui::RichText::new(status).size(11.0).color(status_color));
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 76.0).max(80.0);
            ui.add(
                egui::TextEdit::singleline(&mut self.settings.calendar_url)
                    .hint_text("https://вЂ¦/basic.ics")
                    .desired_width(width)
                    .margin(Vec2::new(6.0, 4.0)),
            )
            .on_hover_text(
                "Google Calendar в†’ РќР°СЃС‚СЂРѕР№РєРё РєР°Р»РµРЅРґР°СЂСЏ в†’ В«РЎРµРєСЂРµС‚РЅС‹Р№ Р°РґСЂРµСЃ РІ С„РѕСЂРјР°С‚Рµ iCalВ»",
            );
            if ui
                .add_sized([70.0, 26.0], egui::Button::new("РЎРѕС…СЂР°РЅРёС‚СЊ"))
                .clicked()
            {
                self.save_calendar_url(ctx);
            }
        });

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label(egui::RichText::new("РџСЂРёР»РѕР¶РµРЅРёРµ").size(11.0).color(COLOR_MUTED));
        let mut autostart = self.autostart_enabled;
        if ui.checkbox(&mut autostart, "Р—Р°РїСѓСЃРєР°С‚СЊ РІРјРµСЃС‚Рµ СЃ Windows").changed() {
            self.toggle_autostart();
        }
        if let Some(err) = &self.autostart_error {
            ui.label(egui::RichText::new(err).size(10.5).color(COLOR_ERROR));
        }

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("Р’РµСЂСЃРёСЏ v{}", env!("CARGO_PKG_VERSION"))).size(10.5).color(COLOR_MUTED));
            if ui.small_button("РџСЂРѕРІРµСЂРёС‚СЊ РѕР±РЅРѕРІР»РµРЅРёСЏ").clicked() {
                self.spawn_update_check(ctx);
            }
        });

        match &self.update_status {
            Some(UpdateStatus::Checking) => {
                ui.label(egui::RichText::new("РџСЂРѕРІРµСЂРєР° РѕР±РЅРѕРІР»РµРЅРёР№вЂ¦").size(10.5).color(COLOR_MUTED));
            }
            Some(UpdateStatus::UpToDate) => {
                ui.label(egui::RichText::new("РЈСЃС‚Р°РЅРѕРІР»РµРЅР° РїРѕСЃР»РµРґРЅСЏСЏ РІРµСЂСЃРёСЏ.").size(10.5).color(COLOR_MUTED));
            }
            Some(UpdateStatus::Available { version, url }) => {
                let url = url.clone();
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("Р”РѕСЃС‚СѓРїРЅР° v{version}")).size(10.5).color(COLOR_NOTIFICATION));
                    if ui.small_button("РЎРєР°С‡Р°С‚СЊ").clicked() {
                        self.open_url(ctx, &url);
                    }
                });
            }
            Some(UpdateStatus::Error(err)) => {
                ui.label(egui::RichText::new(ellipsize(err, 60)).size(10.5).color(COLOR_ERROR));
            }
            None => {}
        }

        if ui.small_button("РћС‚РєСЂС‹С‚СЊ СЃС‚СЂР°РЅРёС†Сѓ РїСЂРѕРµРєС‚Р° РЅР° GitHub").clicked() {
            self.open_url(ctx, REPO_URL);
        }

        ui.add_space(8.0);
        if ui
            .add_sized([ui.available_width(), 26.0], egui::Button::new("Р—Р°РєСЂС‹С‚СЊ"))
            .clicked()
        {
            close = true;
        }

        if close {
            self.set_settings_open(ctx, false);
        }
    }
}

impl eframe::App for Hub {
    /// РўР°Р№РјРµСЂС‹, РѕРїСЂРѕСЃ СЃРµС‚Рё Рё Р·Р°РєСЂС‹С‚РёРµ вЂ” РІСЃС‘, С‡С‚Рѕ РЅРµ СЂРёСЃСѓРµС‚.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.last_position = ctx.input(|i| i.viewport().outer_rect).map(|r| r.min);

        // РџРµСЂРІС‹Р№ РєР°РґСЂ(С‹): РµСЃР»Рё РїРѕР·РёС†РёСЏ РЅРµ СЃРѕС…СЂР°РЅРµРЅР° вЂ” СЃС‚Р°РІРёРј РґРµС„РѕР»С‚ РѕС‚ С‚РµРєСѓС‰РµРіРѕ РјРѕРЅРёС‚РѕСЂР°;
        // РµСЃР»Рё СЃРѕС…СЂР°РЅРµРЅР°/РїСЂРёС€Р»Р° РѕС‚ РћРЎ вЂ” РєР»Р°РјРїРёРј РІ РІРёРґРёРјСѓСЋ РѕР±Р»Р°СЃС‚СЊ (СЃРјРµРЅР° СЂР°Р·СЂРµС€РµРЅРёСЏ,
        // РѕС‚РєР»СЋС‡РµРЅРёРµ РІС‚РѕСЂРѕРіРѕ РјРѕРЅРёС‚РѕСЂР°, DPI). РЎРѕС…СЂР°РЅСЏРµРј С„Р°РєС‚РёС‡РµСЃРєСѓСЋ РїРѕР·РёС†РёСЋ СЃСЂР°Р·Сѓ,
        // Р° РЅРµ С‚РѕР»СЊРєРѕ РїРѕСЃР»Рµ РїРµСЂРµС‚Р°СЃРєРёРІР°РЅРёСЏ.
        if !self.startup_position_checked {
            self.startup_position_checked = self.ensure_initial_position(ctx);
        }

        // Р—Р°РєРѕРЅС‡РёРІС€РµРµСЃСЏ СЃРѕР±С‹С‚РёРµ РЅРµ РґРѕР»Р¶РЅРѕ РІРёСЃРµС‚СЊ РґРѕ СЃР»РµРґСѓСЋС‰РµРіРѕ РѕРїСЂРѕСЃР° РєР°Р»РµРЅРґР°СЂСЏ.
        let now = chrono::Local::now();
        self.calendar_events.retain(|event| event.end > now);

        self.snapshot = state::snapshot(&self.shared);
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

        // РќР° РїСЂРѕРіСЂР°РјРјРЅРѕРј СЂРµРЅРґРµСЂРµ (WARP) РєР°Р¶РґС‹Р№ РєР°РґСЂ СЃС‚РѕРёС‚ РґРѕСЂРѕРіРѕ, РїРѕСЌС‚РѕРјСѓ СЂРёСЃСѓРµРј
        // С‚РѕР»СЊРєРѕ РєРѕРіРґР° РµСЃС‚СЊ РїРѕРІРѕРґ: РёРґС‘С‚ СЃРµС‚РµРІРѕР№ Р·Р°РїСЂРѕСЃ РёР»Рё РёСЃС‚С‘Рє Р±Р»РёР¶Р°Р№С€РёР№ С‚Р°Р№РјРµСЂ.
        let wake_in = if self.rx.is_some()
            || self.settings.rx.is_some()
            || self.calendar_rx.is_some()
            || self.update_rx.is_some()
        {
            Duration::from_millis(120)
        } else {
            let now = Instant::now();
            // Р‘Р»РёР¶Р°Р№С€РёР№ РґРµРґР»Р°Р№РЅ РѕРїСЂРѕСЃР°, РЅРѕ РЅРµ СЂРµР¶Рµ СЂР°Р·Р° РІ РјРёРЅСѓС‚Сѓ: СЃРѕР±С‹С‚РёРµ
            // РєР°Р»РµРЅРґР°СЂСЏ РјРѕР¶РµС‚ Р·Р°РєРѕРЅС‡РёС‚СЊСЃСЏ, Рё РєР°СЂС‚РѕС‡РєР° РґРѕР»Р¶РЅР° СЌС‚Рѕ Р·Р°РјРµС‚РёС‚СЊ.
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

    /// РЎРѕС…СЂР°РЅРёС‚СЊ РїРѕР·РёС†РёСЋ РїСЂРё Р·Р°РєСЂС‹С‚РёРё Р»СЋР±С‹Рј СЃРїРѕСЃРѕР±РѕРј (Alt+F4, РјРµРЅСЋ, Esc).
    fn on_exit(&mut self) {
        self.save_config();
    }

    /// РџРѕР»РЅРѕСЃС‚СЊСЋ РїСЂРѕР·СЂР°С‡РЅС‹Р№ С„РѕРЅ: РІРёРґРЅР° С‚РѕР»СЊРєРѕ РЅР°С€Р° РєР°СЂС‚РѕС‡РєР°.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

fn paint_task_row(
    ui: &mut egui::Ui,
    shared: &state::SharedState,
    task: &state::Task,
    ctx: &egui::Context,
    text_width: f32,
    row_height: f32,
) {
    ui.push_id(&task.id, |ui| {
        ui.horizontal_top(|ui| {
            let mut done = task.done;
            if ui.add(egui::Checkbox::new(&mut done, "")).changed() {
                state::set_task_done(shared, &task.id, done);
                ctx.request_repaint();
            }

            let text = egui::RichText::new(&task.text).size(LIST_FONT_SIZE);
            let text = if task.done {
                text.strikethrough().color(COLOR_MUTED)
            } else {
                text.color(COLOR_TEXT)
            };

            ui.allocate_ui_with_layout(
                Vec2::new(text_width, row_height),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.add(egui::Label::new(text).wrap().selectable(false));
                },
            );

            if ui
                .add(
                    egui::Button::new(egui::RichText::new("Г—").size(13.0))
                        .frame(false)
                        .min_size(Vec2::new(18.0, 18.0)),
                )
                .on_hover_text("РЈРґР°Р»РёС‚СЊ Р·Р°РґР°С‡Сѓ")
                .clicked()
            {
                state::delete_task(shared, &task.id);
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
        &format!("{} В· ", event.when()),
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
                egui::RichText::new("вЂў")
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
                    egui::Button::new(egui::RichText::new("Г—").size(13.0))
                        .frame(false)
                        .min_size(Vec2::new(18.0, 18.0)),
                )
                .on_hover_text("РЈР±СЂР°С‚СЊ СѓРІРµРґРѕРјР»РµРЅРёРµ")
                .clicked()
            {
                state::delete_notification(shared, &note.id);
                ctx.request_repaint();
            }
        });
    });
}

/// РЁРёСЂРёРЅР°, РєРѕС‚РѕСЂСѓСЋ СЂРµР°Р»СЊРЅРѕ РјРѕР¶РµС‚ Р·Р°РЅСЏС‚СЊ С‚РµРєСЃС‚ СЃС‚СЂРѕРєРё (С‡РµРєР±РѕРєСЃ, РєСЂРµСЃС‚РёРє, Р·Р°Р·РѕСЂС‹).
fn list_text_width(panel_width: f32) -> f32 {
    (panel_width - LIST_CONTROLS_WIDTH).max(80.0)
}

/// РЈ СЃРѕР±С‹С‚РёР№ РєР°Р»РµРЅРґР°СЂСЏ РЅРµС‚ С‡РµРєР±РѕРєСЃР° Рё РєСЂРµСЃС‚РёРєР° вЂ” РґРѕСЃС‚СѓРїРЅР° РїРѕС‡С‚Рё РІСЃСЏ С€РёСЂРёРЅР°.
fn calendar_text_width(panel_width: f32) -> f32 {
    (panel_width - 28.0).max(80.0)
}

fn row_height(heights: &[f32], index: usize) -> f32 {
    heights.get(index).copied().unwrap_or(LIST_MIN_ROW)
}

/// РџСЂРµРґРµР» РІС‹СЃРѕС‚С‹ РѕРєРЅР°: СЌРєСЂР°РЅ РјРёРЅСѓСЃ РїР°РЅРµР»СЊ Р·Р°РґР°С‡ Рё РїРѕР»СЏ.
fn max_window_height(ctx: &egui::Context) -> f32 {
    match ctx.input(|i| i.viewport().monitor_size) {
        Some(size) => (size.y - TASKBAR_RESERVE - CARD_GAP * 2.0)
            .max(WINDOW_SIZE[1] + LIST_PADDING * 2.0 + LIST_MIN_ROW),
        None => f32::INFINITY,
    }
}

/// РЁРµСЃС‚РµСЂС‘РЅРєР° Р±РµР· Р·Р°РІРёСЃРёРјРѕСЃС‚Рё РѕС‚ С‚РѕРіРѕ, РµСЃС‚СЊ Р»Рё РЅСѓР¶РЅС‹Р№ РіР»РёС„ РІ С€СЂРёС„С‚Рµ.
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

/// РћР±СЂРµР·Р°РµС‚ РґР»РёРЅРЅСѓСЋ РїРѕРґРїРёСЃСЊ, С‡С‚РѕР±С‹ РѕРЅР° РІР»РµР·Р°Р»Р° РІ РєРЅРѕРїРєСѓ/СЃС‚СЂРѕРєСѓ.
fn ellipsize(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

mod single_instance {
    /// Р“Р°СЂР°РЅС‚РёСЏ РѕРґРЅРѕРіРѕ СЌРєР·РµРјРїР»СЏСЂР° GUI (Windows named mutex).
    /// РћСЃРІРѕР±РѕР¶РґР°РµС‚СЃСЏ РћРЎ Р°РІС‚РѕРјР°С‚РёС‡РµСЃРєРё РїСЂРё РІС‹С…РѕРґРµ РїСЂРѕС†РµСЃСЃР°, РґР°Р¶Рµ РїСЂРё РєСЂСЌС€Рµ.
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

        let short = measure("РџСЂРѕРІРµСЂРёС‚СЊ Р»РѕРіРё");
        let long = measure(&"РћС‡РµРЅСЊ РґР»РёРЅРЅР°СЏ Р·Р°РґР°С‡Р° СЃ РїРѕРґСЂРѕР±РЅРѕСЃС‚СЏРјРё. ".repeat(8));
        assert!(long > short * 3.0, "short={short}, long={long}");
    }

    #[test]
    fn missing_row_height_falls_back_to_minimum() {
        assert_eq!(row_height(&[], 3), LIST_MIN_ROW);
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
