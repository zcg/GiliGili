use nsh_core::{ApproxTextEngine, Core, EventKind, EventPayload, MountBatch, MountItem, ViewProps};

pub fn view_props<'a>(batch: &'a MountBatch, name: &str) -> Option<(u32, &'a ViewProps)> {
    batch.items.iter().find_map(|item| match item {
        MountItem::ViewProps { id, props }
            if props.accessibility.label.as_deref() == Some(name)
                || props.test_id.as_deref() == Some(name) =>
        {
            Some((*id, props.as_ref()))
        }
        _ => None,
    })
}

pub fn find<'a>(batch: &'a MountBatch, name: &str) -> Result<(u32, &'a ViewProps), &'static str> {
    view_props(batch, name).ok_or("missing control")
}

pub fn node(batch: &MountBatch, name: &str) -> Option<u32> {
    view_props(batch, name).map(|(id, _)| id)
}

pub fn press(
    core: &mut Core<ApproxTextEngine>,
    batch: &MountBatch,
    name: &str,
) -> Result<MountBatch, &'static str> {
    let (id, _) = find(batch, name)?;
    core.component_event(id, EventKind::Press, &EventPayload::None);
    core.commit().ok_or("missing update")
}

pub fn has_text(batch: &MountBatch, expected: &str) -> bool {
    batch
        .items
        .iter()
        .any(|item| matches!(item, MountItem::Text { text, .. } if text.text == expected))
}
