//! User-initiated navigation for already validated links.
use eframe::egui::{OpenUrl, Ui};
use url::Url;

pub(super) fn open_link_button(ui: &mut Ui, link: Option<&Url>, label: &str, tooltip: &str) {
    if let Some(link) = link
        && ui.button(label).on_hover_text(tooltip).clicked()
    {
        ui.ctx().open_url(OpenUrl::new_tab(link.as_str()));
    }
}
