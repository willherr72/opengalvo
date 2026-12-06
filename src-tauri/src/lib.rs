pub mod device;
pub mod geometry;
pub mod limits;
pub mod store;
pub mod usbwatch;
pub mod watchdog;

use device::{Cmd, Device, DeviceEvent, DeviceStatus};
use dbk2jp::{Board, Machine, MachineConfig};
use engrave_core::{compile, Item, Pt};
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use store::{Preset, Store};
use tauri::{Emitter, Manager, WindowEvent};
use watchdog::Watchdog;

struct AppState {
    device: Device,
    store: Store,
    wd: Arc<Mutex<Option<Watchdog>>>,
    wd_stop: Arc<AtomicBool>,
    closing: AtomicBool,
    /// OS USB plug/unplug notifications (None: the device thread polls instead).
    _usb: Option<usbwatch::UsbWatch>,
}

fn emit_event(app: &tauri::AppHandle, ev: DeviceEvent) {
    let _ = match ev {
        DeviceEvent::Status(s) => app.emit("device://status", s),
        DeviceEvent::Progress { sent_s, total_s, pass, passes } => {
            app.emit("device://progress", json!({ "sent_s": sent_s, "total_s": total_s, "pass": pass, "passes": passes }))
        }
        DeviceEvent::Done { stopped, warnings } => app.emit("device://done", json!({ "stopped": stopped, "warnings": warnings })),
        DeviceEvent::Error(m) => app.emit("device://error", m),
    };
}

#[tauri::command]
fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
fn connect(st: tauri::State<AppState>) -> Result<(), String> {
    st.device.send(Cmd::Connect)
}

#[tauri::command]
fn disconnect(st: tauri::State<AppState>) -> Result<(), String> {
    st.device.send(Cmd::Disconnect)
}

#[tauri::command]
fn device_status(st: tauri::State<AppState>) -> DeviceStatus {
    st.device.status()
}

#[tauri::command]
fn frame(st: tauri::State<AppState>, loops: Vec<Vec<Pt>>) -> Result<(), String> {
    st.device.send(Cmd::Frame(loops))
}

#[tauri::command]
fn stop_frame(st: tauri::State<AppState>) -> Result<(), String> {
    st.device.send(Cmd::StopFrame)
}

/// The device command `dry_run` queues: a red trace of the job's actual runs.
pub fn dry_run_cmd(items: &[Item], cfg: &MachineConfig) -> Result<Cmd, String> {
    let job = compile(items, &limits::job_limits(cfg))?;
    Ok(Cmd::DryRun(job.passes.into_iter().flat_map(|p| p.runs).collect()))
}

/// The device command `fire` queues: the compiled job.
pub fn fire_cmd(items: &[Item], cfg: &MachineConfig) -> Result<Cmd, String> {
    Ok(Cmd::Fire(compile(items, &limits::job_limits(cfg))?))
}

#[tauri::command(async)]
fn dry_run(st: tauri::State<AppState>, items: Vec<Item>) -> Result<(), String> {
    st.device.send_job(|| dry_run_cmd(&items, &st.store.machine()))
}

#[tauri::command(async)]
fn fire(st: tauri::State<AppState>, items: Vec<Item>) -> Result<(), String> {
    st.device.send_job(|| fire_cmd(&items, &st.store.machine()))
}

#[tauri::command]
fn orient_trace(st: tauri::State<AppState>) -> Result<(), String> {
    st.device.send(Cmd::OrientTrace)
}

/// Sets the shared flag directly so a blocked mark or trace sees it at once.
#[tauri::command]
fn stop(st: tauri::State<AppState>) -> Result<(), String> {
    st.device.request_stop();
    st.device.send(Cmd::Stop)
}

#[tauri::command(async)]
fn get_machine(st: tauri::State<AppState>) -> MachineConfig {
    st.store.machine()
}

/// Saves the config; a connected device is reconnected so it marks with the new one.
#[tauri::command(async)]
fn save_machine(st: tauri::State<AppState>, config: MachineConfig) -> Result<(), String> {
    let s = st.device.status();
    if st.device.is_busy() || matches!(s.activity, device::Activity::Firing { .. } | device::Activity::DryRun) {
        return Err("Stop the running job before changing the machine settings".into());
    }
    st.store.save_machine(&config)?;
    if s.connected {
        st.device.send(Cmd::Connect)?;
    }
    Ok(())
}

#[tauri::command(async)]
fn get_presets(st: tauri::State<AppState>) -> Vec<Preset> {
    st.store.presets()
}

#[tauri::command(async)]
fn save_presets(st: tauri::State<AppState>, presets: Vec<Preset>) -> Result<(), String> {
    st.store.save_presets(&presets)
}

/// One supervision step: ping, and restart the watchdog once if it died.
fn supervise(wd: &mut Option<Watchdog>, exe: &Option<PathBuf>, cfg: &std::path::Path, restarted: &mut bool) -> bool {
    if wd.as_mut().map_or(false, |w| w.alive() && w.ping()) {
        return true;
    }
    if wd.is_some() && !*restarted {
        *restarted = true;
        if let Some(mut w) = wd.take() {
            w.kill();
        }
        if let Some(exe) = exe {
            *wd = Watchdog::start(exe, cfg).ok();
        }
        return wd.as_mut().map_or(false, |w| w.alive());
    }
    false
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let store = Store::new(dir.clone());
            let cfg_path = store.machine_path();
            // The watchdog reads this file, so make sure it exists.
            if !cfg_path.exists() {
                store.save_machine(&store.machine())?;
            }
            let handle = app.handle().clone();
            let opener: device::Opener = Box::new(|cfg| {
                let board = Board::open(0).map_err(|e| e.to_string())?;
                Machine::open(board, cfg.clone())
            });
            let device = Device::spawn(Store::new(dir), move |ev| emit_event(&handle, ev), opener);

            let exe = watchdog::find_exe();
            let wd = Arc::new(Mutex::new(exe.as_ref().and_then(|e| Watchdog::start(e, &cfg_path).ok())));
            let wd_stop = Arc::new(AtomicBool::new(false));
            {
                let (wd, stop, exe) = (wd.clone(), wd_stop.clone(), exe.clone());
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    let mut restarted = false;
                    while !stop.load(Ordering::SeqCst) {
                        let ok = {
                            let mut g = wd.lock().unwrap_or_else(|p| p.into_inner());
                            supervise(&mut g, &exe, &cfg_path, &mut restarted)
                        };
                        if let Some(st) = h.try_state::<AppState>() {
                            st.device.set_watchdog(ok);
                        }
                        for _ in 0..20 {
                            if stop.load(Ordering::SeqCst) {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                });
            }
            // Learn about an unplugged laser from the OS; poll only if that fails.
            let h = app.handle().clone();
            let usb = usbwatch::watch(dbk2jp::VID, dbk2jp::PID, move |removed| {
                if let Some(st) = h.try_state::<AppState>() {
                    st.device.usb_changed(removed);
                }
            });
            match &usb {
                Ok(_) => device.set_idle_poll(None),
                Err(e) => eprintln!("opengalvo: {e}; polling the laser for unplugs instead"),
            }
            app.manage(AppState { device, store, wd, wd_stop, closing: AtomicBool::new(false), _usb: usb.ok() });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let app = window.app_handle().clone();
                std::thread::spawn(move || {
                    if let Some(st) = app.try_state::<AppState>() {
                        if st.closing.swap(true, Ordering::SeqCst) {
                            return;
                        }
                        let clean = st.device.quit_and_join(Duration::from_secs(10));
                        st.wd_stop.store(true, Ordering::SeqCst);
                        let w = st.wd.lock().unwrap_or_else(|p| p.into_inner()).take();
                        if let Some(w) = w {
                            // No `bye` after a wedged worker or a failed disarm: the
                            // watchdog then sees EOF when we exit and disarms the laser.
                            if clean {
                                w.bye();
                            }
                        }
                    }
                    app.exit(0);
                });
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_version,
            connect,
            disconnect,
            device_status,
            frame,
            stop_frame,
            dry_run,
            fire,
            orient_trace,
            stop,
            get_machine,
            save_machine,
            get_presets,
            save_presets,
            geometry::import_file,
            geometry::add_text,
            geometry::list_font_families,
            geometry::preview,
            geometry::frame_loops,
            geometry::job_summary,
            geometry::grid_items,
            geometry::save_project,
            geometry::open_project
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
