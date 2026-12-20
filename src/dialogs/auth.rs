// BM::GitClient — Interactive HTTPS credential prompt dialog
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::path::PathBuf;

/// Pending remote operation waiting for HTTP/HTTPS credentials.
#[derive(Clone, Debug)]
pub enum PendingAuthRetry {
    Fetch {
        remote: String,
        prune: bool,
    },
    Pull {
        remote: String,
        rebase: bool,
    },
    Push {
        remote: String,
        force_with_lease: bool,
        push_tags: bool,
    },
    Clone {
        url: String,
        dest: PathBuf,
        bare: bool,
    },
    CheckoutPr {
        remote: String,
        remote_ref: String,
        local_branch: String,
    },
}

/// Modal credential prompt shown when a remote HTTP(S) operation fails auth.
pub struct AuthDialog {
    pub open: bool,
    pub url: String,
    pub username: String,
    pub password: String,
    pub save_to_store: bool,
    pub error: Option<String>,
    pub retry_op: Option<PendingAuthRetry>,
}

impl Default for AuthDialog {
    fn default() -> Self {
        Self {
            open: false,
            url: String::new(),
            username: String::new(),
            password: String::new(),
            save_to_store: true,
            error: None,
            retry_op: None,
        }
    }
}

/// Result returned when the user submits credentials.
pub struct SubmittedAuth {
    pub url: String,
    pub username: String,
    pub password: String,
    pub save_to_store: bool,
    pub retry_op: Option<PendingAuthRetry>,
}

impl AuthDialog {
    /// Prepare and show the prompt for a failed URL & operation.
    pub fn prompt_for(&mut self, url: String, error: String, retry_op: PendingAuthRetry) {
        self.url = url;
        self.error = Some(error);
        self.password.clear();
        self.retry_op = Some(retry_op);
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<SubmittedAuth> {
        if !self.open {
            return None;
        }

        if super::close_on_escape(ctx) {
            self.open = false;
            self.password.clear();
            self.retry_op = None;
            return None;
        }

        let mut still_open = self.open;
        let mut cancel_clicked = false;
        let mut submitted = None;

        egui::Window::new("Remote Authentication Required")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .default_width(430.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&self.url)
                            .monospace()
                            .size(11.0)
                            .color(egui::Color32::from_rgb(135, 175, 235)),
                    )
                    .wrap(),
                );
                if let Some(ref err) = self.error {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(err)
                                .size(11.5)
                                .color(egui::Color32::from_rgb(245, 130, 130)),
                        )
                        .wrap(),
                    );
                }

                ui.add_space(8.0);
                ui.label("Username:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.username)
                        .desired_width(f32::INFINITY)
                        .hint_text("git / username"),
                );
                ui.add_space(4.0);
                ui.label("Password / Personal Access Token:");
                let pw_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.password)
                        .password(true)
                        .desired_width(f32::INFINITY)
                        .hint_text("token or password"),
                );

                ui.add_space(4.0);
                ui.checkbox(
                    &mut self.save_to_store,
                    "Save credentials in ~/.git-credentials",
                );

                let enter_submit = pw_resp.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !self.username.trim().is_empty()
                    && !self.password.is_empty();

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let can_submit = !self.username.trim().is_empty() && !self.password.is_empty();
                    if ui
                        .add_enabled(can_submit, egui::Button::new("Authenticate & Retry"))
                        .clicked()
                        || enter_submit
                    {
                        submitted = Some(SubmittedAuth {
                            url: self.url.clone(),
                            username: self.username.trim().to_string(),
                            password: std::mem::take(&mut self.password),
                            save_to_store: self.save_to_store,
                            retry_op: self.retry_op.take(),
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        cancel_clicked = true;
                        self.password.clear();
                        self.retry_op = None;
                    }
                });
            });

        if submitted.is_some() {
            self.open = false;
        } else {
            self.open = still_open && !cancel_clicked;
            if !self.open {
                self.password.clear();
                self.retry_op = None;
            }
        }
        submitted
    }
}
