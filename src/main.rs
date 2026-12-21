use infotransfer::ui::ChatApp;

fn main() -> eframe::Result<()> {
    eframe::run_native(
        "InfoTransfer",
        eframe::NativeOptions::default(),
        Box::new(|_creation_context| Ok(Box::new(ChatApp::new()))),
    )
}
