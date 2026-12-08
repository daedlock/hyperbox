//! The name of a function in a library loaded in this process, from its exported symbols. The
//! release binary is stripped: its frames are named by the server from the uploaded symbols, so
//! this only helps frames in Qt and system libraries, which have no uploaded symbols.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::OnceLock;

/// The longest name kept: C++ template names can run to kilobytes.
const LONGEST: usize = 200;

type Demangle =
    unsafe extern "C" fn(*const c_char, *mut c_char, *mut usize, *mut c_int) -> *mut c_char;

/// The function that holds `addr`, when an exported symbol covers it.
pub(crate) fn symbol(addr: u64) -> Option<String> {
    let name = exported(addr)?;
    Some(tidy(&demangle(&name).unwrap_or(name)))
}

/// glibc's `dlinfo.h`: `dladdr1` fills the symbol's table entry.
#[cfg(target_os = "linux")]
const RTLD_DL_SYMENT: std::ffi::c_int = 1;

#[cfg(target_os = "linux")]
fn exported(addr: u64) -> Option<String> {
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    let mut sym: *const libc::Elf64_Sym = std::ptr::null();
    // SAFETY: `info` and `sym` are valid places to fill; dladdr1 only reads the loader's lists.
    let found = unsafe {
        libc::dladdr1(
            addr as *const c_void,
            &mut info,
            (&raw mut sym).cast(),
            RTLD_DL_SYMENT,
        )
    };
    if found == 0 || info.dli_sname.is_null() || sym.is_null() {
        return None;
    }
    // dladdr gives the nearest symbol below the address, also when the address is in a later
    // function that exports nothing: only a symbol whose size covers it names it.
    // SAFETY: `sym` points into the library's symbol table.
    let size = unsafe { (*sym).st_size };
    let start = info.dli_saddr as u64;
    if addr < start || addr - start >= size.max(1) {
        return None;
    }
    // SAFETY: a found symbol's name is a NUL-terminated string in the library.
    Some(
        unsafe { CStr::from_ptr(info.dli_sname) }
            .to_string_lossy()
            .into_owned(),
    )
}

#[cfg(target_os = "macos")]
fn exported(addr: u64) -> Option<String> {
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is a valid place to fill; dladdr only reads the loader's lists.
    if unsafe { libc::dladdr(addr as *const c_void, &mut info) } == 0 || info.dli_sname.is_null() {
        return None;
    }
    // SAFETY: a found symbol's name is a NUL-terminated string in the library.
    let name = unsafe { CStr::from_ptr(info.dli_sname) }.to_string_lossy();
    // The system's libraries keep their local symbols in the shared cache: dladdr then names
    // the nearest exported one, or this placeholder.
    (name != "<redacted>").then(|| name.into_owned())
}

/// A C++ or Rust symbol as source text, through the C++ runtime's demangler when the process
/// has one (Qt brings it).
fn demangle(name: &str) -> Option<String> {
    static FUNCTION: OnceLock<Option<Demangle>> = OnceLock::new();
    let function = (*FUNCTION.get_or_init(|| {
        // SAFETY: looks up a symbol by a NUL-terminated name.
        let f = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"__cxa_demangle".as_ptr()) };
        // SAFETY: when present, the symbol is the Itanium ABI's `__cxa_demangle`.
        (!f.is_null()).then(|| unsafe { std::mem::transmute::<*mut c_void, Demangle>(f) })
    }))?;
    if !name.starts_with("_Z") {
        return None;
    }
    let mangled = std::ffi::CString::new(name).ok()?;
    let mut status = 0;
    // SAFETY: a NUL-terminated input, no buffer (the demangler allocates), a status to fill.
    let out = unsafe {
        function(
            mangled.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut status,
        )
    };
    if status != 0 || out.is_null() {
        return None;
    }
    // SAFETY: the demangler returned a NUL-terminated string from malloc.
    let text = unsafe { CStr::from_ptr(out) }
        .to_string_lossy()
        .into_owned();
    // SAFETY: freed once, with the allocator that made it.
    unsafe { libc::free(out.cast()) };
    Some(text)
}

/// One line of printable text, without Rust's symbol hash, at most [`LONGEST`] bytes.
fn tidy(name: &str) -> String {
    let name = match name.rfind("::h") {
        Some(at)
            if name.len() - at == 19 && name[at + 3..].bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            &name[..at]
        }
        _ => name,
    };
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect();
    if out.len() > LONGEST {
        out.truncate(LONGEST - 3);
        out.push_str("...");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rust_hash_and_odd_bytes_go() {
        assert_eq!(
            tidy("hyperbox::service::start::h0123456789abcdef"),
            "hyperbox::service::start"
        );
        assert_eq!(tidy("a\nb"), "a?b");
        assert_eq!(tidy(&"x".repeat(500)).len(), LONGEST);
    }

    #[test]
    fn an_exported_libc_function_is_named() {
        let name = symbol(libc::getpid as *const () as usize as u64 + 1).expect("a name");
        assert!(name.contains("getpid"), "{name}");
    }
}
