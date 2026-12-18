@echo off
cargo apk build --lib --release --target aarch64-linux-android
adb uninstall com.seuusuario.meuapp
adb install -r target\release\apk\and.apk