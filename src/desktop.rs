//! The desktop window: one WebView on the page that `server start-server` also serves.

use t3deck::app::{self, Options};
use tauri::{WebviewUrl, WebviewWindowBuilder};

pub fn run(options: Options) -> Result<(), Box<dyn std::error::Error>> {
    // The runtime lives until the window closes and keeps the server running.
    let runtime = tokio::runtime::Runtime::new()?;
    let running = runtime.block_on(app::start(options))?;
    let url = running.deck_url.parse()?;
    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("t3deck")
                .inner_size(1440.0, 900.0)
                // The handler of Tauri takes the drag events that the page needs to move its rows.
                .disable_drag_drop_handler()
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
