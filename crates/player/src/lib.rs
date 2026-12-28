//! The web view that Twitch's own player runs in, for any window to show.
//!
//! Twitch's pages keep their cookies in a profile that belongs to the player
//! only. The user signs in on Twitch's page; nothing here reads the password or
//! the sign-in itself, only whether there is one.

#[cfg(windows)]
pub mod inside;
#[cfg(windows)]
pub mod shortcuts;

use player_link::session::{Browser, Page};
use std::{path::Path, rc::Rc};
use wry::{
    BackgroundThrottlingPolicy, NewWindowResponse, PageLoadEvent, PermissionResponse, WebView,
    WebViewBuilder,
};

/// Answers only yes or no; the cookie's value never leaves the page.
const IS_SIGNED_IN: &str = "/(^|\\.)twitch\\.tv$/.test(location.hostname) \
    ? /(^|; )auth-token=./.test(document.cookie) : null";

/// Where the web view's messages go. It can be called at any moment, also while
/// the web view is being used, so it must only pass them on.
pub trait Tell: Fn(Page) + Clone + Send + 'static {}
impl<T: Fn(Page) + Clone + Send + 'static> Tell for T {}

pub struct WebPage<T> {
    view: Rc<WebView>,
    tell: T,
}

impl<T: Tell> WebPage<T> {
    pub fn new(view: Rc<WebView>, tell: T) -> Self {
        Self { view, tell }
    }

    /// A web view that is in no window yet, and its `NSView`. It stays usable for
    /// as long as this page exists.
    #[cfg(target_os = "macos")]
    pub fn detached(
        window: &impl wry::raw_window_handle::HasWindowHandle,
        path: &Path,
        tell: T,
    ) -> wry::Result<(Self, std::ptr::NonNull<std::ffi::c_void>)> {
        use objc2::rc::Retained;
        use wry::WebViewExtMacOS;
        let view = configure(WebViewBuilder::new(), path, tell.clone()).build_as_child(window)?;
        let native = view.webview();
        native.removeFromSuperview();
        let pointer = Retained::as_ptr(&native).cast_mut().cast();
        let pointer = std::ptr::NonNull::new(pointer).expect("references are never null");
        Ok((Self::new(Rc::new(view), tell), pointer))
    }
}

impl<T: Tell> Browser for WebPage<T> {
    fn load(&self, url: &str) {
        self.view.load_url(url).ok();
    }

    fn reload(&self) {
        self.view.reload().ok();
    }

    fn ask_signed_in(&self) {
        let tell = self.tell.clone();
        let answer = move |answer: String| {
            if let Ok(yes) = answer.parse() {
                tell(Page::SignedIn(yes));
            }
        };
        self.view.evaluate_script_with_callback(IS_SIGNED_IN, answer).ok();
    }

    fn forget(&self) {
        self.view.clear_all_browsing_data().ok();
    }

    /// wry would wait for the answer here, and run other events meanwhile.
    #[cfg(target_os = "macos")]
    fn ask_empty(&self) {
        use objc2_foundation::{NSArray, NSHTTPCookie};
        use wry::WebViewExtMacOS;
        let tell = self.tell.clone();
        let answer =
            block2::RcBlock::new(move |cookies: std::ptr::NonNull<NSArray<NSHTTPCookie>>| {
                // SAFETY: WebKit passes a live array.
                tell(Page::Empty(unsafe { cookies.as_ref() }.is_empty()));
            });
        // SAFETY: Web pages only exist on the main thread, and the block fits the method.
        unsafe {
            let store = self.view.webview().configuration().websiteDataStore();
            store.httpCookieStore().getAllCookies(&answer);
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn ask_empty(&self) {
        (self.tell)(Page::Empty(self.view.cookies().is_ok_and(|c| c.is_empty())));
    }
}

/// `path` is the player's settings file; the profile goes with it.
pub fn configure<'a>(
    builder: WebViewBuilder<'a>,
    path: &Path,
    tell: impl Tell,
) -> WebViewBuilder<'a> {
    let (loads, popups) = (tell.clone(), tell.clone());
    let builder = builder
        .with_url("about:blank")
        .with_background_color((0, 0, 0, 255))
        .with_autoplay(true)
        .with_clipboard(true)
        // Sound keeps playing while the window is behind something else.
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        // Called for frames inside the page too, so it only keeps out other
        // programs' addresses. `Flow::moved_to` decides about the page itself.
        .with_navigation_handler(|url| {
            ["https://", "http://", "about:", "blob:", "data:"].iter().any(|s| url.starts_with(s))
        })
        .with_on_page_load_handler(move |event, url| {
            loads(match event {
                PageLoadEvent::Started => Page::Loading(url),
                PageLoadEvent::Finished => Page::Loaded,
            });
        })
        .with_new_window_req_handler(move |url, _| {
            popups(Page::Popup(url));
            NewWindowResponse::Deny
        })
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_download_started_handler(|_, _| false);
    #[cfg(target_os = "macos")]
    let builder = {
        use wry::WebViewBuilderExtDarwin;
        builder
            .with_data_store_identifier(profile_id(path))
            .with_on_web_content_process_terminate_handler(move || tell(Page::Crashed))
    };
    #[cfg(not(target_os = "macos"))]
    let _ = path;
    builder
}

/// macOS keeps web profiles by number instead of by folder. Tying the number
/// to the folder gives a test run its own profile.
#[cfg(target_os = "macos")]
fn profile_id(path: &Path) -> [u8; 16] {
    let mut hash = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128;
    for byte in path.as_os_str().as_encoded_bytes() {
        hash = (hash ^ u128::from(*byte)).wrapping_mul(0x0100_0000_0000_0000_0000_013b);
    }
    hash.to_be_bytes()
}
