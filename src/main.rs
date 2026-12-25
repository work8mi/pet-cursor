#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod anim;
mod brain;
mod config;
mod cursor_theme;
mod demo_gif;
mod font;
#[cfg(target_os = "macos")]
mod mac_app;
mod math;
mod pet;
mod preview;
mod render;
mod sound;
#[cfg(target_os = "windows")]
mod win_app;
mod zrender;

use std::path::PathBuf;

use crate::brain::{MouseEvent, PetBrain};
use crate::cursor_theme::render_tray_icon_pixmap;
use crate::pet::PetCoat;
use crate::render::{render_pet, RenderOptions};

fn run_smoke_test() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use crate::cursor_theme::{
            create_tray_icon, pixmap_to_hicon, render_ipad_dot_pixmap, render_mac_arrow_pixmap,
            render_mac_hand_pixmap,
        };
        for (name, pm) in [
            ("mac_arrow", render_mac_arrow_pixmap(32)),
            ("mac_hand", render_mac_hand_pixmap(32)),
            ("ipad_dot", render_ipad_dot_pixmap(32)),
        ] {
            let icon = pixmap_to_hicon(&pm, false, 4, 3)
                .ok_or_else(|| format!("Failed to create HCURSOR for {name}"))?;
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(icon);
            }
        }
        for coat in PetCoat::ALL {
            let icon = create_tray_icon(coat)
                .ok_or_else(|| format!("Failed to create tray HICON for {:?}", coat))?;
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(icon);
            }
        }
    }

    for coat in PetCoat::ALL {
        render_tray_icon_pixmap(coat, 64)
            .ok_or_else(|| format!("Failed to render tray pixmap for {:?}", coat))?;
    }

    // Verify 120 frames of live brain simulation + rendering across all coats
    let mut brain = PetBrain::new(200.0, 200.0);
    let mut pm = tiny_skia::Pixmap::new(208, 208).ok_or("pixmap alloc")?;
    for i in 0..120 {
        if i == 15 {
            brain.handle_event(MouseEvent::LeftDown);
        } else if i == 45 {
            brain.handle_event(MouseEvent::Wheel(120));
        } else if i == 75 {
            brain.handle_event(MouseEvent::RightDown);
        }
        brain.update(0.016, 200.0 + i as f32 * 2.5, 200.0, 42.0, 62.0, i > 95);
        pm.fill(tiny_skia::Color::TRANSPARENT);
        let coat = PetCoat::ALL[i % PetCoat::ALL.len()];
        let pose = brain.current_pose(coat);
        render_pet(
            &mut pm,
            coat,
            &pose,
            brain.yaw,
            104.0,
            148.0,
            RenderOptions::default(),
        );
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--restore-cursor") {
        #[cfg(target_os = "windows")]
        crate::cursor_theme::restore_windows_cursors();
        return;
    }

    if args.iter().any(|a| a == "--smoke-test") {
        if let Err(e) = run_smoke_test() {
            eprintln!("Smoke test failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--export-ico") {
        let out = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("assets/pet-cursor.ico"));
        if let Err(e) = demo_gif::export_app_icon(&out) {
            eprintln!("Export ICO failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--export-iconset") {
        let out = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("assets/PetCursor.iconset"));
        if let Err(e) = demo_gif::export_macos_iconset(&out) {
            eprintln!("Export iconset failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--render-demo-gif") {
        let out = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("dist/pet-cursor-demo.gif"));
        if let Err(e) = demo_gif::export_demo_gif(&out) {
            eprintln!("Demo GIF generation failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--render-previews") {
        let out_dir = args
            .get(pos + 1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("previews"));
        if let Err(e) = preview::generate_stage1_previews(&out_dir) {
            eprintln!("Preview generation failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    #[cfg(target_os = "windows")]
    if let Err(e) = win_app::run_desktop_app() {
        eprintln!("Pet Cursor error: {e}");
        std::process::exit(1);
    }

    #[cfg(target_os = "macos")]
    if let Err(e) = mac_app::run_desktop_app() {
        eprintln!("Pet Cursor macOS error: {e}");
        std::process::exit(1);
    }
}
