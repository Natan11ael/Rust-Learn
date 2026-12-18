#![windows_subsystem = "windows"] // Oculta o terminal preto ao abrir

use std::ffi::CString;
use std::ptr;

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxA(
        hWnd: *mut std::ffi::c_void,
        lpText: *const i8,
        lpCaption: *const i8,
        uType: u32,
    ) -> i32;
}

fn main() {
    let texto = CString::new("hello world").unwrap();
    let titulo = CString::new("Minha Janela").unwrap();

    unsafe {
        MessageBoxA(ptr::null_mut(), texto.as_ptr(), titulo.as_ptr(), 0);
    }
}
