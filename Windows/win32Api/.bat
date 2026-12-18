@echo off
rustc main.rs
start "" "%~dp0main.exe"