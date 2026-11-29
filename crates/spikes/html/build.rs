use cxx_qt_build::CxxQtBuilder;

fn main() {
    // SAFETY: only adds an include path for this crate's own header.
    unsafe {
        CxxQtBuilder::new()
            .qt_module("Quick")
            .qt_module("WebEngineQuick")
            .file("src/webengine.rs")
            .cpp_file("cpp/webengine.cpp")
            .cc_builder(|cc| {
                cc.include("cpp");
            })
            .build();
    }
}
