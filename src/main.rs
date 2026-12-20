// BM::GitClient — Main entry point
//
// A graphical Git client written in Rust.
// SPDX-License-Identifier: AGPL-3.0-or-later

mod git;
mod conf;
mod cred;
mod app;
mod repo_state;
mod ui;
mod dialogs;
mod watcher;
mod search;
mod ssh;
mod host;

#[path = "log.rs"]
mod activity_log;

// Optional reference modules kept in src/ for future expansion:
// cli, plugins, tools, update

use app::GitClientApp;

/// Application constants.
pub const APP_NAME: &str = "BM::GitClient";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> eframe::Result<()> {
    env_logger::init();
    log::info!("{} v{} starting...", APP_NAME, APP_VERSION);

    let cli = parse_cli_args(std::env::args(), std::env::current_dir().ok().as_deref());
    conf::portable::init_config_location(cli.portable, cli.config_dir.as_deref());
    let startup_repo = cli.startup_repo;
    let settings = conf::settings::Settings::load();
    let use_custom_chrome = settings.window_controls != conf::settings::WindowButtonPosition::System;

    let win_w = settings.window_size[0].clamp(800.0, 8192.0);
    let win_h = settings.window_size[1].clamp(500.0, 8192.0);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(format!("{} v{}", APP_NAME, APP_VERSION))
        .with_inner_size([win_w, win_h])
        .with_min_inner_size([800.0, 500.0])
        .with_decorations(!use_custom_chrome)
        .with_maximized(settings.window_maximized)
        .with_icon(std::sync::Arc::new(build_app_icon()));
    if let Some([px, py]) = settings.window_pos {
        if px.is_finite() && py.is_finite() && px >= -100.0 && py >= -100.0 {
            viewport = viewport.with_position([px, py]);
        }
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(move |cc| Ok(Box::new(GitClientApp::new(cc, startup_repo.as_deref())))),
    )
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CliArgs {
    startup_repo: Option<String>,
    portable: bool,
    config_dir: Option<std::path::PathBuf>,
}

/// Parse CLI flags (`--portable`, `--config-dir <path>`) and optional repository path argument.
fn parse_cli_args<I>(args: I, cwd: Option<&std::path::Path>) -> CliArgs
where
    I: IntoIterator<Item = String>,
{
    let mut out = CliArgs::default();
    let mut iter = args.into_iter().skip(1);

    while let Some(arg) = iter.next() {
        if arg == "--portable" {
            out.portable = true;
        } else if arg == "--config-dir" {
            if let Some(val) = iter.next() {
                out.config_dir = Some(resolve_path_against_cwd(&val, cwd));
            }
        } else if let Some(val) = arg.strip_prefix("--config-dir=") {
            if !val.trim().is_empty() {
                out.config_dir = Some(resolve_path_against_cwd(val.trim(), cwd));
            }
        } else if arg.starts_with('-') {
            continue;
        } else if out.startup_repo.is_none() {
            let resolved = resolve_path_against_cwd(&arg, cwd);
            out.startup_repo = Some(resolved.to_string_lossy().into_owned());
        }
    }
    out
}

fn resolve_path_against_cwd(raw: &str, cwd: Option<&std::path::Path>) -> std::path::PathBuf {
    let p = std::path::PathBuf::from(raw);
    let resolved = if p.is_absolute() {
        p
    } else if let Some(base) = cwd {
        base.join(p)
    } else {
        p
    };
    std::fs::canonicalize(&resolved).unwrap_or(resolved)
}

/// Resolve an optional repository path from CLI arguments (skipping binary name and `-` flags).
#[cfg(test)]
fn resolve_startup_repo_arg<I>(args: I, cwd: Option<&std::path::Path>) -> Option<String>
where
    I: IntoIterator<Item = String>,
{
    parse_cli_args(args, cwd).startup_repo
}

/// Build a 64x64 RGBA application icon depicting a stylized commit-graph branch.
fn build_app_icon() -> egui::IconData {
    const SIZE: usize = 64;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];

    let blend = |dst: &mut [u8], c: [u8; 3], cov: f32| {
        let a = cov.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let cur_a = dst[3] as f32 / 255.0;
        let out_a = a + cur_a * (1.0 - a);
        for i in 0..3 {
            let src = c[i] as f32;
            let prev = dst[i] as f32;
            dst[i] = ((src * a + prev * cur_a * (1.0 - a)) / out_a.max(1e-5)).round() as u8;
        }
        dst[3] = (out_a * 255.0).round() as u8;
    };

    let dist_seg = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let vx = bx - ax;
        let vy = by - ay;
        let len2 = vx * vx + vy * vy;
        let t = if len2 > 0.0 {
            ((px - ax) * vx + (py - ay) * vy) / len2
        } else {
            0.0
        }
        .clamp(0.0, 1.0);
        let dx = px - (ax + t * vx);
        let dy = py - (ay + t * vy);
        (dx * dx + dy * dy).sqrt()
    };

    let dist_cubic = |px: f32,
                      py: f32,
                      p0: (f32, f32),
                      p1: (f32, f32),
                      p2: (f32, f32),
                      p3: (f32, f32)|
     -> f32 {
        let mut best = f32::MAX;
        let mut prev = p0;
        for i in 1..=16 {
            let t = i as f32 / 16.0;
            let u = 1.0 - t;
            let bx = u * u * u * p0.0
                + 3.0 * u * u * t * p1.0
                + 3.0 * u * t * t * p2.0
                + t * t * t * p3.0;
            let by = u * u * u * p0.1
                + 3.0 * u * u * t * p1.1
                + 3.0 * u * t * t * p2.1
                + t * t * t * p3.1;
            best = best.min(dist_seg(px, py, prev.0, prev.1, bx, by));
            prev = (bx, by);
        }
        best
    };

    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let off = (y * SIZE + x) * 4;
            let pixel = &mut rgba[off..off + 4];

            // Rounded square background (#181e2c) with subtle border (#2c3a54)
            let qx = (px - 32.0).abs() - 18.0;
            let qy = (py - 32.0).abs() - 18.0;
            let rrect_d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - 12.0;
            let bg_cov = (0.5 - rrect_d).clamp(0.0, 1.0);
            if bg_cov > 0.0 {
                blend(pixel, [24, 30, 44], bg_cov);
                let border_cov = (1.5 - rrect_d.abs()).clamp(0.0, 1.0) * 0.75;
                blend(pixel, [44, 58, 84], border_cov * bg_cov);
            }

            // Main vertical blue trunk (even 13px spacing between nodes)
            let main_d = dist_seg(px, py, 32.0, 11.0, 32.0, 50.0);
            blend(pixel, [88, 166, 255], (2.4 - main_d).clamp(0.0, 1.0));

            // Left red branch curve from upper-middle blue node
            let red_d = dist_cubic(px, py, (32.0, 24.0), (32.0, 17.0), (16.0, 21.0), (16.0, 14.0));
            blend(pixel, [224, 72, 72], (2.4 - red_d).clamp(0.0, 1.0));

            // Right green branch curve
            let green_d =
                dist_cubic(px, py, (32.0, 37.0), (32.0, 30.0), (48.0, 34.0), (48.0, 27.0));
            blend(pixel, [70, 200, 120], (2.4 - green_d).clamp(0.0, 1.0));

            // Commit nodes with dark background rim
            for &(nx, ny, radius, col) in &[
                (32.0_f32, 11.0_f32, 5.0_f32, [88u8, 166, 255]),
                (32.0, 24.0, 5.0, [88, 166, 255]),
                (32.0, 50.0, 5.0, [88, 166, 255]),
                (16.0, 14.0, 5.0, [138, 3, 3]),
                (32.0, 37.0, 4.5, [70, 200, 120]),
                (48.0, 27.0, 5.0, [240, 196, 80]),
            ] {
                let nd = (px - nx).hypot(py - ny);
                let rim = (radius + 1.8 - nd).clamp(0.0, 1.0);
                blend(pixel, [24, 30, 44], rim);
                let fill = (radius - nd).clamp(0.0, 1.0);
                blend(pixel, col, fill);
            }
        }
    }

    egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_startup_repo_arg_skips_flags_and_resolves_relative_paths() {
        let args = vec![
            "bm-git-client".to_string(),
            "--verbose".to_string(),
            ".".to_string(),
        ];
        let tmp = std::env::temp_dir();
        let resolved = resolve_startup_repo_arg(args, Some(&tmp));
        assert!(resolved.is_some());
        let expected = std::fs::canonicalize(&tmp).unwrap_or(tmp);
        assert_eq!(resolved.as_deref(), expected.to_str());
    }

    #[test]
    fn parse_cli_args_handles_portable_and_config_dir_without_confusing_repo_arg() {
        let tmp = std::env::temp_dir();
        let args = vec![
            "bm-git-client".to_string(),
            "--portable".to_string(),
            "--config-dir".to_string(),
            "my-config".to_string(),
            ".".to_string(),
        ];
        let parsed = parse_cli_args(args, Some(&tmp));
        assert!(parsed.portable);
        assert_eq!(
            parsed.config_dir,
            Some(resolve_path_against_cwd("my-config", Some(&tmp)))
        );
        let expected_repo = std::fs::canonicalize(&tmp).unwrap_or(tmp);
        assert_eq!(parsed.startup_repo.as_deref(), expected_repo.to_str());
    }

    #[test]
    fn app_icon_has_expected_dimensions_and_alpha() {
        let icon = build_app_icon();
        assert_eq!(icon.width, 64);
        assert_eq!(icon.height, 64);
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
        assert_eq!(icon.rgba[3], 0); // transparent corner outside rounded rect
        let center = (32 * 64 + 32) * 4;
        assert_eq!(icon.rgba[center + 3], 255); // opaque center
    }
}
