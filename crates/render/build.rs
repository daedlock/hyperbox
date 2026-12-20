//! Builds the QML module `Hyperbox.Render`: litehtml (vendored, with its gumbo parser) as a
//! static library, and the container and document item as C++ of the module. Cargo only: no
//! CMake, no system package.

use std::path::{Path, PathBuf};
use std::process::Command;

use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    println!("cargo::rerun-if-changed=cpp");
    println!("cargo::rerun-if-changed=third_party");
    build_litehtml();
    // SAFETY: only adds include paths for this crate's own headers and Qt's.
    unsafe {
        CxxQtBuilder::new_qml_module(QmlModule::new("Hyperbox.Render"))
            .qt_module("Quick")
            .cpp_files(["cpp/htmlcontainer.h", "cpp/htmlcontainer.cpp"])
            .cpp_files(["cpp/maildocument.h", "cpp/maildocument.cpp"])
            .cpp_files(["cpp/pdfplan.h", "cpp/pdfplan.cpp"])
            .cpp_files(["cpp/pdfrender.cpp"])
            .cc_builder(|cc| {
                cc.flag_if_supported("-pipe");
                cc.include("cpp");
                cc.include("third_party/litehtml/include");
                // The scene graph's rectangle node (rounded corners, gradients, a pen) is private
                // Qt API, as the QML Rectangle uses it.
                let qt = QtHeaders::find();
                for module in ["QtCore", "QtGui", "QtQml", "QtQuick"] {
                    let private = qt.private(module);
                    cc.include(private.join(module));
                    cc.include(private);
                    // A private header includes its public one by name (`qrawfont.h`), so
                    // every module's public folder is on the path, QtGui's too (the crate
                    // links it through QtQuick only).
                    cc.include(qt.public(module));
                }
            })
            .build()
            .export();
    }
}

/// Where the Qt of this build keeps its headers (QMAKE, else qmake6, else qmake), as the app
/// crate finds them.
struct QtHeaders {
    headers: PathBuf,
    libs: PathBuf,
    version: String,
}

impl QtHeaders {
    fn find() -> Self {
        let query = |qmake: &str, key: &str| {
            Command::new(qmake)
                .args(["-query", key])
                .output()
                .ok()
                .filter(|out| out.status.success())
                .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        };
        let qmake = std::env::var("QMAKE").ok();
        let candidates = qmake
            .as_deref()
            .map_or(vec!["qmake6", "qmake"], |q| vec![q]);
        for qmake in candidates {
            if let (Some(headers), Some(libs), Some(version)) = (
                query(qmake, "QT_INSTALL_HEADERS"),
                query(qmake, "QT_INSTALL_LIBS"),
                query(qmake, "QT_VERSION"),
            ) {
                return Self {
                    headers: PathBuf::from(headers),
                    libs: PathBuf::from(libs),
                    version,
                };
            }
        }
        panic!("qmake not found: set QMAKE")
    }

    /// The public headers of `module`: under the header root, or in the module's framework on
    /// macOS.
    fn public(&self, module: &str) -> PathBuf {
        let plain = self.headers.join(module);
        if plain.is_dir() {
            return plain;
        }
        self.libs.join(format!("{module}.framework/Headers"))
    }

    /// The private headers of `module` (`<module>/<version>/`): under the header root, or in the
    /// module's framework on macOS.
    fn private(&self, module: &str) -> PathBuf {
        let plain = self.headers.join(module).join(&self.version);
        if plain.is_dir() {
            return plain;
        }
        self.libs
            .join(format!("{module}.framework/Headers"))
            .join(&self.version)
    }
}

/// litehtml (docs/adr/0022), from the vendored sources in `third_party/litehtml` with its gumbo
/// HTML parser, as one static library. Cargo only: no CMake, no system package.
fn build_litehtml() {
    let root = Path::new("third_party/litehtml");
    let gumbo = root.join("src/gumbo");
    let c_files = sorted(&gumbo, "c");
    let mut c = cc::Build::new();
    // MSVC's C library has no `strings.h`: gumbo's own shim stands in for it.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        c.include(gumbo.join("visualc/include"));
    }
    c.files(&c_files)
        .include(gumbo.join("include"))
        .include(gumbo.join("include/gumbo"))
        .std("c99")
        .warnings(false)
        // Optimized in every profile: a debug build lays mail out as the release does (a page of
        // real mail took hundreds of ms at -O0).
        .opt_level(2)
        .compile("gumbo");
    let cpp_files = sorted(&root.join("src"), "cpp");
    cc::Build::new()
        .cpp(true)
        .files(&cpp_files)
        .include(root.join("include"))
        .include(root.join("include/litehtml"))
        .include(root.join("src"))
        .include(gumbo.join("include"))
        .std("c++17")
        .warnings(false)
        .flag_if_supported("-pipe")
        .opt_level(2)
        .compile("litehtml");
}

/// The files with `extension` directly in `dir`, sorted, so the build is the same on every machine.
fn sorted(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == extension))
        .collect();
    files.sort();
    files
}
