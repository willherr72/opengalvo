fn main() {
  // tauri.conf.json bundles the watchdog as an externalBin; without it
  // tauri-build fails with a generic error. Say what to do instead.
  let target = std::env::var("TARGET").unwrap_or_default();
  let ext = if target.contains("windows") { ".exe" } else { "" };
  let name = format!("opengalvo-watchdog-{target}{ext}");
  let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries").join(&name);
  println!("cargo:rerun-if-changed={}", path.display());
  if !path.exists() {
    panic!(
      "Missing src-tauri/binaries/{name} — run `npm run build:watchdog` once (npm run tauri dev/build do this automatically)"
    );
  }
  tauri_build::build()
}
