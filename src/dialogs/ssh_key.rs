// BM::GitClient — SSH Key Management dialog
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::host::AccountManager;
use crate::ssh::{self, SshKeyInfo, SshKeyType};

pub struct UploadSshKeyRequest {
    pub account_id: String,
    pub title: String,
    pub public_key: String,
}

/// SSH Key management dialog state.
pub struct SshKeyDialog {
    pub open: bool,
    pub keys: Vec<SshKeyInfo>,
    pub agent_keys: Vec<String>,
    pub error: Option<String>,
    pub success: Option<String>,
    // Key generation fields
    pub gen_key_type: SshKeyType,
    pub gen_comment: String,
    pub gen_filename: String,
    pub gen_passphrase: String,
    pub show_gen_form: bool,
    // Clipboard feedback
    pub clipboard_feedback: Option<(String, std::time::Instant)>,
}

impl Default for SshKeyDialog {
    fn default() -> Self {
        Self {
            open: false,
            keys: Vec::new(),
            agent_keys: Vec::new(),
            error: None,
            success: None,
            gen_key_type: SshKeyType::Ed25519,
            gen_comment: String::new(),
            gen_filename: "id_ed25519".to_string(),
            gen_passphrase: String::new(),
            show_gen_form: false,
            clipboard_feedback: None,
        }
    }
}

impl SshKeyDialog {
    pub fn refresh(&mut self) {
        self.keys = ssh::discover_keys();
        self.agent_keys = ssh::agent_list_keys();
        self.error = None;
        self.success = None;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        accounts: &AccountManager,
    ) -> Option<UploadSshKeyRequest> {
        if !self.open { return None; }
        if super::close_on_escape(ctx) {
            self.open = false;
            return None;
        }

        let mut upload_req: Option<UploadSshKeyRequest> = None;
        let mut still_open = self.open;
        egui::Window::new("SSH Key Management")
            .open(&mut still_open)
            .default_width(600.0)
            .default_height(400.0)
            .resizable(true)
            .show(ctx, |ui| {
                // Error / success banners
                if let Some(ref err) = self.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 100, 100), format!("! {}", err));
                    ui.add_space(4.0);
                }
                if let Some(ref msg) = self.success {
                    ui.colored_label(egui::Color32::from_rgb(100, 200, 100), format!("✓ {}", msg));
                    ui.add_space(4.0);
                }

                // Clipboard feedback
                if let Some((ref msg, instant)) = self.clipboard_feedback {
                    if instant.elapsed().as_secs() < 3 {
                        ui.colored_label(egui::Color32::from_rgb(100, 180, 240), msg.as_str());
                        ui.add_space(2.0);
                        ctx.request_repaint_after(std::time::Duration::from_secs(1));
                    } else {
                        self.clipboard_feedback = None;
                    }
                }

                // Key list
                ui.heading(egui::RichText::new("Discovered Keys").size(14.0));
                ui.add_space(4.0);

                if self.keys.is_empty() {
                    ui.label(egui::RichText::new("No SSH keys found in ~/.ssh/")
                        .italics().color(egui::Color32::from_rgb(160, 160, 175)));
                } else {
                    // Clone keys to avoid borrow issues
                    let keys = self.keys.clone();
                    for key in &keys {
                        if let Some(req) = self.render_key_card(ui, key, accounts) {
                            upload_req = Some(req);
                        }
                        ui.add_space(4.0);
                    }
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);

                // SSH Agent info
                ui.heading(egui::RichText::new("SSH Agent").size(14.0));
                ui.add_space(2.0);
                if self.agent_keys.is_empty() {
                    ui.label(egui::RichText::new("No keys loaded in SSH agent")
                        .italics().color(egui::Color32::from_rgb(160, 160, 175)));
                } else {
                    for key_line in &self.agent_keys {
                        ui.label(egui::RichText::new(key_line).monospace().size(10.0)
                            .color(egui::Color32::from_rgb(160, 200, 160)));
                    }
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);

                // Generate new key
                if ui.button(if self.show_gen_form { "▼ Hide Generate Key" } else { "▶ Generate New Key" }).clicked() {
                    self.show_gen_form = !self.show_gen_form;
                }

                if self.show_gen_form {
                    self.render_gen_form(ui);
                }

                ui.add_space(4.0);
                if ui.button("↻ Refresh").clicked() {
                    self.refresh();
                }
            });
        self.open = still_open;
        upload_req
    }

    fn render_key_card(
        &mut self,
        ui: &mut egui::Ui,
        key: &SshKeyInfo,
        accounts: &AccountManager,
    ) -> Option<UploadSshKeyRequest> {
        let mut upload_req = None;
        let frame = egui::Frame::default()
            .fill(egui::Color32::from_rgb(28, 32, 42))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .corner_radius(egui::CornerRadius::same(4));

        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                // Key type badge
                let type_color = match key.key_type {
                    SshKeyType::Ed25519 => egui::Color32::from_rgb(100, 200, 100),
                    SshKeyType::Rsa => egui::Color32::from_rgb(200, 180, 80),
                    SshKeyType::Ecdsa => egui::Color32::from_rgb(100, 160, 240),
                    _ => egui::Color32::from_rgb(160, 160, 175),
                };
                ui.label(egui::RichText::new(key.key_type.display_name())
                    .monospace().strong().color(type_color).size(11.0));

                ui.label(egui::RichText::new(&key.name).strong().size(12.0));

                if let Some(ref comment) = key.comment {
                    ui.label(egui::RichText::new(comment).size(10.0)
                        .color(egui::Color32::from_rgb(140, 140, 160)));
                }
            });

            // Fingerprint
            if let Some(ref fp) = key.fingerprint {
                ui.label(egui::RichText::new(fp).monospace().size(9.0)
                    .color(egui::Color32::from_rgb(120, 120, 140)));
            }

            // Actions
            ui.horizontal(|ui| {
                if let Some(ref pubkey) = key.public_key_content {
                    if ui.small_button("Copy Public Key").clicked() {
                        ui.ctx().copy_text(pubkey.clone());
                        self.clipboard_feedback = Some(
                            ("Public key copied to clipboard!".to_string(),
                             std::time::Instant::now())
                        );
                    }
                }

                let key_path = key.private_key_path.clone();
                if ui.small_button("Add to Agent").clicked() {
                    match ssh::agent_add_key(&key_path) {
                        Ok(()) => {
                            self.success = Some(format!("Key '{}' added to agent", key.name));
                            self.agent_keys = ssh::agent_list_keys();
                        }
                        Err(e) => self.error = Some(e),
                    }
                }

                let key_path2 = key.private_key_path.clone();
                if ui.small_button("Remove from Agent").clicked() {
                    match ssh::agent_remove_key(&key_path2) {
                        Ok(()) => {
                            self.success = Some(format!("Key '{}' removed from agent", key.name));
                            self.agent_keys = ssh::agent_list_keys();
                        }
                        Err(e) => self.error = Some(e),
                    }
                }

                if let Some(ref pubkey) = key.public_key_content {
                    let api_accounts: Vec<_> = accounts
                        .accounts()
                        .iter()
                        .filter(|a| a.kind.is_api_supported())
                        .collect();
                    if !api_accounts.is_empty() {
                        ui.menu_button("Upload to Account ▾", |ui| {
                            for acc in api_accounts {
                                if ui.button(acc.label()).clicked() {
                                    let title = key
                                        .comment
                                        .clone()
                                        .filter(|c| !c.trim().is_empty())
                                        .unwrap_or_else(|| format!("BM-GitClient ({})", key.name));
                                    upload_req = Some(UploadSshKeyRequest {
                                        account_id: acc.id.clone(),
                                        title,
                                        public_key: pubkey.clone(),
                                    });
                                    ui.close();
                                }
                            }
                        });
                    }
                }
            });
        });
        upload_req
    }

    fn render_gen_form(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        let frame = egui::Frame::default()
            .fill(egui::Color32::from_rgb(25, 30, 40))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .corner_radius(egui::CornerRadius::same(4));

        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Key Type:");
                ui.selectable_value(&mut self.gen_key_type, SshKeyType::Ed25519, "ED25519");
                ui.selectable_value(&mut self.gen_key_type, SshKeyType::Rsa, "RSA (4096)");
                ui.selectable_value(&mut self.gen_key_type, SshKeyType::Ecdsa, "ECDSA");
            });

            ui.horizontal(|ui| {
                ui.label("Filename:");
                ui.text_edit_singleline(&mut self.gen_filename);
            });

            ui.horizontal(|ui| {
                ui.label("Comment:");
                ui.text_edit_singleline(&mut self.gen_comment);
            });

            ui.horizontal(|ui| {
                ui.label("Passphrase:");
                ui.add(egui::TextEdit::singleline(&mut self.gen_passphrase).password(true));
            });

            ui.add_space(4.0);
            if ui.button("Generate Key").clicked() {
                match ssh::generate_key(
                    self.gen_key_type,
                    &self.gen_comment,
                    &self.gen_filename,
                    &self.gen_passphrase,
                ) {
                    Ok(key) => {
                        self.success = Some(format!("Key '{}' generated successfully", key.name));
                        self.keys = ssh::discover_keys();
                        self.show_gen_form = false;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        });
    }
}
