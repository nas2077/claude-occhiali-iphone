//! End-to-end io-local integration tests covering `IoLocalShell`, `IoLocalAppSet`,
//! `DirtyTracker`, `SoftBackend`, universal zero-redraw convergence, unconditional `ShakeSleep`,
//! off-state Toast wake, bidirectional settings sync, and Quick Panel Crown + IMU anchoring.

use heapless::{String as HString, Vec as HVec};
use io_local_app_sdk::AppId;
use io_local_app_hub::MenuTarget;
use io_local_app_settings::SettingRow;
use io_local_protocol::AppPayload;
use io_local_protocol::music::{MusicLyricLine, MusicMessage, MusicMeta};
use io_local_protocol::notify::{NotificationToast, NotifyAppKind, NotifyMessage};
use io_local_protocol::system::{
    ClockSync, HandoffCmd, PhoneState, SettingsSync, SystemMessage, WakeMode,
};
use io_local_shell::{
    HardwareSetting, IoLocalShell, PowerState, QuickAction,
    ShellInput, ShellOutbound,
};
use io_local_ui::{RectF, RenderBackend, TextAlign, luma};

use crate::{CANVAS_H, CANVAS_W, FRAME_DT_S, IoLocalAppSet, SoftBackend, render_mono, warmup_frames};

fn hstr<const N: usize>(s: &str) -> HString<N> {
    let mut out = HString::new();
    for ch in s.chars() {
        if out.push(ch).is_err() {
            break;
        }
    }
    out
}

fn make_clock_seeded_os() -> (IoLocalShell, IoLocalAppSet) {
    let mut shell = IoLocalShell::new();
    let mut apps = IoLocalAppSet::new();
    shell.on_system_message(
        SystemMessage::ClockSync(ClockSync {
            year: 2026,
            month: 12,
            day: 20,
            weekday: 7,
            hour: 18,
            minute: 47,
            second: 0,
        }),
        &mut apps,
    );
    shell.on_system_message(
        SystemMessage::PhoneState(PhoneState {
            battery_pct: 78,
            charging: false,
            screen_on: false,
            rssi_dbm: -56,
        }),
        &mut apps,
    );
    (shell, apps)
}

/// Step `IoLocalShell` + `IoLocalAppSet` until `shell.needs_render(&apps)` converges to `false`,
/// then assert it remains `false` across 10 subsequent quiet 60 Hz frames.
fn assert_converges_to_zero_redraw(
    label: &str,
    shell: &mut IoLocalShell,
    apps: &mut IoLocalAppSet,
    backend: &SoftBackend,
    max_frames: usize,
) {
    let mut converged = false;
    for _ in 0..max_frames {
        warmup_frames(shell, apps, backend, 1, FRAME_DT_S);
        if !shell.needs_render(apps) {
            converged = true;
            break;
        }
    }
    assert!(
        converged,
        "{label}: expected shell.needs_render(&apps) to converge to false within {max_frames} frames \
         (has_active_animations={}, power={:?}, active_app={:?})",
        shell.has_active_animations(),
        shell.power_state(),
        shell.active_app(),
    );

    // Must remain strictly zero-redraw across 10 consecutive quiet frames (no oscillation/jitter).
    for quiet in 0..10 {
        shell.tick(FRAME_DT_S, apps);
        assert!(
            !shell.needs_render(apps),
            "{label}: unexpected redraw wakeup on quiet frame {quiet} after convergence \
             (has_active_animations={})",
            shell.has_active_animations()
        );
    }
}

fn sample_toast(id: u32, ttl_ms: u16) -> NotificationToast {
    NotificationToast {
        id,
        app: NotifyAppKind::WeChat,
        ttl_ms,
        sender: hstr("微信 · 林晓"),
        preview: hstr("测试消息到达通知"),
        icon_16x16: None,
    }
}

// ============================================================================
// Core OS Integration Tests
// ============================================================================

#[test]
fn boot_off_wake_glance_idle_auto_sleep_zero_power() {
    let mut backend = SoftBackend::new();
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new();

    // 1. Boots in Off with display unpowered and zero redraws needed.
    assert_eq!(shell.power_state(), PowerState::Off);
    assert!(!shell.should_power_display());
    assert!(!shell.needs_render(&apps));

    // 2. WakeGesture enters Glance with split-slide entrance and draws visible pixels.
    shell.handle_input(ShellInput::WakeGesture, &mut apps);
    assert_eq!(shell.power_state(), PowerState::Glance);
    assert!(shell.should_power_display());
    assert!(shell.needs_render(&apps));

    warmup_frames(&mut shell, &mut apps, &backend, 30, FRAME_DT_S);
    render_mono(&mut shell, &mut apps, &mut backend);
    assert!(
        backend.non_zero_pixels() > 150,
        "Glance bar must render visible waveguide pixels"
    );

    // 3. Idle past 5.0 s -> auto-sleeps to Off, finishes exit slide, gates display & render OFF!
    warmup_frames(&mut shell, &mut apps, &backend, 320, FRAME_DT_S);
    assert_eq!(shell.power_state(), PowerState::Off);
    assert!(!shell.should_power_display());
    assert!(!shell.needs_render(&apps));
}

#[test]
fn wake_hub_crown_opens_all_three_apps() {
    let mut backend = SoftBackend::new();
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new();

    // Wake -> Glance -> CrownShortPress -> Active Hub
    shell.handle_input(ShellInput::WakeGesture, &mut apps);
    shell.handle_input(ShellInput::CrownShortPress, &mut apps);
    assert_eq!(shell.power_state(), PowerState::Active);
    assert_eq!(shell.active_app(), AppId::Hub);
    warmup_frames(&mut shell, &mut apps, &backend, 25, FRAME_DT_S);

    let targets = [(0i16, AppId::Reader), (1, AppId::Nav), (2, AppId::Dashboard), (8, AppId::Settings)];

    for (steps, expected_app) in targets {
        apps.hub.reset_focus();
        shell.handle_input(ShellInput::CrownRotate(steps), &mut apps);
        shell.handle_input(ShellInput::CrownShortPress, &mut apps);
        assert_eq!(
            shell.active_app(),
            expected_app,
            "CrownRotate({steps}) + CrownShortPress should open {expected_app:?}"
        );

        warmup_frames(&mut shell, &mut apps, &backend, 30, FRAME_DT_S);
        render_mono(&mut shell, &mut apps, &mut backend);
        assert!(
            backend.non_zero_pixels() > 300,
            "{expected_app:?} must render rich non-empty pixels"
        );

        // Long-press >0.85s cleanly exits back to Hub
        shell.handle_input(ShellInput::CrownLongPressStart, &mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 60, FRAME_DT_S);
        shell.handle_input(ShellInput::CrownLongPressEnd, &mut apps);
        assert_eq!(shell.active_app(), AppId::Hub);
        warmup_frames(&mut shell, &mut apps, &backend, 25, FRAME_DT_S);
    }
}

#[test]
fn quick_panel_turns_and_a_tap_changes_the_setting_chosen() {
    let mut backend = SoftBackend::new();
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new_active(&mut apps);
    warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
    let (luce, distanza) = (shell.system().brightness, shell.system().distance_preset);

    shell.handle_input(ShellInput::CrownDoubleClick, &mut apps);
    assert!(shell.quick_panel().is_open());
    assert_eq!(shell.quick_panel().selected(), QuickAction::Luce);
    shell.handle_input(ShellInput::TempleTap, &mut apps);
    assert_ne!(shell.system().brightness, luce);
    shell.handle_input(ShellInput::CrownRotate(1), &mut apps);
    shell.handle_input(ShellInput::TempleTap, &mut apps);
    assert_eq!(shell.system().distance_preset, (distanza + 1) % 3);

    warmup_frames(&mut shell, &mut apps, &backend, 40, FRAME_DT_S);
    render_mono(&mut shell, &mut apps, &mut backend);
    assert!(backend.non_zero_pixels() > 500);
}

#[test]
fn handoff_start_nav_pause_by_phone_wake_and_stop_projection() {
    let mut backend = SoftBackend::new();
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new();

    // StartNav wakes glasses directly into NavApp with handoff_active = true.
    shell.on_system_message(SystemMessage::HandoffCmd(HandoffCmd::StartNav), &mut apps);
    assert_eq!(shell.power_state(), PowerState::Active);
    assert_eq!(shell.active_app(), AppId::Nav);
    assert!(shell.system().handoff_active);
    warmup_frames(&mut shell, &mut apps, &backend, 30, FRAME_DT_S);
    render_mono(&mut shell, &mut apps, &mut backend);
    assert!(backend.non_zero_pixels() > 500);

    // Phone screen wakes up -> PauseByPhoneWake sleeps glasses display cleanly!
    shell.on_system_message(
        SystemMessage::HandoffCmd(HandoffCmd::PauseByPhoneWake),
        &mut apps,
    );
    assert_eq!(shell.power_state(), PowerState::Off);
    assert!(shell.is_handoff_paused());
    warmup_frames(&mut shell, &mut apps, &backend, 30, FRAME_DT_S);
    assert!(!shell.should_power_display());

    // StopProjection clears handoff and resets foreground app back to Hub while staying asleep.
    shell.on_system_message(
        SystemMessage::HandoffCmd(HandoffCmd::StopProjection),
        &mut apps,
    );
    assert!(!shell.system().handoff_active);
    assert!(!shell.is_handoff_paused());
    assert_eq!(shell.active_app(), AppId::Hub);
    assert_eq!(shell.power_state(), PowerState::Off);
    assert!(!shell.should_power_display());
}

#[test]
fn shake_sleep_unconditionally_sleeps_from_quick_panel_plus_toast() {
    let backend = SoftBackend::new();
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new_active(&mut apps);
    warmup_frames(&mut shell, &mut apps, &backend, 20, FRAME_DT_S);

    // Open Quick Panel AND pop a top Toast simultaneously.
    shell.handle_input(ShellInput::CrownDoubleClick, &mut apps);
    shell.on_notify_message(NotifyMessage::Toast(sample_toast(77, 4500)));
    warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
    assert!(shell.quick_panel().is_open());
    assert!(shell.toast().is_visible());

    // ShakeSleep MUST unconditionally dismiss Quick Panel & Toast and power off display!
    shell.handle_input(ShellInput::ShakeSleep, &mut apps);
    assert_eq!(shell.power_state(), PowerState::Off);
    assert!(!shell.quick_panel().is_open());
    assert!(!shell.toast().is_visible());

    warmup_frames(&mut shell, &mut apps, &backend, 25, FRAME_DT_S);
    assert!(!shell.should_power_display());
    assert!(!shell.needs_render(&apps));
}

#[test]
fn soft_backend_radial_dim_edge_fade_and_text_sweep_primitives() {
    let mut backend = SoftBackend::new();

    // 1. Radial dimming: center 0.20x, outside outer_r unchanged 1.00x
    backend.clear(200);
    backend.apply_radial_dim(270.0, 110.0, 25.0, 0.20, 255);
    let center_px = backend.pixels()[110 * CANVAS_W + 270];
    let outer_px = backend.pixels()[110 * CANVAS_W + 310];
    assert!(
        (35..=45).contains(&center_px),
        "expected ~40 at radial center, got {center_px}"
    );
    assert_eq!(outer_px, 200, "pixels outside outer_r must remain unchanged");

    // 2. Edge fade: border goes near 0, center stays 200
    backend.clear(200);
    backend.apply_edge_fade(40.0, 40.0, 20.0, 20.0);
    assert!(backend.pixels()[110 * CANVAS_W] < 10);
    assert!(backend.pixels()[110 * CANVAS_W + (CANVAS_W - 1)] < 10);
    assert!(backend.pixels()[270] < 10);
    assert!(backend.pixels()[(CANVAS_H - 1) * CANVAS_W + 270] < 10);
    assert_eq!(backend.pixels()[110 * CANVAS_W + 270], 200);

    // 3. Per-pixel text sweep: left half brighter than right half
    backend.clear(0);
    backend.draw_text_sweep(
        "随记忆一直晃到现在",
        270.0,
        110.0,
        18,
        0.50,
        24.0,
        luma::BRIGHT,
        luma::DIM,
        255,
        TextAlign::Center,
    );
    let mut left_max = 0u8;
    let mut right_max = 0u8;
    for y in 95..125 {
        for x in 180..255 {
            left_max = left_max.max(backend.pixels()[y * CANVAS_W + x]);
        }
        for x in 285..360 {
            right_max = right_max.max(backend.pixels()[y * CANVAS_W + x]);
        }
    }
    assert!(
        left_max >= 200 && right_max > 50 && left_max > right_max + 60,
        "expected bright left ({left_max}) > dim right ({right_max})"
    );

    // 4. Scissor clip prevents drawing outside clip rect
    backend.clear(0);
    backend.set_clip(Some(RectF::new(100.0, 50.0, 40.0, 40.0)));
    backend.fill_rect(RectF::new(0.0, 0.0, 540.0, 220.0), 0.0, 255, 255);
    backend.set_clip(None);
    assert_eq!(backend.pixels()[10 * CANVAS_W + 10], 0);
    assert_eq!(backend.pixels()[70 * CANVAS_W + 120], 255);
}

// ============================================================================
// Exhaustive End-to-End Power & UX Regression Suite
// ============================================================================

#[test]
fn universal_zero_redraw_convergence_across_all_eleven_static_screens() {
    let backend = SoftBackend::new();

    // 1. The app menu at rest on its first item
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.wake_to_active(&mut apps);
        assert_eq!(shell.active_app(), AppId::Hub);
        assert_converges_to_zero_redraw("Hub center", &mut shell, &mut apps, &backend, 90);
        assert!(shell.should_power_display());
    }

    // 2. The app menu after steps of the crown (Navigation)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.wake_to_active(&mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 30, FRAME_DT_S);
        shell.handle_input(ShellInput::CrownRotate(1), &mut apps);
        assert_eq!(apps.hub.focused(), MenuTarget::App(AppId::Nav));
        assert_converges_to_zero_redraw("Hub focused", &mut shell, &mut apps, &backend, 120);
        assert!(shell.should_power_display());
    }

    // 3. Glance (settled after 0.34 s split-slide entrance, before 4.5 s timeout)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.handle_input(ShellInput::WakeGesture, &mut apps);
        assert_eq!(shell.power_state(), PowerState::Glance);
        assert_converges_to_zero_redraw("Glance", &mut shell, &mut apps, &backend, 60);
        assert_eq!(shell.power_state(), PowerState::Glance);
        assert!(shell.should_power_display());
    }

    // 4. Settings (the list moved on two rows)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.wake_to_active(&mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        shell.open_settings(&mut apps);
        assert_eq!(shell.active_app(), AppId::Settings);
        shell.handle_input(ShellInput::CrownRotate(2), &mut apps);
        assert_eq!(apps.settings.selected_row(), SettingRow::WakeMode);
        assert_converges_to_zero_redraw("Settings", &mut shell, &mut apps, &backend, 120);
        assert!(shell.should_power_display());
    }

    // 5. Paused Music (paused via CrownShortPress, pause pulse settled)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.on_system_message(SystemMessage::HandoffCmd(HandoffCmd::StartMusic), &mut apps);
        assert_eq!(shell.active_app(), AppId::Music);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert!(apps.music.playing());
        shell.handle_input(ShellInput::CrownShortPress, &mut apps);
        assert!(!apps.music.playing());
        assert_converges_to_zero_redraw("Paused Music", &mut shell, &mut apps, &backend, 160);
        assert!(shell.should_power_display());
    }

    // 6. Live End-of-Track Music (playing == true in live mode, reaches duration_ms & clamps)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.on_system_message(SystemMessage::HandoffCmd(HandoffCmd::StartMusic), &mut apps);
        shell.on_app_payload(
            &AppPayload::Music(MusicMessage::Meta(MusicMeta {
                playing: true,
                volume_pct: 70,
                duration_ms: 180_000,
                position_ms: 179_850,
                title: hstr("晴天"),
                artist: hstr("周杰伦"),
            })),
            &mut apps,
        );
        shell.on_app_payload(
            &AppPayload::Music(MusicMessage::LyricLine(MusicLyricLine {
                line_index: 0,
                start_ms: 175_000,
                dur_ms: 4_500,
                text: hstr("刮风这天我试过握着你手"),
                syllables: HVec::new(),
            })),
            &mut apps,
        );
        // Step past 180_000 ms so playback clamps at EOF while playing remains true!
        assert_converges_to_zero_redraw(
            "Live End-of-Track Music",
            &mut shell,
            &mut apps,
            &backend,
            150,
        );
        assert!(apps.music.live_mode());
        assert!(apps.music.playing());
        assert_eq!(apps.music.position_ms(), 180_000);
    }

    // 7. Il navigatore e il teleprompter senza niente da mostrare
    for comando in [HandoffCmd::StartNav, HandoffCmd::StartReader] {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.on_system_message(SystemMessage::HandoffCmd(comando), &mut apps);
        assert_converges_to_zero_redraw("fermo", &mut shell, &mut apps, &backend, 90);
    }

    // 8. Quick Panel idle (open, pointer settled)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.wake_to_active(&mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        shell.handle_input(ShellInput::CrownDoubleClick, &mut apps);
        assert!(shell.quick_panel().is_open());
        assert_converges_to_zero_redraw(
            "Quick Panel idle",
            &mut shell,
            &mut apps,
            &backend,
            120,
        );
        assert!(shell.quick_panel().is_open());
    }
}

#[test]
fn unconditional_shake_sleep_from_every_os_state_clears_handoff_and_powers_off() {
    let backend = SoftBackend::new();

    let verify_shake_sleeps = |state_name: &str,
                               shell: &mut IoLocalShell,
                               apps: &mut IoLocalAppSet,
                               expect_handoff_ended: bool| {
        let _ = shell.drain_outbound();
        shell.handle_input(ShellInput::ShakeSleep, apps);

        assert_eq!(
            shell.power_state(),
            PowerState::Off,
            "ShakeSleep from {state_name} must enter PowerState::Off immediately"
        );
        assert!(
            !shell.system().handoff_active,
            "ShakeSleep from {state_name} must clear handoff_active"
        );
        assert_eq!(
            shell.handoff_app(),
            None,
            "ShakeSleep from {state_name} must clear handoff_app"
        );
        assert!(
            !shell.quick_panel().is_open(),
            "ShakeSleep from {state_name} must close Quick Panel"
        );
        assert!(
            !shell.toast().is_visible(),
            "ShakeSleep from {state_name} must clear Toast"
        );

        let outbound = shell.drain_outbound();
        if expect_handoff_ended {
            assert!(
                outbound.contains(&ShellOutbound::HandoffEndedByGlasses),
                "ShakeSleep from {state_name} with active handoff must emit HandoffEndedByGlasses"
            );
        }

        // Brisk shake-damped exit settles cleanly to display off & zero redraws.
        warmup_frames(shell, apps, &backend, 35, FRAME_DT_S);
        assert!(
            !shell.should_power_display(),
            "ShakeSleep from {state_name} must power display completely off after exit settles"
        );
        assert!(
            !shell.needs_render(apps),
            "ShakeSleep from {state_name} must reach zero redraws after exit settles"
        );
    };

    // 1. Hub
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.wake_to_active(&mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert_eq!(shell.active_app(), AppId::Hub);
        verify_shake_sleeps("Hub", &mut shell, &mut apps, false);
    }

    // 2. Nav (with handoff_active = true)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.on_system_message(SystemMessage::HandoffCmd(HandoffCmd::StartNav), &mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert_eq!(shell.active_app(), AppId::Nav);
        assert!(shell.system().handoff_active);
        verify_shake_sleeps("Nav", &mut shell, &mut apps, true);
    }

    // 3. Music (with handoff_active = true)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.on_system_message(SystemMessage::HandoffCmd(HandoffCmd::StartMusic), &mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert_eq!(shell.active_app(), AppId::Music);
        assert!(shell.system().handoff_active);
        verify_shake_sleeps("Music", &mut shell, &mut apps, true);
    }

    // 4. Reader (with handoff_active = true & active AutoRollSpeed)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.on_system_message(SystemMessage::HandoffCmd(HandoffCmd::StartReader), &mut apps);
        shell.handle_input(ShellInput::CrownShortPress, &mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert_eq!(shell.active_app(), AppId::Reader);
        assert!(shell.system().handoff_active);
        verify_shake_sleeps("Reader", &mut shell, &mut apps, true);
    }

    // 5. Settings
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.wake_to_active(&mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        shell.open_settings(&mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert_eq!(shell.active_app(), AppId::Settings);
        verify_shake_sleeps("Settings", &mut shell, &mut apps, false);
    }

    // 6. Quick Panel (open over active handoff Nav app)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.on_system_message(SystemMessage::HandoffCmd(HandoffCmd::StartNav), &mut apps);
        shell.handle_input(ShellInput::CrownDoubleClick, &mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert!(shell.quick_panel().is_open());
        assert!(shell.system().handoff_active);
        verify_shake_sleeps("Quick Panel", &mut shell, &mut apps, true);
    }

    // 7. Glance (including while a handoff was paused by phone wake)
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.on_system_message(SystemMessage::HandoffCmd(HandoffCmd::StartNav), &mut apps);
        shell.on_system_message(
            SystemMessage::HandoffCmd(HandoffCmd::PauseByPhoneWake),
            &mut apps,
        );
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        shell.handle_input(ShellInput::WakeGesture, &mut apps);
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert_eq!(shell.power_state(), PowerState::Glance);
        assert!(shell.system().handoff_active);
        verify_shake_sleeps("Glance", &mut shell, &mut apps, true);
    }

    // 8a. Toast over Active screen
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.wake_to_active(&mut apps);
        shell.on_notify_message(NotifyMessage::Toast(sample_toast(801, 4500)));
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert!(shell.toast().is_visible());
        verify_shake_sleeps("Active Toast", &mut shell, &mut apps, false);
    }

    // 8b. Toast waking from PowerState::Off
    {
        let (mut shell, mut apps) = make_clock_seeded_os();
        shell.on_notify_message(NotifyMessage::Toast(sample_toast(802, 4500)));
        warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
        assert_eq!(shell.power_state(), PowerState::Off);
        assert!(shell.toast().is_visible());
        assert!(shell.should_power_display());
        verify_shake_sleeps("Off-State Toast", &mut shell, &mut apps, false);
    }
}

#[test]
fn off_state_inbound_toast_wakes_display_even_after_10us_tick() {
    let mut backend = SoftBackend::new();
    let (mut shell, mut apps) = make_clock_seeded_os();

    assert_eq!(shell.power_state(), PowerState::Off);
    assert!(!shell.should_power_display());
    assert!(!shell.needs_render(&apps));

    // Inbound BLE Notification Toast arrives while display is Off.
    shell.on_notify_message(NotifyMessage::Toast(sample_toast(901, 1500)));
    // Simulate firmware waking from WFI / OS_EVENT_CH with a tiny 10 µs first tick!
    shell.tick(10e-6, &mut apps);

    assert_eq!(shell.power_state(), PowerState::Off);
    assert!(
        shell.toast().is_visible(),
        "Toast must report visible immediately after a 10 µs tick"
    );
    assert!(
        shell.should_power_display(),
        "Off-state inbound Toast MUST wake waveguide display after a 10 µs tick"
    );
    assert!(
        shell.needs_render(&apps),
        "Off-state inbound Toast MUST schedule rendering immediately"
    );

    // Step forward so Toast slides visibly into view and renders crisp waveguide pixels.
    warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
    render_mono(&mut shell, &mut apps, &mut backend);
    assert!(
        backend.non_zero_pixels() > 150,
        "Woken Off-state Toast must render visible pixels"
    );

    // After 1.5 s TTL + slide-out spring completes, display powers back off cleanly!
    warmup_frames(&mut shell, &mut apps, &backend, 140, FRAME_DT_S);
    assert!(!shell.toast().is_visible());
    assert!(!shell.should_power_display());
    assert!(!shell.needs_render(&apps));
}

#[test]
fn bidirectional_local_settings_sync_emits_without_echo_loop() {
    let backend = SoftBackend::new();
    let (mut shell, mut apps) = make_clock_seeded_os();

    // Open real SettingsApp from Hub (`CrownRotate(4)` + `CrownShortPress`).
    shell.wake_to_active(&mut apps);
    warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
    shell.open_settings(&mut apps);
    assert_eq!(shell.active_app(), AppId::Settings);
    warmup_frames(&mut shell, &mut apps, &backend, 24, FRAME_DT_S);
    let _ = shell.drain_outbound();

    // Aperta la luce, uno scatto indietro la abbassa.
    assert_eq!(apps.settings.selected_row(), SettingRow::Brightness);
    let prima = shell.system().brightness;
    shell.handle_input(ShellInput::CrownShortPress, &mut apps);
    shell.handle_input(ShellInput::CrownRotate(-1), &mut apps);
    let adesso = shell.system().brightness;
    assert!(adesso < prima);
    let expected_local_sync = shell.settings_sync();

    let out_local = shell.drain_outbound();
    assert!(
        out_local.contains(&ShellOutbound::ApplyHardwareSetting(
            HardwareSetting::Brightness(adesso)
        )),
        "SettingsApp must emit ApplyHardwareSetting::Brightness"
    );
    assert!(
        out_local.contains(&ShellOutbound::SyncSettings(expected_local_sync)),
        "SettingsApp local toggle MUST emit ShellOutbound::SyncSettings back to companion phone"
    );

    // Inbound SystemMessage::SettingsSync applies and returns the exact synchronized readback.
    let remote_sync = SettingsSync {
        wake_mode: WakeMode::HeadDown,
        distance_preset: 2,
        brightness: 145,
        parallax_pct: 120,
        light_home: false,
        tap_sensitivity: 2,
        wake_angle_deg: 60,
        debug_hud: false,
        captions_enabled: false,
        translation_enabled: true,
        picture_row: 60,
    };
    shell.on_system_message(SystemMessage::SettingsSync(remote_sync), &mut apps);
    assert_eq!(shell.settings_sync(), remote_sync);

    let out_remote = shell.drain_outbound();
    assert!(
        out_remote.contains(&ShellOutbound::ApplyHardwareSetting(HardwareSetting::All(
            remote_sync
        ))),
        "Inbound SettingsSync must apply hardware settings"
    );
    assert!(
        out_remote.contains(&ShellOutbound::SyncSettings(remote_sync)),
        "Inbound SettingsSync must return exact settings readback"
    );

    shell.on_system_message(SystemMessage::SettingsRead, &mut apps);
    assert_eq!(
        shell.drain_outbound().as_slice(),
        &[ShellOutbound::SyncSettings(remote_sync)]
    );

    // SettingsApp renders updated remote values and converges cleanly to zero redraws.
    assert_converges_to_zero_redraw(
        "Settings after remote sync",
        &mut shell,
        &mut apps,
        &backend,
        120,
    );
}

// ============================================================================
// Live Interactive 60 fps HTTP Simulator (`--serve`) Tests
// ============================================================================

#[test]
fn the_glasses_start_and_wake_on_the_resting_dashboard_whatever_was_open() {
    use io_local_app_dashboard::View;
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new_active(&mut apps);
    // As the firmware does at the start.
    shell.set_home(AppId::Dashboard, &mut apps);
    assert_eq!((shell.active_app(), apps.dashboard().view()), (AppId::Dashboard, View::Glance));

    // One press is the app menu; its fifth item is the to-dos.
    let settle = |shell: &mut IoLocalShell, apps: &mut IoLocalAppSet| {
        for _ in 0..30 {
            shell.tick(1.0 / 60.0, apps);
        }
    };
    shell.handle_input(ShellInput::CrownShortPress, &mut apps);
    settle(&mut shell, &mut apps);
    assert_eq!(shell.active_app(), AppId::Hub);
    shell.handle_input(ShellInput::CrownRotate(4), &mut apps);
    shell.handle_input(ShellInput::CrownShortPress, &mut apps);
    settle(&mut shell, &mut apps);
    assert_eq!((shell.active_app(), apps.dashboard().view()), (AppId::Dashboard, View::Todos));
    // The view the menu asked for is for that one entry only.
    assert_eq!(shell.system().launch_view, None);

    // The display goes off there and comes on again: home, not the to-dos.
    shell.sleep_immediate();
    assert_eq!(shell.power_state(), PowerState::Off);
    shell.wake_to_active(&mut apps);
    settle(&mut shell, &mut apps);
    assert_eq!((shell.active_app(), apps.dashboard().view()), (AppId::Dashboard, View::Glance));

    // Asleep in the menu itself, the same.
    shell.handle_input(ShellInput::CrownShortPress, &mut apps);
    settle(&mut shell, &mut apps);
    assert_eq!(shell.active_app(), AppId::Hub);
    shell.sleep_immediate();
    shell.wake_to_active(&mut apps);
    settle(&mut shell, &mut apps);
    assert_eq!((shell.active_app(), apps.dashboard().view()), (AppId::Dashboard, View::Glance));
}

#[test]
fn what_moves_on_the_dashboard_asks_for_frames_only_while_it_moves_and_never_wakes_the_display() {
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new_active(&mut apps);
    shell.set_home(AppId::Dashboard, &mut apps);
    (shell.system_mut().hour, shell.system_mut().minute, shell.system_mut().second) = (9, 41, 0);
    let mut backend = SoftBackend::new();
    // As the glasses' loop does: a frame is drawn only when the shell asks for one. Returns
    // how many were asked for in `ticks` sixtieths of a second.
    let mut run = |shell: &mut IoLocalShell, apps: &mut IoLocalAppSet, ticks: usize| -> u32 {
        let mut asked = 0;
        for _ in 0..ticks {
            shell.tick(1.0 / 60.0, apps);
            if shell.needs_render(apps) {
                asked += 1;
                crate::scenes::render_mono(shell, apps, &mut backend);
            }
        }
        asked
    };
    // The dashboard comes up over the menu in half a second, whole, and then nothing is asked.
    let woke = run(&mut shell, &mut apps, 60);
    assert!((30..=34).contains(&woke), "{woke} frames as the dashboard came up");
    assert_eq!(run(&mut shell, &mut apps, 120), 0, "at rest");

    // The minute turns: the numeral rolls for 375 ms (twenty-three frames, and the one at rest).
    shell.system_mut().minute = 42;
    let rolled = run(&mut shell, &mut apps, 60);
    assert!((21..=26).contains(&rolled), "{rolled} frames for the minute");
    assert_eq!(run(&mut shell, &mut apps, 120), 0, "at rest again");

    // Motion reduced, by the wearer or because the battery is low: the minute is one frame.
    shell.system_mut().motion_full = false;
    run(&mut shell, &mut apps, 2);
    shell.system_mut().minute = 43;
    assert_eq!(run(&mut shell, &mut apps, 60), 1);
    shell.system_mut().motion_full = true;
    (shell.system_mut().battery_left_pct, shell.system_mut().battery_right_pct) = (60, 19);
    run(&mut shell, &mut apps, 2);
    assert_eq!(shell.system().motion, io_local_ui::motion::MotionPolicy::Reduced);
    shell.system_mut().minute = 44;
    assert_eq!(run(&mut shell, &mut apps, 60), 1);
    (shell.system_mut().battery_left_pct, shell.system_mut().battery_right_pct) = (60, 80);

    // Walking (the head bobs, as the sensor says it while an app follows the head): reduced,
    // and full again a moment after standing still.
    for n in 0..180 {
        let bob = 45.0 * (n as f32 / 60.0 * 2.0 * core::f32::consts::TAU).sin();
        let motion = ShellInput::ImuMotion { yaw_deg: 0.0, pitch_deg: 0.0, roll_deg: 0.0, yaw_rate_dps: 0.0, pitch_rate_dps: bob, dt_s: 1.0 / 60.0 };
        shell.handle_input(motion, &mut apps);
        shell.tick(1.0 / 60.0, &mut apps);
    }
    assert_eq!(shell.system().motion, io_local_ui::motion::MotionPolicy::Reduced);
    run(&mut shell, &mut apps, 300);
    assert_eq!(shell.system().motion, io_local_ui::motion::MotionPolicy::Full);

    // The display off: the minute turning and speech being heard ask for nothing, and it
    // stays off.
    shell.sleep_immediate();
    run(&mut shell, &mut apps, 60);
    assert!(!shell.should_power_display());
    shell.system_mut().minute = 45;
    shell.system_mut().speech_level = 200;
    assert_eq!(run(&mut shell, &mut apps, 120), 0);
    assert!(!shell.should_power_display());
    assert_eq!(shell.power_state(), PowerState::Off);
}

/// One quick turn of the crown: clicks 60 ms apart.
fn quick_turn(shell: &mut IoLocalShell, apps: &mut IoLocalAppSet, way: i8, clicks: u32) {
    for _ in 0..clicks {
        shell.handle_input(ShellInput::CrownRotate(way.into()), apps);
        shell.tick(0.06, apps);
    }
}

#[test]
fn a_quick_turn_never_leaves_the_app_that_is_open() {
    for app in [AppId::Dashboard, AppId::Settings, AppId::Hosted, AppId::Reader, AppId::Nav] {
        for way in [-1i8, 1] {
            let mut apps = IoLocalAppSet::new();
            let mut shell = IoLocalShell::new_active(&mut apps);
            shell.set_home(app, &mut apps);
            quick_turn(&mut shell, &mut apps, way, 60);
            assert_eq!(shell.active_app(), app, "{way}");
        }
    }
}

#[test]
fn the_turn_that_wakes_the_display_does_not_run_on_past_home() {
    use io_local_app_dashboard::View;
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new_active(&mut apps);
    shell.set_home(AppId::Dashboard, &mut apps);
    shell.tick(1.0, &mut apps);
    shell.sleep_immediate();
    shell.tick(1.0, &mut apps);
    quick_turn(&mut shell, &mut apps, 1, 40);
    assert_eq!((shell.active_app(), apps.dashboard().view()), (AppId::Dashboard, View::Glance));
}

#[test]
fn the_time_between_turns_is_the_hosts_own_when_it_gives_one() {
    let mut apps = IoLocalAppSet::new();
    let mut shell = IoLocalShell::new_active(&mut apps);
    shell.tick(0.25, &mut apps);
    assert_eq!(shell.system().now_ms, 250);
    shell.set_now_ms(7_000);
    shell.tick(0.25, &mut apps);
    shell.advance_clock(4.0);
    assert_eq!(shell.system().now_ms, 7_000);
}

/// Hosted apps under the real shell: what belongs to the glasses never reaches the app.
mod hosted_apps {
    use super::*;
    use io_local_protocol::hosted::{Align, FrameWriter, HostedApp, HostedMessage, HostedReply, Op, Tone, frame_part};
    use io_local_shell::ShellOutbound;

    struct Rig {
        shell: IoLocalShell,
        apps: IoLocalAppSet,
    }

    impl Rig {
        fn say(&mut self, message: HostedMessage) {
            self.shell.on_app_payload(&AppPayload::Hosted(message), &mut self.apps);
        }
        fn rest(&mut self, s: f32) {
            for _ in 0..(s / 0.02) as usize {
                self.shell.tick(0.02, &mut self.apps);
            }
        }
        fn input(&mut self, input: ShellInput) {
            self.shell.handle_input(input, &mut self.apps);
            self.shell.tick(0.02, &mut self.apps);
        }
        fn said(&mut self) -> Vec<HostedReply> {
            let of = |event: &ShellOutbound| match event {
                ShellOutbound::SendHosted(reply) => Some(*reply),
                _ => None,
            };
            self.shell.drain_outbound().iter().filter_map(of).collect()
        }
        fn draw(&mut self, session: u8, rev: u16) {
            let mut buf = [0u8; 256];
            let mut w = FrameWriter::new(&mut buf).unwrap();
            w.push(Op::Text { x: 270, y: 100, size: 22, align: Align::Center, tone: Tone::Peak, text: "Hello" }).unwrap();
            let n = w.finish();
            self.say(frame_part(&buf[..n], session, rev, 0).unwrap());
        }
        /// The menu, its item before the last, the first app, and that app drawing.
        fn open() -> Self {
            let mut apps = IoLocalAppSet::new();
            let mut shell = IoLocalShell::new_active(&mut apps);
            shell.set_home(AppId::Dashboard, &mut apps);
            let mut rig = Self { shell, apps };
            rig.say(HostedMessage::Catalog([HostedApp { id: 5, icon: 0, name: "One".try_into().unwrap() }].into_iter().collect()));
            rig.input(ShellInput::CrownShortPress);
            rig.input(ShellInput::CrownRotate(-2));
            rig.rest(0.5);
            rig.input(ShellInput::CrownShortPress);
            assert_eq!(rig.shell.active_app(), AppId::Hosted);
            rig.rest(0.5);
            rig.input(ShellInput::CrownShortPress);
            let session = match rig.said()[..] {
                [HostedReply::Open { id: 5, session }] => session,
                ref other => panic!("{other:?}"),
            };
            rig.draw(session, 1);
            rig.rest(0.5);
            assert!(matches!(rig.said()[..], [HostedReply::Status { shown: 1, .. }]));
            rig
        }
    }

    #[test]
    fn a_double_press_a_long_press_and_a_shake_stay_with_the_glasses() {
        let inputs = |rig: &mut Rig| rig.said().iter().filter(|r| matches!(r, HostedReply::Input { .. })).count();
        let mut rig = Rig::open();
        rig.input(ShellInput::CrownRotate(1));
        rig.input(ShellInput::CrownShortPress);
        assert_eq!(inputs(&mut rig), 2);

        // Double press: Claude, over the app; what is done there is not the app's either.
        rig.input(ShellInput::CrownDoubleClick);
        rig.input(ShellInput::CrownRotate(1));
        rig.rest(0.5);
        assert_eq!((inputs(&mut rig), rig.shell.active_app()), (0, AppId::Hosted));
        let mut rig = Rig::open();

        // Long press: home, and the app is closed on the glasses.
        rig.input(ShellInput::CrownLongPressStart);
        rig.rest(1.2);
        rig.input(ShellInput::CrownLongPressEnd);
        assert_eq!((inputs(&mut rig), rig.shell.active_app()), (0, AppId::Dashboard));
        assert!(rig.apps.hosted.open_session().is_none());

        // A shake: the display goes off.
        let mut rig = Rig::open();
        rig.input(ShellInput::ShakeSleep);
        rig.rest(1.0);
        assert_eq!(inputs(&mut rig), 0);
        assert!(!rig.shell.should_power_display());
    }

    #[test]
    fn a_still_app_is_not_drawn_again_and_does_not_hold_the_display_on() {
        let mut rig = Rig::open();
        let mut backend = SoftBackend::without_font();
        rig.rest(1.0);
        crate::scenes::render_mono(&mut rig.shell, &mut rig.apps, &mut backend);
        rig.rest(1.0);
        assert!(!rig.shell.needs_render(&rig.apps), "nothing new, nothing drawn");
        assert!(rig.shell.recommended_sleep_ms() <= 250, "looked in on, to notice a silent app");
        rig.draw(1, 2);
        rig.rest(0.1);
        assert!(rig.shell.needs_render(&rig.apps));
        // Kept alive by its phone for a minute, untouched: the display still goes off.
        for _ in 0..12 {
            rig.say(HostedMessage::Keepalive { session: 1 });
            rig.rest(5.0);
        }
        assert!(!rig.shell.should_power_display());
    }

    #[test]
    fn a_banner_comes_up_over_an_app_and_the_app_stays() {
        let mut rig = Rig::open();
        rig.shell.on_notify_message(NotifyMessage::Toast(io_local_shell::own_card_toast("Reminder", "Call home", 5000)));
        rig.rest(0.5);
        assert!(rig.shell.toast().is_presenting());
        assert_eq!(rig.shell.active_app(), AppId::Hosted);
    }
}
