use crate::{StartupIntent, activate_desktop, research};
use gtk::gio::{self, prelude::*};
use gtk::glib;
use std::cell::OnceCell;
use std::rc::Rc;
use tauri::AppHandle;

pub(super) struct Activation {
    // Keep the session bus registration alive while Tauri runs its GTK main loop.
    _session: gio::Application,
    app: Rc<OnceCell<AppHandle>>,
}

impl Activation {
    pub(super) fn register(argument: Option<&str>, startup: StartupIntent) -> Self {
        // GTK uses the program name as the Wayland app ID. Match Prometheia.desktop.
        glib::set_prgname(Some("Prometheia"));
        let session = gio::Application::new(
            Some("com.mattiko.prometheia.Desktop"),
            gio::ApplicationFlags::HANDLES_COMMAND_LINE,
        );
        let app = Rc::new(OnceCell::new());
        let target = Rc::clone(&app);
        session.connect_command_line(move |_, command| {
            let arguments = command.arguments();
            let intent = arguments
                .get(1)
                .and_then(|arg| arg.to_str())
                .and_then(research::startup_intent);
            if let Some(app) = target.get() {
                activate_desktop(app, intent);
            } else if let Some(intent) = intent {
                startup.push(intent);
            }
            glib::ExitCode::SUCCESS
        });
        // A missing session bus still permits an ordinary desktop launch.
        if session.register(gio::Cancellable::NONE).is_ok() && session.is_remote() {
            let link = argument
                .filter(|value| research::startup_intent(value).is_some())
                .unwrap_or_default();
            let status = session.run_with_args(&["prometheia", link]);
            std::process::exit(i32::from(status));
        }
        Self {
            _session: session,
            app,
        }
    }

    pub(super) fn attach(&self, app: &AppHandle) {
        let _ = self.app.set(app.clone());
    }
}
