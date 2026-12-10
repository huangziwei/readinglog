//! `picker`: the macOS open panel, taking only the kinds of file a pick asks for and stating what
//! it is for, answered once the panel closes.

use std::cell::Cell;
use std::path::PathBuf;

use block2::RcBlock;
use futures::channel::oneshot;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, class, msg_send};
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{NSArray, NSString};
use objc2_uniform_type_identifiers::UTType;

/// `Pick`: what a panel offers: files or folders, the extensions a file may carry (any where
/// empty), and the line it states over its list.
pub struct Pick<'a> {
    pub folders: bool,
    pub kinds: &'a [&'a str],
    pub message: Option<String>,
}

/// `pick`: the panel `how` asks for, open beside the window; its answer the path picked, `None`
/// where it is cancelled.
pub fn pick(how: Pick) -> oneshot::Receiver<Option<PathBuf>> {
    let (done, answer) = oneshot::channel();
    if MainThreadMarker::new().is_none() {
        let _ = done.send(None);
        return answer;
    }
    // `openPanel` answers nil at times despite its annotation, as `gpui_platform` finds.
    let panel: Option<Retained<NSOpenPanel>> = unsafe { msg_send![class!(NSOpenPanel), openPanel] };
    let Some(panel) = panel else {
        let _ = done.send(None);
        return answer;
    };
    panel.setCanChooseFiles(!how.folders);
    panel.setCanChooseDirectories(how.folders);
    panel.setAllowsMultipleSelection(false);
    panel.setCanCreateDirectories(true);
    if let Some(message) = how.message.as_deref() {
        panel.setMessage(Some(&NSString::from_str(message)));
    }
    if !how.kinds.is_empty() {
        let types: Vec<Retained<UTType>> = how
            .kinds
            .iter()
            .filter_map(|ext| UTType::typeWithFilenameExtension(&NSString::from_str(ext)))
            .collect();
        panel.setAllowedContentTypes(&NSArray::from_retained_slice(&types));
    }
    let done = Cell::new(Some(done));
    let handler = RcBlock::new({
        let panel = panel.clone();
        move |response: NSModalResponse| {
            let Some(done) = done.take() else {
                return;
            };
            let picked = (response == NSModalResponseOK)
                .then(|| {
                    panel
                        .URLs()
                        .iter()
                        .filter(|url| url.isFileURL())
                        .find_map(|url| url.to_file_path())
                })
                .flatten();
            let _ = done.send(picked);
        }
    });
    panel.beginWithCompletionHandler(&handler);
    answer
}
