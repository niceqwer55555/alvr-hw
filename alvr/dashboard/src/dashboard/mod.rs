mod components;

use self::components::{
    DevicesTab, LogsTab, NotificationBar, SettingsTab, SetupWizard, SetupWizardRequest,
};
use crate::{
    DataSources,
    dashboard::components::{CloseAction, NewVersionPopup, StatisticsTab},
};
use alvr_common::{
    LogEntry,
    parking_lot::{Condvar, Mutex},
};
use alvr_events::EventType;
use alvr_gui_common::{i18n::{self, Language, tr}, theme};
use alvr_packets::{ClientConnectionsAction, PathValuePair};
use alvr_session::SessionConfig;
use eframe::egui::{
    self, Align, CentralPanel, Direction, Frame, Layout, Margin, Panel, RichText, ScrollArea, Ui,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

#[derive(Serialize, Deserialize, Debug)]
pub enum ServerRequest {
    Log(LogEntry),
    GetSession,
    UpdateSession(Box<SessionConfig>),
    SetSessionValues(Vec<PathValuePair>),
    UpdateClientList {
        hostname: String,
        action: ClientConnectionsAction,
    },
    CaptureFrame,
    InsertIdr,
    StartRecording,
    StopRecording,
    AddFirewallRules,
    RemoveFirewallRules,
    GetDriverList,
    RegisterAlvrDriver,
    UnregisterDriver(PathBuf),
    RestartSteamvr,
    ShutdownSteamvr,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Tab {
    Devices,
    Statistics,
    Settings,
    #[cfg(not(target_arch = "wasm32"))]
    Installation,
    #[cfg(not(target_arch = "wasm32"))]
    GameLibrary,
    Logs,
    Debug,
    About,
}

pub struct Dashboard {
    data_sources: DataSources,
    just_opened: bool,
    server_restarting: Arc<Mutex<bool>>,
    server_restarting_condvar: Arc<Condvar>,
    selected_tab: Tab,
    tab_labels: BTreeMap<Tab, String>,
    connections_tab: DevicesTab,
    statistics_tab: StatisticsTab,
    settings_tab: SettingsTab,
    #[cfg(not(target_arch = "wasm32"))]
    installation_tab: components::InstallationTab,
    #[cfg(not(target_arch = "wasm32"))]
    game_library_tab: components::GameLibraryTab,
    logs_tab: LogsTab,
    notification_bar: NotificationBar,
    setup_wizard: SetupWizard,
    new_version_popup: Option<components::NewVersionPopup>,
    setup_wizard_open: bool,
    session: Option<SessionConfig>,
    language: Language,
}

impl Dashboard {
    pub fn new(creation_context: &eframe::CreationContext<'_>, data_sources: DataSources) -> Self {
        // 注册中文字体作为 fallback：egui 默认字体不含 CJK 字形，中文会显示成方块。
        // 字体子集覆盖 GB2312 常用字与界面词条，嵌入二进制以便离线/跨平台使用。
        {
            use egui::{FontDefinitions, FontFamily, FontData};
            let mut fonts = FontDefinitions::default();
            fonts.font_data.insert(
                "alvr-hw-cjk".to_owned(),
                FontData::from_static(include_bytes!("../../resources/NotoSansSC-subset.otf")).into(),
            );
            // 置于 family 首位：该字体同时含 ASCII 与中文，所有文字统一由它渲染，
            // 确保中文不会出现方块（egui 默认字体只有 ProggyVector，不含 CJK 字形）。
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, "alvr-hw-cjk".to_owned());
            }
            creation_context.egui_ctx.set_fonts(fonts);
        }

        alvr_gui_common::theme::set_theme(&creation_context.egui_ctx);

        data_sources.request(ServerRequest::GetSession);

        Self {
            data_sources,
            just_opened: true,
            server_restarting: Arc::new(Mutex::new(false)),
            server_restarting_condvar: Arc::new(Condvar::new()),
            selected_tab: Tab::Devices,
            tab_labels: [
                (Tab::Devices, tr("🔌  Devices")),
                (Tab::Statistics, tr("📈  Statistics")),
                (Tab::Settings, tr("🔧  Settings")),
                #[cfg(not(target_arch = "wasm32"))]
                (Tab::Installation, tr("💾  Installation")),
                #[cfg(not(target_arch = "wasm32"))]
                (Tab::GameLibrary, tr("🎮  Games")),
                (Tab::Logs, tr("📝  Logs")),
                (Tab::Debug, tr("🐞  Debug")),
                (Tab::About, tr("ℹ  About")),
            ]
            .into_iter()
            .collect(),
            connections_tab: DevicesTab::new(),
            statistics_tab: StatisticsTab::new(),
            settings_tab: SettingsTab::new(),
            #[cfg(not(target_arch = "wasm32"))]
            installation_tab: components::InstallationTab::new(),
            #[cfg(not(target_arch = "wasm32"))]
            game_library_tab: components::GameLibraryTab::new(),
            logs_tab: LogsTab::new(),
            notification_bar: NotificationBar::new(),
            setup_wizard: SetupWizard::new(),
            setup_wizard_open: false,
            session: None,
            new_version_popup: None,
            language: i18n::current_language(),
        }
    }

    /// 语言变化时刷新所有标签页标题。
    fn refresh_tab_labels(&mut self) {
        self.tab_labels.clear();
        self.tab_labels.extend([
            (Tab::Devices, tr("🔌  Devices")),
            (Tab::Statistics, tr("📈  Statistics")),
            (Tab::Settings, tr("🔧  Settings")),
            #[cfg(not(target_arch = "wasm32"))]
            (Tab::Installation, tr("💾  Installation")),
            #[cfg(not(target_arch = "wasm32"))]
            (Tab::GameLibrary, tr("🎮  Games")),
            (Tab::Logs, tr("📝  Logs")),
            (Tab::Debug, tr("🐞  Debug")),
            (Tab::About, tr("ℹ  About")),
        ]);
    }

    // This call may block
    fn restart_steamvr(&self, requests: &mut Vec<ServerRequest>) {
        requests.push(ServerRequest::RestartSteamvr);

        let mut server_restarting_lock = self.server_restarting.lock();

        if *server_restarting_lock {
            self.server_restarting_condvar
                .wait(&mut server_restarting_lock);
        }

        *server_restarting_lock = true;

        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn({
            let server_restarting = Arc::clone(&self.server_restarting);
            let condvar = Arc::clone(&self.server_restarting_condvar);
            move || {
                crate::steamvr_launcher::LAUNCHER.lock().restart_steamvr();

                *server_restarting.lock() = false;
                condvar.notify_one();
            }
        });
    }
}

impl eframe::App for Dashboard {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let mut requests = vec![];

        // 语言切换后刷新标签页标题
        if self.language != i18n::current_language() {
            self.language = i18n::current_language();
            self.refresh_tab_labels();
        }

        let connected_to_server = self.data_sources.server_connected();

        while let Some(event) = self.data_sources.poll_event() {
            self.logs_tab.push_event(event.inner.clone());

            match event.inner.event_type {
                EventType::Log(log_event) => {
                    self.notification_bar
                        .push_notification(log_event, event.from_dashboard);
                }
                EventType::GraphStatistics(graph_statistics) => self
                    .statistics_tab
                    .update_graph_statistics(graph_statistics),
                EventType::StatisticsSummary(statistics) => {
                    self.statistics_tab.update_statistics(statistics)
                }
                EventType::Session(session) => {
                    let settings = session.to_settings();

                    self.connections_tab.update_client_list(&session);
                    self.settings_tab.update_session(&session.session_settings);
                    self.logs_tab.update_settings(&settings);
                    self.notification_bar.update_settings(&settings);
                    if self.just_opened {
                        if settings.extra.open_setup_wizard {
                            self.setup_wizard_open = true;
                        }

                        self.just_opened = false;
                    }

                    self.session = Some(*session);
                }
                EventType::ServerRequestsSelfRestart => self.restart_steamvr(&mut requests),
                #[cfg(not(target_arch = "wasm32"))]
                EventType::DriversList(list) => self.installation_tab.update_drivers(list),
                EventType::Adb(adb_event) => self
                    .connections_tab
                    .update_adb_download_progress(adb_event.download_progress),
                EventType::NewVersionFound { version, message } => {
                    self.new_version_popup = Some(NewVersionPopup::new(version, message));
                }
                EventType::DebugGroup { .. }
                | EventType::Tracking(_)
                | EventType::Buttons(_)
                | EventType::Haptics(_) => (),
            }
        }

        if *self.server_restarting.lock() {
            CentralPanel::default().show(ui, |ui| {
                // todo: find a way to center both vertically and horizontally
                ui.vertical_centered(|ui| {
                    ui.add_space(100.0);
                    ui.heading(RichText::new(tr("SteamVR is restarting")).size(30.0));
                });
            });

            return;
        }

        self.notification_bar.ui(ui);

        if self.setup_wizard_open {
            CentralPanel::default().show(ui, |ui| {
                if let Some(request) = self.setup_wizard.ui(ui) {
                    match request {
                        SetupWizardRequest::ServerRequest(request) => {
                            requests.push(request);
                        }
                        SetupWizardRequest::Close { finished } => {
                            if finished {
                                requests.push(ServerRequest::SetSessionValues(vec![
                                    PathValuePair {
                                        path: alvr_packets::parse_path(
                                            "session_settings.extra.open_setup_wizard",
                                        )
                                        .unwrap(),
                                        value: serde_json::Value::Bool(false),
                                    },
                                ]))
                            }

                            self.setup_wizard_open = false;
                        }
                    }
                }
            });
        } else {
            Panel::left("side_panel")
                .resizable(false)
                .frame(
                    Frame::new()
                        .fill(theme::LIGHTER_BG)
                        .inner_margin(Margin::same(7)),
                )
                .exact_size(160.0)
                .show(ui, |ui| {
                    ui.with_layout(Layout::top_down_justified(Align::Center), |ui| {
                        ui.add_space(13.0);
                        ui.heading(RichText::new("ALVR").size(25.0).strong());
                        egui::warn_if_debug_build(ui);
                    });

                    // 语言选择器
                    let mut selected_language = i18n::current_language();
                    ui.with_layout(Layout::top_down_justified(Align::Center), |ui| {
                        ui.add_space(4.0);
                        ui.label(RichText::new(tr("Language")).size(12.0));
                        egui::ComboBox::from_id_salt("language-selector")
                            .selected_text(selected_language.display_name())
                            .show_ui(ui, |ui| {
                                for language in Language::ALL {
                                    ui.selectable_value(
                                        &mut selected_language,
                                        language,
                                        language.display_name(),
                                    );
                                }
                            });
                    });
                    if selected_language != i18n::current_language() {
                        i18n::set_language(selected_language);
                        self.language = selected_language;
                        self.refresh_tab_labels();
                        let config_dir = crate::get_filesystem_layout().config_dir;
                        std::fs::create_dir_all(&config_dir).ok();
                        std::fs::write(config_dir.join("language.txt"), selected_language.as_str())
                            .ok();
                    }

                    ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                        for (tab, label) in &self.tab_labels {
                            ui.selectable_value(&mut self.selected_tab, *tab, label.as_str());
                        }
                    });

                    #[cfg(not(target_arch = "wasm32"))]
                    ui.with_layout(
                        Layout::bottom_up(Align::Center).with_cross_justify(true),
                        |ui| {
                            ui.add_space(5.0);

                            if connected_to_server {
                                if ui.button(tr("Restart SteamVR")).clicked() {
                                    self.restart_steamvr(&mut requests);
                                }
                            } else if ui.button(tr("Launch SteamVR")).clicked() {
                                crate::steamvr_launcher::LAUNCHER.lock().launch_steamvr();
                            }

                            ui.horizontal(|ui| {
                                ui.add_space(4.0);
                                ui.label(RichText::new(tr("SteamVR:")).size(13.0));
                                ui.add_space(-10.0);
                                ui.with_layout(
                                    Layout::centered_and_justified(Direction::LeftToRight),
                                    |ui| {
                                        ui.label(
                                            if connected_to_server {
                                                RichText::new(tr("Connected")).color(theme::OK_GREEN)
                                            } else {
                                                RichText::new(tr("Disconnected")).color(theme::KO_RED)
                                            }
                                            .size(13.0),
                                        )
                                    },
                                );
                            })
                        },
                    )
                });

            CentralPanel::default()
                .frame(Frame::new().inner_margin(Margin::same(20)).fill(theme::BG))
                .show(ui, |ui| {
                    ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                        ui.heading(
                            RichText::new(self.tab_labels[&self.selected_tab].as_str()).size(25.0),
                        );
                        match self.selected_tab {
                            Tab::Devices => {
                                requests.extend(self.connections_tab.ui(ui, connected_to_server));
                            }
                            Tab::Statistics => {
                                if let Some(request) = self.statistics_tab.ui(ui) {
                                    requests.push(request);
                                }
                            }
                            Tab::Settings => {
                                requests.extend(self.settings_tab.ui(ui));
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            Tab::Installation => {
                                for request in self.installation_tab.ui(ui) {
                                    match request {
                                        components::InstallationTabRequest::OpenSetupWizard => {
                                            self.setup_wizard_open = true
                                        }
                                        components::InstallationTabRequest::ServerRequest(
                                            request,
                                        ) => {
                                            requests.push(request);
                                        }
                                    }
                                }
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            Tab::GameLibrary => {
                                // 游戏库内容较长（Steam 设置 / SteamVR 设置 / 同步模式 /
                                // 添加表单 / 游戏列表），主面板本身不带滚动，需在此套一层，
                                // 否则下方内容无法滚动查看。
                                ScrollArea::vertical()
                                    .id_salt("game_library_tab_scroll")
                                    .show(ui, |ui| {
                                        self.game_library_tab.ui(ui);
                                    });
                            }
                            Tab::Logs => self.logs_tab.ui(ui),
                            Tab::Debug => {
                                if let Some(request) = components::debug_tab_ui(ui) {
                                    requests.push(request);
                                }
                            }
                            Tab::About => components::about_tab_ui(ui),
                        }
                    })
                });
        }

        let shutdown_alvr = || {
            self.data_sources.request(ServerRequest::ShutdownSteamvr);

            crate::steamvr_launcher::LAUNCHER
                .lock()
                .ensure_steamvr_shutdown();
        };

        if let Some(popup) = &self.new_version_popup
            && let Some(action) = popup.ui(ui, shutdown_alvr)
        {
            if let CloseAction::CloseWithRequest(request) = action {
                requests.push(request);
            }

            self.new_version_popup = None;
        }

        for request in requests {
            self.data_sources.request(request);
        }

        if ui.input(|state| state.viewport().close_requested())
            && self.session.as_ref().is_some_and(|s| {
                s.to_settings()
                    .extra
                    .steamvr_launcher
                    .open_close_steamvr_with_dashboard
            })
        {
            shutdown_alvr();
        }
    }
}
