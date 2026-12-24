use std::process::Command;

fn main() {
    // O número da versão só muda no lançamento; o commit diz qual código está rodando.
    let commit = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .unwrap_or_default();
    println!("cargo:rustc-env=ARCADIA_COMMIT={}", commit.trim());
    println!("cargo:rerun-if-changed=../.git/logs/HEAD");
    tauri_build::build()
}
