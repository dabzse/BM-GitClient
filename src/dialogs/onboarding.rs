// BM::GitClient — Non-Git folder onboarding (Git Config setup -> git init prompt)
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::git::config::GitConfigProfile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingStep {
    GitConfig,
    ConfirmInit,
}

pub enum OnboardingAction {
    SaveGitConfig(GitConfigProfile),
    ConfirmInit(String),
}

pub struct RepoOnboardingDialog {
    pub open: bool,
    pub step: OnboardingStep,
    pub target_path: String,
    pub profile: GitConfigProfile,
    pub error: Option<String>,
}

impl Default for RepoOnboardingDialog {
    fn default() -> Self {
        Self {
            open: false,
            step: OnboardingStep::ConfirmInit,
            target_path: String::new(),
            profile: GitConfigProfile::default(),
            error: None,
        }
    }
}

impl RepoOnboardingDialog {
    pub fn open_for_folder(&mut self, path: &str, mut profile: GitConfigProfile) {
        self.target_path = path.to_string();
        if profile.default_branch.trim().is_empty() {
            profile.default_branch = "main".to_string();
        }
        self.step = if profile.is_identity_configured() {
            OnboardingStep::ConfirmInit
        } else {
            OnboardingStep::GitConfig
        };
        self.profile = profile;
        self.error = None;
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<OnboardingAction> {
        if !self.open {
            return None;
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            self.error = None;
            return None;
        }

        let mut action: Option<OnboardingAction> = None;
        let mut still_open = self.open;
        let mut close_clicked = false;

        let title = match self.step {
            OnboardingStep::GitConfig => "Git Configuration Required",
            OnboardingStep::ConfirmInit => "Not a Git Repository",
        };

        egui::Window::new(title)
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .default_width(470.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                match self.step {
                    OnboardingStep::GitConfig => {
                        ui.colored_label(
                            egui::Color32::from_rgb(235, 185, 75),
                            "Warning: Git user identity is not configured yet (~/.gitconfig).",
                        );
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(
                                    "Before initializing this folder as a Git repository, please set your name and email used for commits.",
                                )
                                .small()
                                .weak(),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.0);

                        egui::Grid::new("onboarding_git_cfg_grid")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("User name:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.profile.user_name)
                                        .desired_width(290.0)
                                        .hint_text("Your Name"),
                                );
                                ui.end_row();

                                ui.label("User email:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.profile.user_email)
                                        .desired_width(290.0)
                                        .hint_text("you@example.com"),
                                );
                                ui.end_row();

                                ui.label("Default branch:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.profile.default_branch)
                                        .desired_width(180.0)
                                        .hint_text("main"),
                                );
                                ui.end_row();
                            });

                        ui.add_space(4.0);
                        ui.checkbox(
                            &mut self.profile.pull_rebase,
                            "Rebase on pull by default (pull.rebase)",
                        );

                        if let Some(ref err) = self.error {
                            ui.add_space(4.0);
                            ui.colored_label(egui::Color32::from_rgb(245, 110, 110), err);
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            let can_save = self.profile.is_identity_configured();
                            if ui
                                .add_enabled(can_save, egui::Button::new("Save & Continue →"))
                                .clicked()
                            {
                                action = Some(OnboardingAction::SaveGitConfig(self.profile.clone()));
                            }
                            if ui.button("Skip").clicked() {
                                self.error = None;
                                self.step = OnboardingStep::ConfirmInit;
                            }
                            if ui.button("Cancel").clicked() {
                                close_clicked = true;
                            }
                        });
                    }
                    OnboardingStep::ConfirmInit => {
                        ui.colored_label(
                            egui::Color32::from_rgb(235, 185, 75),
                            "Warning: This folder is not a Git repository yet.",
                        );
                        ui.add_space(4.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&self.target_path)
                                    .monospace()
                                    .size(11.5)
                                    .color(egui::Color32::from_rgb(135, 175, 235)),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.0);
                        ui.label("Would you like to initialize a new Git repository here (git init)?");

                        if self.profile.is_identity_configured() {
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "Git identity: {} <{}>",
                                    self.profile.user_name.trim(),
                                    self.profile.user_email.trim()
                                ))
                                .small()
                                .weak(),
                            );
                        }

                        if let Some(ref err) = self.error {
                            ui.add_space(4.0);
                            ui.colored_label(egui::Color32::from_rgb(245, 110, 110), err);
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui.button("Yes, Initialize").clicked() {
                                action = Some(OnboardingAction::ConfirmInit(self.target_path.clone()));
                                close_clicked = true;
                            }
                            if ui.button("No").clicked() {
                                close_clicked = true;
                            }
                        });
                    }
                }
            });

        if !still_open || close_clicked {
            self.open = false;
            self.error = None;
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onboarding_starts_at_git_config_when_identity_missing() {
        let mut dlg = RepoOnboardingDialog::default();
        dlg.open_for_folder("/tmp/my-folder", GitConfigProfile::default());
        assert!(dlg.open);
        assert_eq!(dlg.step, OnboardingStep::GitConfig);
        assert_eq!(dlg.profile.default_branch, "main");

        let mut configured = GitConfigProfile::default();
        configured.user_name = "Alice".to_string();
        configured.user_email = "alice@example.com".to_string();
        dlg.open_for_folder("/tmp/my-folder", configured);
        assert!(dlg.open);
        assert_eq!(dlg.step, OnboardingStep::ConfirmInit);
    }
}
