use std::ffi::{c_char, c_int, c_void, CStr, CString};

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
}

const RTLD_NOW: c_int = 2;

fn last_error() -> String {
    unsafe {
        let e = dlerror();
        if e.is_null() {
            "(no dlerror)".into()
        } else {
            CStr::from_ptr(e).to_string_lossy().into_owned()
        }
    }
}

// Usage: dlopen <path-to-plugin.so>. The plugin must be built against the
// Relibc sysroot; host glibc libraries must not be loaded into this process.
fn main() {
    let path = std::env::args().nth(1).expect("usage: dlopen <plugin.so>");
    let path = CString::new(path).unwrap();
    unsafe {
        let h = dlopen(path.as_ptr(), RTLD_NOW);
        if h.is_null() {
            println!("dlopen failed: {}", last_error());
            return;
        }
        let sym = CString::new("plugin_add").unwrap();
        let p = dlsym(h, sym.as_ptr());
        if p.is_null() {
            println!("dlsym failed: {}", last_error());
            return;
        }
        let f: extern "C" fn(c_int, c_int) -> c_int = std::mem::transmute(p);
        println!("plugin_add(2, 3) = {}", f(2, 3));
    }
}
