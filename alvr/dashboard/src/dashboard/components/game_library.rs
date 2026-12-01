//! 游戏库标签页：让用户在 Dashboard 中添加游戏并同步到 SteamVR 库。

use crate::game_library::GameLibrary;
use alvr_gui_common::{i18n::tr, theme};
use eframe::egui::{self, Grid, Layout, RichText, ScrollArea, Ui};

pub struct GameLibraryTab {
    library: GameLibrary,
    name_input: String,
    exe_input: String,
    args_input: String,
    status: Option<String>,
    confirm_remove: Option<String>,
}

impl GameLibraryTab {
    pub fn new() -> Self {
        let library = GameLibrary::load(&crate::get_filesystem_layout().config_dir);
        Self {
            library,
            name_input: String::new(),
            exe_input: String::new(),
            args_input: String::new(),
            status: None,
            confirm_remove: None,
        }
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        ui.label(tr("Add a game to see it in SteamVR's library."));
        ui.add_space(8.0);

        // 添加游戏表单
        egui::Frame::group(ui.style())
            .fill(theme::DARKER_BG)
            .inner_margin(theme::FRAME_PADDING)
            .show(ui, |ui| {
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
                    });

                ui.add_space(8.0);
                if ui.button(tr("Add Game")).clicked() {
                    match self.library.add_game(
                        &self.name_input,
                        &self.exe_input,
                        &self.args_input,
                    ) {
                        Ok(()) => {
                            self.name_input.clear();
                            self.exe_input.clear();
                            self.args_input.clear();
                            // 自动同步，添加后打开 SteamVR 即可看到游戏。
                            self.status = Some(match self.library.sync_to_steam() {
                                Ok(_) => tr("Game added and synced to SteamVR."),
                                Err(e) => format!("{}{}", tr("Failed to update SteamVR shortcuts: "), e),
                            });
                        }
                        Err(e) => self.status = Some(e),
                    }
                }
            });

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.heading(RichText::new(tr("Game Library")).size(18.0));
            ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr("Sync to SteamVR")).clicked() {
                    match self.library.sync_to_steam() {
                        Ok(count) => {
                            self.status = Some(format!("{}：{}", tr("SteamVR shortcuts updated."), count));
                        }
                        Err(e) => {
                            self.status = Some(format!("{}{}", tr("Failed to update SteamVR shortcuts: "), e));
                        }
                    }
                }
            });
        });

        ui.add_space(6.0);
        let games = self.library.games();
        if games.is_empty() {
            ui.label(tr("No games added yet."));
        } else {
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                for game in games {
                    egui::Frame::group(ui.style())
                        .inner_margin(theme::FRAME_PADDING)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&game.name).strong());
                                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button(tr("Remove")).clicked() {
                                        self.confirm_remove = Some(game.id.clone());
                                    }
                                });
                            });
                            ui.label(RichText::new(&game.exe).size(11.0).weak());
                        });
                }
            });
        }

        if let Some(status) = &self.status {
            ui.add_space(8.0);
            ui.colored_label(theme::OK_GREEN, status);
        }

        // 删除确认弹窗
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
                                Ok(()) => {
                                    // 删除后同步，移除对应的 SteamVR 快捷方式。
                                    match self.library.sync_to_steam() {
                                        Ok(_) => Some(tr("Game removed from SteamVR.")),
                                        Err(e) => Some(format!(
                                            "{}{}",
                                            tr("Failed to update SteamVR shortcuts: "),
                                            e
                                        )),
                                    }
                                }
                                Err(e) => Some(e),
                            };
                            self.confirm_remove = None;
                        }
                    });
                });
        }
    }
}

/// 打开系统文件选择对话框，返回选中的可执行文件路径。
fn rfd_file_dialog() -> Option<String> {
    let dialog = rfd::FileDialog::new().set_title(tr("Select executable"));
    dialog
        .pick_file()
        .map(|path| path.to_string_lossy().into_owned())
}
