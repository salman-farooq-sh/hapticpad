// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 salman-farooq-sh

//! The `hapticpad-gui` window. Runs `hapticpad` for everything it does.

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;
use std::pin::Pin;
use std::process::Command;
use std::sync::mpsc::{channel, Sender};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        /// The settings as shown in the window, as printed by `hapticpad status`.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, model, READ, NOTIFY = changed)]
        #[qproperty(QString, vibration, READ, NOTIFY = changed)]
        #[qproperty(QString, level, READ, NOTIFY = changed)]
        #[qproperty(QString, force, READ, NOTIFY = changed)]
        #[qproperty(QString, buttons, READ, NOTIFY = changed)]
        #[qproperty(QString, button_force, cxx_name = "buttonForce", READ, NOTIFY = changed)]
        #[qproperty(QString, error, READ, NOTIFY = changed)]
        type Touchpad = super::TouchpadRust;

        #[qsignal]
        fn changed(self: Pin<&mut Self>);

        /// Runs `hapticpad` with these arguments in the background.
        #[qinvokable]
        fn run(self: Pin<&mut Self>, args: &QString);
    }

    impl cxx_qt::Threading for Touchpad {}
}

#[derive(Default)]
pub struct TouchpadRust {
    model: QString,
    vibration: QString,
    level: QString,
    force: QString,
    buttons: QString,
    button_force: QString,
    error: QString,
    /// Commands for the background thread, which runs them in order.
    commands: Option<Sender<String>>,
    waiting: usize,
}

impl ffi::Touchpad {
    fn run(mut self: Pin<&mut Self>, args: &QString) {
        if self.commands.is_none() {
            let (sender, receiver) = channel::<String>();
            let window = self.qt_thread();
            std::thread::spawn(move || {
                for args in receiver {
                    let result = hapticpad(&args);
                    // After a failed change, show what the pad really uses.
                    let status = match &result {
                        Err(_) if args != "status" => hapticpad("status").unwrap_or_default(),
                        _ => result.clone().unwrap_or_default(),
                    };
                    let error = result.err().unwrap_or_default();
                    if window.queue(move |t| t.finished(&status, &error)).is_err() {
                        break;
                    }
                }
            });
            self.as_mut().rust_mut().commands = Some(sender);
        }
        self.as_mut().rust_mut().waiting += 1;
        if let Some(commands) = &self.commands {
            let _ = commands.send(args.to_string());
        }
    }

    fn finished(mut self: Pin<&mut Self>, status: &str, error: &str) {
        let mut this = self.as_mut().rust_mut();
        this.waiting -= 1;
        // An old result must not undo what the user picked in the meantime.
        if this.waiting > 0 && error.is_empty() {
            return;
        }
        for (key, value) in status.lines().filter_map(|line| line.split_once('=')) {
            let value = QString::from(value);
            match key {
                "model" => this.model = value,
                "vibration" => this.vibration = value,
                "level" => this.level = value,
                "force" => this.force = value,
                "buttons" => this.buttons = value,
                "button-force" => this.button_force = value,
                _ => {}
            }
        }
        this.error = QString::from(error);
        self.changed();
    }
}

fn hapticpad(args: &str) -> Result<String, String> {
    let output = Command::new("hapticpad")
        .args(args.split_whitespace())
        .output()
        .map_err(|e| format!("Cannot run hapticpad: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().into())
    }
}

fn main() {
    // KDE's widget style needs a QApplication, a QGuiApplication is not enough.
    let mut app = QApplication::new();
    QGuiApplication::set_desktop_file_name(&QString::from("hapticpad"));
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        engine
            .as_mut()
            .on_object_creation_failed(|_, _| std::process::exit(1))
            .release();
        engine.load(&QUrl::from("qrc:/qt/qml/hapticpad/src/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        std::process::exit(app.exec());
    }
}
