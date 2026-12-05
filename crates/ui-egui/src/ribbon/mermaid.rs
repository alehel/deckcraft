use super::{Icon, SlideApp, Ui, big_button, group, json, run};

/// The Mermaid tab, shown while a Mermaid diagram is selected: edit its text, or let go of it.
pub(super) fn mermaid_tab(app: &mut SlideApp, ui: &mut Ui) {
    let gid = app.session.active().and_then(deckcraft_engine::cmd::mermaid::selected).map(|(id, _)| id.0);
    group(ui, |ui| {
        if big_button(ui, Icon::Flowchart, "Edit\nText", gid.is_some()).on_hover_text("Edit the diagram's Mermaid text").clicked() {
            run(app, "view.pane", json!({"pane": "mermaid", "toggle": true}));
        }
        if big_button(ui, Icon::Shapes, "Convert\nto Shapes", gid.is_some())
            .on_hover_text("Keep the shapes and drop the Mermaid text, to edit them by hand")
            .clicked()
        {
            run(app, "mermaid.toShapes", json!({"id": gid}));
        }
    });
}
