//! `menu`: the menu bar: the app's menu (About, Services, Hide, Hide Others, Quit), File, Edit,
//! View, Window and Help, and the keys their items answer to.

use gpui::{App, KeyBinding, Menu, MenuItem, SystemMenuType, Window, actions};

use crate::widget::field;

actions!(
    readinglog,
    [
        Quit,
        About,
        Hide,
        HideOthers,
        CloseWindow,
        Minimize,
        Zoom,
        FullScreen
    ]
);

/// `NAME`: the app's name, as its menus and its About panel state it.
const NAME: &str = "Reading Log";

/// `set` sets the menu bar, each item's action and the keys they answer to.
pub fn set(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &About, _| about());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &CloseWindow, cx| in_front(cx, Window::remove_window));
    cx.on_action(|_: &Minimize, cx| in_front(cx, |window| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| in_front(cx, |window| window.zoom_window()));
    cx.on_action(|_: &FullScreen, cx| in_front(cx, |window| window.toggle_fullscreen()));
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("ctrl-cmd-f", FullScreen, None),
    ]);
    let menu = |name: &str, items: Vec<MenuItem>| Menu {
        name: name.to_string().into(),
        items,
        disabled: false,
    };
    cx.set_menus(vec![
        menu(
            NAME,
            vec![
                MenuItem::action(format!("About {NAME}"), About),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action(format!("Hide {NAME}"), Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::separator(),
                MenuItem::action(format!("Quit {NAME}"), Quit),
            ],
        ),
        menu("File", vec![MenuItem::action("Close Window", CloseWindow)]),
        field::edit_menu(),
        menu(
            "View",
            vec![MenuItem::action("Toggle Full Screen", FullScreen)],
        ),
        menu(
            "Window",
            vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
                MenuItem::separator(),
                MenuItem::action("Close Window", CloseWindow),
            ],
        ),
        menu("Help", Vec::new()),
    ]);
}

/// `in_front` runs `act` on the window in front, where one is.
fn in_front(cx: &mut App, act: impl FnOnce(&mut Window)) {
    if let Some(window) = cx.active_window() {
        let _ = window.update(cx, |_, window, _| act(window));
    }
}

/// `about` shows the system's About panel, stating the app's name and version, its icon the
/// bundle's.
#[cfg(target_os = "macos")]
fn about() {
    use objc2::MainThreadMarker;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{
        NSAboutPanelOptionApplicationName, NSAboutPanelOptionApplicationVersion, NSApplication,
    };
    use objc2_foundation::{NSDictionary, NSString};

    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let said = |text: &str| -> Retained<AnyObject> {
        Retained::into_super(Retained::into_super(NSString::from_str(text)))
    };
    let keys = unsafe {
        [
            NSAboutPanelOptionApplicationName,
            NSAboutPanelOptionApplicationVersion,
        ]
    };
    let options =
        NSDictionary::from_retained_objects(&keys, &[said(NAME), said(env!("CARGO_PKG_VERSION"))]);
    unsafe {
        NSApplication::sharedApplication(main).orderFrontStandardAboutPanelWithOptions(&options)
    };
}

/// `about` shows nothing off macOS.
#[cfg(not(target_os = "macos"))]
fn about() {}
