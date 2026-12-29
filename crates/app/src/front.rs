//! Brings a window forward on Wayland, where a program can't do that by itself: it
//! takes a token from what the user clicked. GPUI only uses the one that the app
//! was started with.

use crate::{hub::Hub, windows};
use gpui::{App, Window};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_surface::WlSurface},
};
use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1;

struct Nothing;

delegate_noop!(Nothing: ignore XdgActivationV1);

impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Opens the main window or brings it forward. The token may be empty.
pub fn open(token: &str, cx: &mut App) {
    windows::open_main(cx);
    let main = Hub::global(cx).read(cx).main_window;
    if let Some(main) = main.filter(|_| !token.is_empty()) {
        main.update(cx, |_, window, _| bring(window, token)).ok();
    }
}

/// Returns `None` if this isn't Wayland, or the desktop can't do it.
fn bring(window: &Window, token: &str) -> Option<()> {
    let display = HasDisplayHandle::display_handle(window).ok()?.as_raw();
    let surface = HasWindowHandle::window_handle(window).ok()?.as_raw();
    let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(surface)) =
        (display, surface)
    else {
        return None;
    };
    // SAFETY: Both belong to the window, which outlives this call. The connection
    // stays GPUI's, and this only adds a queue of its own to it.
    let (backend, id) = unsafe {
        let backend = Backend::from_foreign_display(display.display.as_ptr().cast());
        (backend, ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast()))
    };
    let connection = Connection::from_backend(backend);
    let surface = WlSurface::from_id(&connection, id.ok()?).ok()?;
    let (globals, queue) = registry_queue_init::<Nothing>(&connection).ok()?;
    let activation: XdgActivationV1 = globals.bind(&queue.handle(), 1..=1, ()).ok()?;
    activation.activate(token.to_owned(), &surface);
    activation.destroy();
    connection.flush().ok()
}
