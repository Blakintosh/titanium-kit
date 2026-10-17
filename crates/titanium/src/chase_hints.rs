//! What Titanium tells Chase about its controls, for state GPUI's accessibility data has no place for (a disabled
//! button, a menu item's check mark). With the `test-support` feature these write to `chase::hints`, which the probe
//! folds into the semantic tree; without it they compile to nothing.

use gpui_kit::ElementId;

/// The element with this id is (not) disabled / checked. `None` leaves that state alone.
#[cfg(feature = "test-support")]
pub(crate) fn element(id: &ElementId, checked: Option<bool>, disabled: Option<bool>) {
    chase::hints::set_by_id(&id.to_string(), chase::hints::Hint { checked, disabled });
}

#[cfg(not(feature = "test-support"))]
#[inline(always)]
pub(crate) fn element(_: &ElementId, _: Option<bool>, _: Option<bool>) {}

/// The menu item with this label (as its accessible name reads) is (not) checked and disabled.
#[cfg(feature = "test-support")]
pub(crate) fn menu_item(label: &str, checked: bool, disabled: bool) {
    chase::hints::set_by_label(label, chase::hints::Hint { checked: Some(checked), disabled: Some(disabled) });
}

#[cfg(not(feature = "test-support"))]
#[inline(always)]
pub(crate) fn menu_item(_: &str, _: bool, _: bool) {}
