//! All native menu entries dispatch through the same command handler as the palette.
use crate::commands::TOOLS;
use crossbeam_channel::{Receiver, Sender, bounded};
use egui::Context;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod desktop;
#[cfg(target_os = "linux")]
mod linux;

pub const GROUPS: &[(&str, &[&str])] = &[
    (
        "File",
        &[
            "New",
            "Open path",
            "Open folder",
            "Save",
            "Save as",
            "Close",
            "New window",
            "Restore",
            "Workspace trust",
            "Updates",
        ],
    ),
    (
        "Edit",
        &[
            "Find",
            "Search",
            "Go to line",
            "Duplicate lines",
            "Delete lines",
            "Select regex",
            "Split selections",
            "Filter selections",
            "Exclude selections",
            "Expand syntax selection",
            "Insert snippet",
            "Pipe",
            "Bookmark",
            "Next bookmark",
            "Undo selection",
            "Resolve conflicts",
        ],
    ),
    (
        "View",
        &[
            "Quick open",
            "Toggle sidebar",
            "Split",
            "Split right",
            "Split down",
            "Next pane",
            "Previous pane",
            "Close pane",
            "Focus mode",
            "Wrap",
            "Relative numbers",
            "Minimap",
            "Zen",
            "Fullscreen",
            "Settings",
            "Help",
        ],
    ),
    ("Tools", TOOLS),
];

#[derive(Clone)]
struct Dispatch {
    queue: Sender<&'static str>,
    context: Context,
}

impl Dispatch {
    fn submit(&self, name: &str) {
        if let Some(&name) = GROUPS
            .iter()
            .flat_map(|(_, items)| items.iter())
            .find(|s| **s == name)
            && self.queue.try_send(name).is_ok()
        {
            self.context.request_repaint();
        }
    }
}

#[derive(Default)]
pub(crate) struct NativeMenu {
    events: Option<Receiver<&'static str>>,
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    bar: Option<desktop::Bar>,
    #[cfg(target_os = "linux")]
    connection: Option<zbus::blocking::Connection>,
}

impl NativeMenu {
    pub fn has_bar(&self) -> bool {
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        {
            self.bar.is_some()
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            false
        }
    }
}

impl crate::App {
    pub(crate) fn install_menu(&mut self, cc: &eframe::CreationContext<'_>) {
        let (queue, rx) = bounded(16);
        let dispatch = Dispatch {
            queue,
            context: cc.egui_ctx.clone(),
        };
        self.native_menu.events = Some(rx);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        match desktop::Bar::attach(cc, dispatch) {
            Ok(bar) => self.native_menu.bar = Some(bar),
            Err(e) => self.notice(format!("Using in-window menus · {e}")),
        }
        #[cfg(target_os = "linux")]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let xid = match cc.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Xlib(h)) => u32::try_from(h.window).ok(),
                Ok(RawWindowHandle::Xcb(h)) => Some(h.window.get()),
                _ => None,
            };
            if let Some(id) = xid
                && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
            {
                self.job(false, move || {
                    let conn = linux::register(id, dispatch).ok();
                    Box::new(move |app| app.native_menu.connection = conn)
                });
            }
        }
    }

    pub(crate) fn dispatch_menu(&mut self, ctx: &Context) {
        if let Some(cmd) = self
            .native_menu
            .events
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            if self.ready
                && self.modal.kind.is_empty()
                && !self.settings
                && !self.updates.open
                && !self.help
                && self.review.is_none()
            {
                self.command(cmd, ctx);
            }
            if self
                .native_menu
                .events
                .as_ref()
                .is_some_and(|rx| !rx.is_empty())
            {
                ctx.request_repaint();
            }
        }
    }
}

#[test]
fn only_catalogued_commands_can_be_queued() {
    let (queue, rx) = bounded(1);
    let dispatch = Dispatch {
        queue,
        context: Context::default(),
    };
    dispatch.submit("unregistered");
    assert!(rx.is_empty());
    for &(group, items) in GROUPS {
        assert!(!group.is_empty() && !items.is_empty());
        for &cmd in items {
            assert!(
                crate::commands::COMMANDS
                    .iter()
                    .any(|(name, _)| *name == cmd)
            );
            dispatch.submit(cmd);
            dispatch.submit("Close");
            assert_eq!(rx.try_recv().unwrap(), cmd);
            assert!(rx.is_empty());
        }
    }
}
