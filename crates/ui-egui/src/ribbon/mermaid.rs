use super::{Icon, SlideApp, json};
use craft::menu::ribbon::{RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button};
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::runtime::commands::CommandRef;

/// The Mermaid tab, shown while a Mermaid diagram is selected: edit its text, or let go of it.
pub(crate) fn mermaid_tab(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    let gid = app.session.active().and_then(deckcraft_engine::cmd::mermaid::selected).map(|(id, _)| id.0);
    row.group(RibbonGroup::new("mermaid.diagram", "Diagram", Icon::Flowchart.id().into()), |ui| {
        Button::command(CommandRef::with_params("view.pane", json!({"pane": "mermaid", "toggle": true})))
            .icon(Icon::Flowchart.id())
            .label(tl!("Edit Text"))
            .arrangement(Arrangement::Stacked)
            .tooltip(tl!("Edit the diagram's Mermaid text"))
            .show(ui);
        Button::command(CommandRef::with_params("mermaid.toShapes", json!({"id": gid})))
            .icon(Icon::Shapes.id())
            .label(tl!("Convert to Shapes"))
            .arrangement(Arrangement::Stacked)
            .tooltip(tl!("Keep the shapes and drop the Mermaid text, to edit them by hand"))
            .show(ui);
    });
}
