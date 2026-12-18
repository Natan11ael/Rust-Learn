@echo off
cargo apk build --lib --release --target aarch64-linux-android

echo Installing app Android...
adb uninstall com.seuusuario.meuapp
adb install -r target\release\apk\and.apk

echo Running app Windows...
cargo run --bin and --release