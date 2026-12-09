use std::path::PathBuf;
use std::process::Command;

use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() {
    let app_dir =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory"));
    embed_logo_key(&app_dir);
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os == "linux" {
        // The desktop contacts (libebook from Evolution Data Server, crates/avatars) use the
        // system SQLite. Keep our bundled copy local so their database handles stay with the
        // library that opened them (tests/sqlite_linkage.rs checks it).
        let script = app_dir.join("private-sqlite.map");
        println!("cargo:rerun-if-changed={}", script.display());
        println!(
            "cargo:rustc-link-arg=-Wl,--version-script={}",
            script.display()
        );
    }

    let qt = QtHeaders::query();
    // X11-only Qt installations need no Wayland development module.
    let wayland = qt
        .private("QtWaylandClient")
        .join("QtWaylandClient/private/qwaylandwindow_p.h")
        .is_file();

    // SAFETY: the C++ build uses the private headers from this same Qt version.
    unsafe {
        let builder = CxxQtBuilder::new_qml_module(
            QmlModule::new("Hyperbox")
                .qml_files([
                    "qml/Main.qml",
                    "qml/AgentAccessTable.qml",
                    "qml/AgentBulkNote.qml",
                    "qml/AgentCommandPage.qml",
                    "qml/AgentConnectPage.qml",
                    "qml/AgentPage.qml",
                    "qml/AgentSettings.qml",
                    "qml/AgentTile.qml",
                    "qml/AgentWords.qml",
                    "qml/AiPage.qml",
                    "qml/MacMenuBar.qml",
                    "qml/AppShell.qml",
                    "qml/AddedCalendars.qml",
                    "qml/WorkspaceDockMotion.qml",
                    "qml/WorkspaceTransition.qml",
                    "qml/CalendarCommands.qml",
                    "qml/CalendarWorkspaceDraft.qml",
                    "qml/CalendarWeekPage.qml",
                    "qml/CalendarWeekSidebar.qml",
                    "qml/CalendarPalette.qml",
                    "qml/CalendarColorMenu.qml",
                    "qml/CalendarEventBlock.qml",
                    "qml/EventDetailsCard.qml",
                    "qml/CalendarPopover.qml",
                    "qml/CalendarQuickCard.qml",
                    "qml/CalendarFormRow.qml",
                    "qml/CalendarGuestInput.qml",
                    "qml/CalendarMeetButton.qml",
                    "qml/CalendarTitleInput.qml",
                    "qml/CalendarQuickCreate.qml",
                    "qml/CalendarRecurrence.qml",
                    "qml/CalendarMonth.qml",
                    "qml/CalendarEventEditor.qml",
                    "qml/CalendarEventAction.qml",
                    "qml/CalendarEventMenu.qml",
                    "qml/MailNavigation.qml",
                    "qml/MailSwipe.qml",
                    "qml/NavRouter.qml",
                    "qml/MailStatus.qml",
                    "qml/MailSearch.qml",
                    "qml/SearchAssistant.qml",
                    "qml/MailSidebarState.qml",
                    "qml/UpdateFlow.qml",
                    "qml/UpdateStatus.qml",
                    "qml/UsageSettings.qml",
                    "qml/ReaderActions.qml",
                    "qml/ReaderState.qml",
                    "qml/MailCommands.qml",
                    "qml/CommandCenter.qml",
                    "qml/CommandSource.qml",
                    "qml/GlobalCommands.qml",
                    "qml/ThemeState.qml",
                    "qml/TextEditorFlow.qml",
                    "qml/TextEditorSettings.qml",
                    "qml/ThemeSection.qml",
                    "qml/ThemeEditor.qml",
                    "qml/ThemeImport.qml",
                    "qml/ComposeFlow.qml",
                    "qml/ComposeWindow.qml",
                    "qml/DraftAttachmentPreview.qml",
                    "qml/DraftListModel.qml",
                    "qml/KeyedListModel.qml",
                    "qml/OutboxListModel.qml",
                    "qml/OutboxReader.qml",
                    "qml/AddAccount.qml",
                    "qml/ImportList.qml",
                    "qml/HtmlBody.qml",
                    "qml/MailPage.qml",
                    "qml/MessageAttachments.qml",
                    "qml/MessageBodies.qml",
                    "qml/MessageStack.qml",
                    "qml/InvitationCard.qml",
                    "qml/InvitationView.qml",
                    "qml/InvitationAgenda.qml",
                    "qml/ReaderLoadStatus.qml",
                    "qml/SettingsView.qml",
                    "qml/SettingsPages.qml",
                    "qml/SettingsSections.qml",
                    "qml/SnippetSettings.qml",
                    "qml/AccountPage.qml",
                    "qml/AccountSending.qml",
                    "qml/ListViewOptions.qml",
                    "qml/BookingCall.qml",
                    "qml/BookingTextArea.qml",
                    "qml/BookingPageCard.qml",
                    "qml/BookingSettingsPage.qml",
                    "qml/BookingSubPage.qml",
                    "qml/BookingGrid.qml",
                    "qml/BookingOff.qml",
                    "qml/BookingSetup.qml",
                    "qml/BookingCalendarsStep.qml",
                    "qml/BookingFreeTimes.qml",
                    "qml/BookingHoursStep.qml",
                    "qml/BookingWeek.qml",
                    "qml/BookingDone.qml",
                    "qml/BookingHub.qml",
                    "qml/BookingEditor.qml",
                    "qml/BookingPhonePreview.qml",
                    "qml/BookingPanel.qml",
                    "qml/BookingList.qml",
                    "qml/BookingDetail.qml",
                    "qml/BookingActionPanel.qml",
                    "qml/BookingCardSection.qml",
                    "qml/BookingShareTimes.qml",
                    "qml/BookingComposeMenu.qml",
                    "qml/SpellingMenu.qml",
                    "qml/SignatureWindow.qml",
                    "qml/SignaturePaper.qml",
                    "qml/SignatureInspector.qml",
                    "qml/SignatureColor.qml",
                    "qml/SignatureAiRow.qml",
                    "qml/SignatureAiBar.qml",
                    "qml/SignatureCode.qml",
                    "qml/SignatureSwap.qml",
                    "qml/SignaturePreview.qml",
                    "qml/ComposeSignature.qml",
                ])
                // One copy of the booking state for every screen (made on first use).
                .qml_file(QmlFile::from("qml/BookingKit.qml").singleton(true)),
        );
        let builder = if wayland {
            builder.qt_module("WaylandClient")
        } else {
            builder
        };
        // The Dock badge and the menu bar item: Objective-C++, macOS only.
        let builder = if target_os == "macos" {
            builder
                .file("src/macos_ffi.rs")
                .cpp_file("cpp/dock.mm")
                .cpp_file("cpp/menubar.mm")
        } else {
            builder
        };
        builder
            .qt_module("Quick")
            .qt_module("Pdf")
            .files([
                "src/account_setup.rs",
                "src/agent_settings.rs",
                "src/analytics.rs",
                "src/ai_backends.rs",
                "src/booking.rs",
                "src/app_info.rs",
                "src/updates.rs",
                "src/instance.rs",
                "src/attachment_files.rs",
                "src/clock.rs",
                "src/fold_rule.rs",
                "src/calendar_week.rs",
                "src/sender_photo.rs",
                "src/signature_editor.rs",
                "src/signature_view.rs",
                "src/composer.rs",
                "src/mail_service.rs",
                "src/invitation_card.rs",
                "src/mailboxes.rs",
                "src/migrate.rs",
                "src/system_setup.rs",
                "src/page_heights.rs",
                "src/platform_qml.rs",
                "src/desktop_theme.rs",
                "src/text_editor.rs",
                "src/themes.rs",
                "src/spelling.rs",
                "src/startup.rs",
                "src/notifications.rs",
                "src/thread_list_model.rs",
                "src/thread_reader.rs",
                "src/tray.rs",
                "src/wheel.rs",
                "src/qml_dev.rs",
            ])
            .cpp_file("cpp/instance.cpp")
            .cpp_file("cpp/quit.cpp")
            .cpp_file("cpp/diagnostics.cpp")
            .cpp_file("cpp/memory.cpp")
            .cpp_file("cpp/wheel.cpp")
            .cpp_file("cpp/qml_dev.cpp")
            .cpp_file("cpp/clipboard_file.cpp")
            .cpp_file("cpp/attachment_cache.cpp")
            .cc_builder(|cc| {
                // Avoid a temporary assembly file for each generated QML source.
                cc.flag_if_supported("-pipe");
                cc.include("cpp");
                // The Objective-C++ files (dock.mm, menubar.mm) keep their AppKit objects under ARC:
                // without it, an object a getter returns (the menu bar's status item) is freed when
                // the autorelease pool drains, and the next message to it crashes the app.
                if target_os == "macos" {
                    cc.flag("-fobjc-arc");
                }
                // QPA delivers platform wheel events and activates the existing Wayland surface.
                if wayland {
                    cc.define("HYPERBOX_QT_WAYLAND", None);
                }
                for module in ["QtCore", "QtGui", "QtWaylandClient", "QtWaylandGlobal"] {
                    let private = qt.private(module);
                    cc.include(private.join(module));
                    cc.include(private);
                }
            })
            .build();
    }
}

/// Where the Qt of this build keeps its headers (QMAKE, else qmake6, else qmake).
struct QtHeaders {
    headers: PathBuf,
    libs: PathBuf,
    version: String,
}

impl QtHeaders {
    fn query() -> Self {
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

/// Only the publishable CDN key is distributed in the desktop executable.
fn embed_logo_key(app_dir: &std::path::Path) {
    const NAME: &str = "HYPERBOX_LOGO_DEV_TOKEN";
    let file = app_dir.join("../../.env");
    // Cargo counts a missing watched file as changed, which reran this script and rebuilt the app
    // on every build in a checkout without `.env`. After you add `.env`, touch this file once.
    if file.exists() {
        println!("cargo:rerun-if-changed={}", file.display());
    }
    println!("cargo:rerun-if-env-changed={NAME}");
    let value = std::env::var(NAME)
        .ok()
        .or_else(|| {
            if !file.exists() {
                return None;
            }
            // Dotenv errors may include the source line. Never print values from this file.
            dotenvy::from_path_iter(&file)
                .unwrap_or_else(|_| panic!("cannot read project .env"))
                .map(|entry| entry.unwrap_or_else(|_| panic!("invalid entry in project .env")))
                .find(|(key, _)| key == NAME)
                .map(|(_, value)| value)
        })
        .unwrap_or_default();
    let value = value.trim();
    if !value.is_empty() {
        assert!(
            value.strip_prefix("pk_").is_some_and(|s| !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))),
            "HYPERBOX_LOGO_DEV_TOKEN requires a publishable pk_ key"
        );
    }
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo output directory"));
    std::fs::write(output.join("logo-key"), value).expect("write the publishable logo key");
}
