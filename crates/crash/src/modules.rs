//! The modules mapped into the process: the binary and each shared library, with its load
//! address and the ID that names its symbols (the GNU build ID on Linux, the Mach-O UUID on
//! macOS), as the server's symbol store keys them.

use std::fs;
use std::io;
use std::path::Path;

use findshlibs::{IterationControl, SharedLibrary, SharedLibraryId, TargetSharedLibrary};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Elf,
    Macho,
}

impl ImageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ImageKind::Elf => "elf",
            ImageKind::Macho => "macho",
        }
    }

    fn parse(text: &str) -> Option<ImageKind> {
        match text {
            "elf" => Some(ImageKind::Elf),
            "macho" => Some(ImageKind::Macho),
            _ => None,
        }
    }
}

/// One loaded module. `file` is the file name only: its folder can hold the person's home.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    pub base: u64,
    pub size: u64,
    /// The address the file asks to be loaded at (`base` minus the slide).
    pub vmaddr: u64,
    pub kind: ImageKind,
    /// A UUID: on Linux the first 16 bytes of the build ID as a little-endian GUID, as the
    /// symbol tools compute it; on macOS the Mach-O UUID in capitals.
    pub debug_id: String,
    /// The whole GNU build ID in hex, on Linux.
    pub code_id: Option<String>,
    pub file: String,
}

impl Module {
    pub fn holds(&self, addr: u64) -> bool {
        addr >= self.base && addr - self.base < self.size
    }

    fn line(&self) -> String {
        format!(
            "module {:x} {:x} {:x} {} {} {} {}",
            self.base,
            self.size,
            self.vmaddr,
            self.kind.as_str(),
            self.debug_id,
            self.code_id.as_deref().unwrap_or("-"),
            self.file
        )
    }

    pub(crate) fn parse(line: &str) -> Option<Module> {
        let mut parts = line.strip_prefix("module ")?.splitn(7, ' ');
        let hex = |s: Option<&str>| u64::from_str_radix(s?, 16).ok();
        Some(Module {
            base: hex(parts.next())?,
            size: hex(parts.next())?,
            vmaddr: hex(parts.next())?,
            kind: ImageKind::parse(parts.next()?)?,
            debug_id: parts.next()?.to_owned(),
            code_id: parts.next().filter(|c| *c != "-").map(str::to_owned),
            file: parts.next()?.to_owned(),
        })
    }

    pub(crate) fn lines(modules: &[Module]) -> String {
        modules.iter().map(|m| m.line() + "\n").collect()
    }
}

/// The modules mapped now, by load address. A module without an ID (a few system mappings)
/// is left out: no symbols can be found for it.
pub fn loaded() -> Vec<Module> {
    let mut modules = Vec::new();
    TargetSharedLibrary::each(|lib| {
        let Some(debug_id) = lib.debug_id().as_ref().and_then(debug_id) else {
            return IterationControl::Continue;
        };
        let code_id = match lib.id() {
            Some(SharedLibraryId::GnuBuildId(bytes)) => Some(hex(&bytes)),
            _ => None,
        };
        let name = lib.name().to_string_lossy();
        // The main executable's name is empty on Linux.
        let path = if name.is_empty() {
            std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            name.into_owned()
        };
        let file = path.rsplit('/').next().unwrap_or_default().to_owned();
        modules.push(Module {
            base: lib.actual_load_addr().0 as u64,
            size: lib.len() as u64,
            vmaddr: lib.stated_load_addr().0 as u64,
            kind: if cfg!(target_os = "macos") {
                ImageKind::Macho
            } else {
                ImageKind::Elf
            },
            debug_id,
            code_id,
            file,
        });
        IterationControl::Continue
    });
    modules.sort_by_key(|m| m.base);
    modules
}

/// Writes the modules mapped now to `path`, for the stack of a fatal signal (the handler cannot
/// list them). Call it at start and again when libraries may have loaded (each minute).
pub fn save_modules(path: &Path) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, Module::lines(&loaded()))?;
    fs::rename(tmp, path)
}

pub(crate) fn read_modules(path: &Path) -> Vec<Module> {
    fs::read_to_string(path)
        .map(|text| text.lines().filter_map(Module::parse).collect())
        .unwrap_or_default()
}

fn debug_id(id: &SharedLibraryId) -> Option<String> {
    match id {
        SharedLibraryId::GnuBuildId(bytes) if !bytes.is_empty() => {
            let mut b = [0u8; 16];
            let n = bytes.len().min(16);
            b[..n].copy_from_slice(&bytes[..n]);
            // The symbol tools read the build ID of a little-endian ELF as a GUID: the first
            // three fields swapped.
            if cfg!(target_endian = "little") {
                b[0..4].reverse();
                b[4..6].reverse();
                b[6..8].reverse();
            }
            Some(uuid(&b))
        }
        SharedLibraryId::Uuid(bytes) => Some(uuid(bytes).to_uppercase()),
        _ => None,
    }
}

fn uuid(b: &[u8; 16]) -> String {
    let h = hex(b);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_id_reads_as_the_symbol_tools_read_it() {
        let id = SharedLibraryId::GnuBuildId((0x01..=0x14).collect());
        if cfg!(target_endian = "little") {
            assert_eq!(
                debug_id(&id).unwrap(),
                "04030201-0605-0807-090a-0b0c0d0e0f10"
            );
        }
    }

    #[test]
    fn the_test_binary_is_loaded_with_an_id_and_a_plain_file_name() {
        let modules = loaded();
        let here = super::loaded as *const () as usize as u64;
        let own = modules.iter().find(|m| m.holds(here)).expect("own module");
        assert!(!own.debug_id.is_empty());
        assert!(!own.file.contains('/'));
        assert_eq!(Module::parse(&own.line()).as_ref(), Some(own));
    }
}
