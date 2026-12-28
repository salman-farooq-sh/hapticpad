//! Compiles Main.qml and the Qt glue code of the window.

#[cfg(feature = "gui")]
fn main() {
    use cxx_qt_build::{CxxQtBuilder, QmlModule};

    CxxQtBuilder::new_qml_module(QmlModule::new("hapticpad"))
        .files(["src/gui.rs"])
        // Added as a plain file. Compiling it would tie the window to one version of Qt.
        .qrc_resources(["src/Main.qml"])
        .build();
}

#[cfg(not(feature = "gui"))]
fn main() {}
