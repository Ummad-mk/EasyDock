//! Settings' card for the right island's own buttons (safe removal, Windows Security, network, volume): one row for each, in the order
//! the island draws them, with two arrows that move the row one place and a switch that shows or hides the button. A row can also be
//! dragged onto another row and takes its place (the same kind of drag as a pinned folder of the sidebar). The rules are
//! `rf_win::dock::status_order` (tested there); this file only draws them and writes the two lists (`dock_status_order`,
//! `dock_status_hidden`). The running dock reads them when it is told that the file changed (`control::Keys::status`).
//!
//! WHY A CARD OF ITS OWN and not entries of the Dock page (`dock_page::entries`): an entry is one control on one field, and this is a
//! list. The page puts it at the end of the right island's section.

use rf_win::dock::status_order::Status;

use crate::t;

/// The button's name in the list.
pub fn name(which: Status) -> &'static str {
    match which {
        Status::Eject => t!("Güvenli kaldırma"),
        Status::Security => t!("Windows Güvenliği"),
        // (the IME's mode has no row of its own: it goes with the input language)
        Status::Language | Status::ImeMode => t!("Giriş dili"),
        Status::Network => t!("Ağ"),
        Status::Volume => t!("Ses"),
        Status::Battery => t!("Pil"),
    }
}

/// The picture beside the name: the button's own symbol (the network's and the volume's are their usual ones; the island's follow the
/// system's state).
#[cfg(test)]
pub fn icon(which: Status) -> gpui_kit::assets::IconName {
    use gpui_kit::assets::IconName as L;
    match which {
        Status::Eject => L::Eject,
        Status::Security => L::ShieldCheck,
        Status::Language | Status::ImeMode => L::Languages,
        Status::Network => L::Wifi,
        Status::Volume => L::Volume2,
        Status::Battery => L::BatteryFull,
    }
}

#[cfg(test)]
mod tests {
    // (not `super::*`: the glob of the UI kit above carries its own `test` attribute)
    use gpui_kit::assets::IconName as L;
    use rf_win::dock::status_order::Status;

    use super::{icon, name};

    /// Every button has a name and a picture of its own (two rows that read the same could not be told apart).
    #[test]
    fn every_button_has_its_own_name_and_picture() {
        crate::while_turkish(|| {
            let names: std::collections::HashSet<&str> = Status::ALL.iter().map(|s| name(*s)).collect();
            assert_eq!(names.len(), Status::ALL.len());
            assert!(names.iter().all(|n| !n.trim().is_empty()));
        });
        let icons: Vec<L> = Status::ALL.iter().map(|s| icon(*s)).collect();
        for (i, a) in icons.iter().enumerate() {
            assert!(icons[i + 1..].iter().all(|b| std::mem::discriminant(a) != std::mem::discriminant(b)));
        }
    }
}
