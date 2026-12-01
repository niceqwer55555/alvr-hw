//! 游戏库标签页：让用户在 Dashboard 中添加/编辑游戏并同步到 SteamVR 库。

use crate::game_library::{GameLibrary, SteamvrLaunchMode, SyncMode};
use alvr_gui_common::{i18n::tr, theme};
use eframe::egui::{self, Grid, Layout, RichText, ScrollArea, Ui};

/// 表单当前是否处于编辑模式（Some(id) 表示正在编辑该游戏）。
type EditingId = Option<String>;

pub struct GameLibraryTab {
    library: GameLibrary,
    // 游戏表单
    name_input: String,
    exe_input: String,
    args_input: String,
    icon_input: String,
    cover_input: String,
    editing: EditingId,
    // Steam 路径表单
    steam_path_input: String,
    // 自定义 SteamVR 可执行文件表单
    steamvr_exe_input: String,
    // 同步模式
    sync_mode: SyncMode,
    // 状态
    status: Option<String>,
    status_is_error: bool,
    confirm_remove: Option<String>,
}

impl GameLibraryTab {
    pub fn new() -> Self {
        let library = GameLibrary::load(&crate::get_filesystem_layout().config_dir);
        let steam_path_input = library.steam_path().to_owned();
        let steamvr_exe_input = library.steamvr_exe_path().to_owned();
        Self {
            library,
            name_input: String::new(),
            exe_input: String::new(),
            args_input: String::new(),
            icon_input: String::new(),
            cover_input: String::new(),
            editing: None,
            steam_path_input,
            steamvr_exe_input,
            sync_mode: SyncMode::default(),
            status: None,
            status_is_error: false,
            confirm_remove: None,
        }
    }

    fn set_status(&mut self, message: String, is_error: bool) {
        self.status = Some(message);
        self.status_is_error = is_error;
    }

    fn clear_form(&mut self) {
        self.name_input.clear();
        self.exe_input.clear();
        self.args_input.clear();
        self.icon_input.clear();
        self.cover_input.clear();
        self.editing = None;
    }

    /// 表单提交：根据是否处于编辑模式调用添加或更新。
    fn submit_form(&mut self) {
        let result = match self.editing.clone() {
            Some(id) => self.library.update_game(
                &id,
                &self.name_input,
                &self.exe_input,
                &self.args_input,
                &self.icon_input,
                &self.cover_input,
            ),
            None => self.library.add_game(
                &self.name_input,
                &self.exe_input,
                &self.args_input,
                &self.icon_input,
                &self.cover_input,
            ),
        };

        match result {
            Ok(()) => {
                self.clear_form();
                let sync = self.library.sync(self.sync_mode);
                let message = match sync {
                    Ok(_) => tr("Game added and synced to SteamVR."),
                    Err(e) => format!("{}{}", tr("Failed to update SteamVR shortcuts: "), e),
                };
                self.set_status(message, false);
            }
            Err(e) => self.set_status(e, true),
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        ui.label(tr("Add a game to see it in SteamVR's library."));
        ui.add_space(8.0);

        // ── Steam 路径设置 ────────────────────────────────────────────────
        egui::Frame::group(ui.style())
            .fill(theme::DARKER_BG)
            .inner_margin(theme::FRAME_PADDING)
            .show(ui, |ui| {
                ui.label(RichText::new(tr("Steam Settings")).strong());
                ui.horizontal(|ui| {
                    ui.label(tr("Steam path"));
                    ui.text_edit_singleline(&mut self.steam_path_input);
                    if ui.button(tr("Browse...")).clicked() {
                        if let Some(path) = rfd_folder_dialog() {
                            self.steam_path_input = path;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(tr("Save Path")).clicked() {
                        match self.library.set_steam_path(&self.steam_path_input) {
                            Ok(()) => {
                                self.set_status(tr("Steam path saved."), false);
                            }
                            Err(e) => self.set_status(e, true),
                        }
                    }
                    if ui.button(tr("Auto Detect")).clicked() {
                        self.steam_path_input.clear();
                        match self.library.set_steam_path("") {
                            Ok(()) => self.set_status(tr("Auto detect enabled."), false),
                            Err(e) => self.set_status(e, true),
                        }
                    }
                    if self.library.steam_path().is_empty() {
                        ui.label(RichText::new(tr("Auto")).weak().italics());
                    }
                });
            });

        ui.add_space(8.0);

        // ── 自定义 SteamVR 启动路径 ──────────────────────────────────────
        egui::Frame::group(ui.style())
            .fill(theme::DARKER_BG)
            .inner_margin(theme::FRAME_PADDING)
            .show(ui, |ui| {
                ui.label(RichText::new(tr("SteamVR Settings")).strong());
                // 启动方式：兼容「通过 Steam 启动」与「自定义 SteamVR 客户端」
                ui.horizontal(|ui| {
                    ui.label(tr("Launch mode"));
                    let current = self.library.steamvr_launch_mode();
                    let modes = [
                        (SteamvrLaunchMode::Auto, tr("Auto")),
                        (SteamvrLaunchMode::ViaSteam, tr("Via Steam")),
                        (SteamvrLaunchMode::CustomClient, tr("Custom client")),
                    ];
                    for (mode, label) in modes {
                        let selected = current == mode;
                        if ui.selectable_label(selected, label).clicked() && !selected {
                            match self.library.set_steamvr_launch_mode(mode) {
                                Ok(()) => self.set_status(tr("Launch mode saved."), false),
                                Err(e) => self.set_status(e, true),
                            }
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tr("SteamVR exe path"));
                    ui.text_edit_singleline(&mut self.steamvr_exe_input);
                    if ui.button(tr("Browse...")).clicked() {
                        if let Some(path) = rfd_file_dialog() {
                            self.steamvr_exe_input = path;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(tr("Save Path")).clicked() {
                        match self.library.set_steamvr_exe_path(&self.steamvr_exe_input) {
                            Ok(()) => self.set_status(tr("SteamVR path saved."), false),
                            Err(e) => self.set_status(e, true),
                        }
                    }
                    if ui.button(tr("Auto Detect")).clicked() {
                        self.steamvr_exe_input.clear();
                        match self.library.set_steamvr_exe_path("") {
                            Ok(()) => self.set_status(tr("Auto detect enabled."), false),
                            Err(e) => self.set_status(e, true),
                        }
                    }
                    if ui.button(tr("Launch SteamVR")).clicked() {
                        match self.library.launch_steamvr() {
                            Ok(path) => self.set_status(
                                format!("{}：{}", tr("SteamVR launched:"), path.display()),
                                false,
                            ),
                            Err(e) => self.set_status(e, true),
                        }
                    }
                });
                if self.library.steamvr_exe_path().is_empty() {
                    ui.label(RichText::new(tr("Auto")).weak().italics());
                }
            });

        ui.add_space(8.0);

        // ── 同步模式 ─────────────────────────────────────────────────────
        egui::Frame::group(ui.style())
            .fill(theme::DARKER_BG)
            .inner_margin(theme::FRAME_PADDING)
            .show(ui, |ui| {
                ui.label(RichText::new(tr("Sync mode")).strong());
                ui.horizontal(|ui| {
                    ui.radio_value(
                        &mut self.sync_mode,
                        SyncMode::SteamVRNative,
                        tr("SteamVR library (no Steam client)"),
                    );
                    ui.radio_value(
                        &mut self.sync_mode,
                        SyncMode::SteamShortcuts,
                        tr("Steam non-Steam games"),
                    );
                    ui.radio_value(&mut self.sync_mode, SyncMode::Both, tr("Both"));
                });
                ui.label(RichText::new(tr("Native mode adds games directly to SteamVR without Steam.")).size(11.0).weak());
            });

        ui.add_space(10.0);

        // ── 添加/编辑游戏表单 ────────────────────────────────────────────
        let editing_label = if self.editing.is_some() {
            tr("Edit Game")
        } else {
            tr("Add Game")
        };
        egui::Frame::group(ui.style())
            .fill(theme::DARKER_BG)
            .inner_margin(theme::FRAME_PADDING)
            .show(ui, |ui| {
                ui.label(RichText::new(editing_label.clone()).strong());
                ui.add_space(4.0);
                Grid::new("add-game-grid")
                    .num_columns(2)
                    .spacing([10.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(tr("Game name"));
                        ui.text_edit_singleline(&mut self.name_input);
                        ui.end_row();

                        ui.label(tr("Executable path"));
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut self.exe_input);
                            if ui.button(tr("Browse...")).clicked() {
                                if let Some(path) = rfd_file_dialog() {
                                    self.exe_input = path;
                                }
                            }
                        });
                        ui.end_row();

                        ui.label(tr("Launch options"));
                        ui.text_edit_singleline(&mut self.args_input);
                        ui.end_row();

                        ui.label(tr("Custom icon"));
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut self.icon_input);
                            if ui.button(tr("Browse...")).clicked() {
                                if let Some(path) = rfd_image_dialog() {
                                    self.icon_input = path;
                                }
                            }
                        });
                        ui.end_row();

                        ui.label(tr("Custom cover"));
                        ui.horizontal(|ui| {
                            ui.text_edit_singleline(&mut self.cover_input);
                            if ui.button(tr("Browse...")).clicked() {
                                if let Some(path) = rfd_image_dialog() {
                                    self.cover_input = path;
                                }
                            }
                        });
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(editing_label).clicked() {
                        self.submit_form();
                    }
                    if self.editing.is_some() && ui.button(tr("Cancel")).clicked() {
                        self.clear_form();
                    }
                });
            });

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.heading(RichText::new(tr("Game Library")).size(18.0));
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr("Sync to SteamVR")).clicked() {
                    match self.library.sync(self.sync_mode) {
                        Ok(count) => {
                            self.set_status(
                                format!("{}：{}", tr("SteamVR shortcuts updated."), count),
                                false,
                            );
                        }
                        Err(e) => self.set_status(
                            format!("{}{}", tr("Failed to update SteamVR shortcuts: "), e),
                            true,
                        ),
                    }
                }
            });
        });

        ui.add_space(6.0);
        let games: Vec<_> = self.library.games().to_vec();
        if games.is_empty() {
            ui.label(tr("No games added yet."));
        } else {
            ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                for game in &games {
                    egui::Frame::group(ui.style())
                        .inner_margin(theme::FRAME_PADDING)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&game.name).strong());
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button(tr("Remove")).clicked() {
                                        self.confirm_remove = Some(game.id.clone());
                                    }
                                    if ui.button(tr("Edit")).clicked() {
                                        self.name_input = game.name.clone();
                                        self.exe_input = game.exe.clone();
                                        self.args_input = game.args.clone();
                                        self.icon_input = game.icon.clone();
                                        self.cover_input = game.cover.clone();
                                        self.editing = Some(game.id.clone());
                                    }
                                });
                            });
                            ui.label(RichText::new(&game.exe).size(11.0).weak());
                            if !game.cover.is_empty() || !game.icon.is_empty() {
                                ui.label(RichText::new(tr("Custom artwork set")).size(11.0).weak().italics());
                            }
                        });
                }
            });
        }

        if let Some(status) = &self.status {
            ui.add_space(8.0);
            let color = if self.status_is_error {
                theme::KO_RED
            } else {
                theme::OK_GREEN
            };
            ui.colored_label(color, status);
        }

        // ── 删除确认弹窗 ──────────────────────────────────────────────────
        if let Some(id) = &self.confirm_remove {
            let id = id.clone();
            egui::Window::new(tr("Remove Game"))
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label(tr("Remove selected game?"));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Cancel")).clicked() {
                            self.confirm_remove = None;
                        }
                        if ui.button(tr("Remove")).clicked() {
                            self.status = match self.library.remove_game(&id) {
                                Ok(()) => match self.library.sync(self.sync_mode) {
                                    Ok(_) => Some(tr("Game removed from SteamVR.")),
                                    Err(e) => Some(format!(
                                        "{}{}",
                                        tr("Failed to update SteamVR shortcuts: "),
                                        e
                                    )),
                                },
                                Err(e) => Some(e),
                            };
                            self.status_is_error = false;
                            self.confirm_remove = None;
                        }
                    });
                });
        }
    }
}

fn rfd_file_dialog() -> Option<String> {
    rfd::FileDialog::new()
        .set_title(tr("Select executable"))
        .pick_file()
        .map(|path| path.to_string_lossy().into_owned())
}

fn rfd_folder_dialog() -> Option<String> {
    rfd::FileDialog::new()
        .set_title(tr("Select Steam folder"))
        .pick_folder()
        .map(|path| path.to_string_lossy().into_owned())
}

fn rfd_image_dialog() -> Option<String> {
    rfd::FileDialog::new()
        .set_title(tr("Select image"))
        .add_filter(tr("Image"), &["png", "jpg", "jpeg", "webp"])
        .pick_file()
        .map(|path| path.to_string_lossy().into_owned())
}
