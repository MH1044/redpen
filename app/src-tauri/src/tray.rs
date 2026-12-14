//! The tray icon and its menu (docs/PRODUCT.md §5).
//!
//! While signed out (module 11: the gate has not passed, or after Sign out) the menu holds only
//! **Sign in with publik**, which shows the gate window again, and **Quit Redpen**. Once the gate
//! passes (and always in a build without an app token) it is the full menu: **Open Settings**;
//! the use line ("82% of your plan left · 40% prepaid left", from `GET /wallet`), a disabled
//! item shown only while there is one, never an amount of money; **Pause Redpen**, a check item
//! that lets go of every hotkey and greys the icon; **Quit**. Once the update check has found a
//! newer release (module 10), the full menu starts with "Redpen 0.5.0 is available", which opens
//! the release page.
//!
//! What the menus hold is decided by [`menu_items`] and [`signed_out_items`], and the grey icon by
//! [`greyed`], without Tauri, so tests check them; [`Tray`] builds the menus, swaps them, and keeps
//! the update item, the use item, the pause item and the icon up to date.

use std::sync::Mutex;

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, Runtime};

use crate::status::PublikStatus;

/// The item that opens the release page of a newer version; present only once one was found.
pub const UPDATE_ID: &str = crate::updates::UPDATE_ID;
/// The item that opens Settings.
pub const SETTINGS_ID: &str = "settings";
/// The disabled item with the use line.
pub const USE_ID: &str = "use";
/// The check item that pauses Redpen.
pub const PAUSE_ID: &str = "pause";
/// The menu item that quits the app.
pub const QUIT_ID: &str = "quit";
/// The signed-out menu's item that shows the gate window again (module 11).
pub const SIGN_IN_ID: &str = "sign_in";

/// One menu item. `checked` is `Some` for a check item (Pause Redpen, whose tick [`Tray`] sets
/// from the settings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    pub id: &'static str,
    pub label: String,
    pub enabled: bool,
    pub checked: Option<bool>,
}

impl TrayItem {
    fn plain(id: &'static str, label: &str) -> Self {
        Self {
            id,
            label: label.into(),
            enabled: true,
            checked: None,
        }
    }
}

/// The use line the tray shows for this status; `None` while publik API is not set up or
/// `GET /wallet` gave no share.
pub fn use_label(status: Option<&PublikStatus>) -> Option<String> {
    status.and_then(PublikStatus::use_line)
}

/// The menu while signed out: Sign in with publik, Quit Redpen.
pub fn signed_out_items() -> Vec<TrayItem> {
    vec![
        TrayItem::plain(SIGN_IN_ID, "Sign in with publik"),
        TrayItem::plain(QUIT_ID, "Quit Redpen"),
    ]
}

/// The full menu: Open Settings, the use line (disabled) when there is one, Pause Redpen (a
/// check item), Quit.
pub fn menu_items(use_line: Option<&str>) -> Vec<TrayItem> {
    menu_items_with(use_line, None)
}

/// The full menu once the update check has run: [`menu_items`], with `update` ("Redpen 0.5.0
/// is available") as the first item when a newer release was found.
pub fn menu_items_with(use_line: Option<&str>, update: Option<&str>) -> Vec<TrayItem> {
    let mut items = Vec::new();
    if let Some(label) = update {
        items.push(TrayItem::plain(UPDATE_ID, label));
    }
    items.push(TrayItem::plain(SETTINGS_ID, "Open Settings"));
    if let Some(label) = use_line {
        items.push(TrayItem {
            id: USE_ID,
            label: label.to_string(),
            enabled: false,
            checked: None,
        });
    }
    items.push(TrayItem {
        checked: Some(false),
        ..TrayItem::plain(PAUSE_ID, "Pause Redpen")
    });
    items.push(TrayItem::plain(QUIT_ID, "Quit"));
    items
}

/// The icon's pixels in grey, for Pause Redpen: each pixel's luminance (ITU-R BT.601 weights,
/// in whole numbers) lifted halfway towards white, so the paused icon reads as switched off;
/// alpha is kept. `rgba` is four bytes a pixel; a trailing partial pixel is left as it is.
pub fn greyed(rgba: &[u8]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for px in out.as_chunks_mut::<4>().0 {
        let luma =
            (299 * u32::from(px[0]) + 587 * u32::from(px[1]) + 114 * u32::from(px[2])) / 1000;
        let light = u8::try_from((luma + 255) / 2).unwrap_or(u8::MAX);
        px[0] = light;
        px[1] = light;
        px[2] = light;
    }
    out
}

/// What the tray menu does when an item is chosen.
pub type MenuHandler<R> = fn(&AppHandle<R>, &str);

/// The full menu, with the items that change.
struct FullMenu<R: Runtime> {
    menu: Menu<R>,
    update: Option<MenuItem<R>>,
    usage: Option<MenuItem<R>>,
    pause: CheckMenuItem<R>,
}

/// The tray icon, with what it needs to change later.
pub struct Tray<R: Runtime> {
    icon: TrayIcon<R>,
    normal: Image<'static>,
    /// The full menu, while signed in; `None` while the signed-out menu shows.
    full: Mutex<Option<FullMenu<R>>>,
    /// The update item's label, kept so a full menu built later has it too.
    update_label: Mutex<Option<String>>,
}

impl<R: Runtime> Tray<R> {
    /// Builds the tray icon. With `signed_in` `Some((use_line, paused))` it has the full menu
    /// ([`menu_items`]), Pause Redpen ticked and the icon grey when `paused`; with `None` the
    /// signed-out menu ([`signed_out_items`]). `on_item` runs with the id of the item chosen.
    pub fn build(
        app: &AppHandle<R>,
        signed_in: Option<(Option<String>, bool)>,
        on_item: MenuHandler<R>,
    ) -> tauri::Result<Self> {
        let normal = app
            .default_window_icon()
            .cloned()
            .expect("the app icon is embedded at build time")
            .to_owned();
        let paused = signed_in.as_ref().is_some_and(|(_, p)| *p);
        let (menu, full) = match signed_in {
            Some((use_line, paused)) => {
                let full = full_menu(app, use_line.as_deref(), None, paused)?;
                (full.menu.clone(), Some(full))
            }
            None => (signed_out_menu(app)?, None),
        };
        let icon = TrayIconBuilder::with_id("redpen")
            .icon(if paused {
                grey_image(&normal)
            } else {
                normal.clone()
            })
            .tooltip(tooltip(paused))
            .menu(&menu)
            .show_menu_on_left_click(true)
            .on_menu_event(move |app, event| on_item(app, event.id().as_ref()))
            .build(app)?;
        Ok(Self {
            icon,
            normal,
            full: Mutex::new(full),
            update_label: Mutex::new(None),
        })
    }

    /// The signed-out menu, and the normal icon (module 11, Scope 4).
    pub fn show_signed_out(&self, app: &AppHandle<R>) {
        let result = signed_out_menu(app).and_then(|menu| self.icon.set_menu(Some(menu)));
        *self.full.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.show_icon(false);
        if result.is_err() {
            tracing::warn!("the tray could not show the signed-out menu");
        }
    }

    /// The full menu with `use_line`, Pause Redpen ticked when `paused`.
    pub fn show_signed_in(&self, app: &AppHandle<R>, use_line: Option<String>, paused: bool) {
        let update = self
            .update_label
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let result =
            full_menu(app, use_line.as_deref(), update.as_deref(), paused).and_then(|full| {
                self.icon.set_menu(Some(full.menu.clone()))?;
                *self.full.lock().unwrap_or_else(|e| e.into_inner()) = Some(full);
                Ok(())
            });
        self.show_icon(paused);
        if result.is_err() {
            tracing::warn!("the tray could not show its menu");
        }
    }

    /// Shows `label` ("Redpen 0.5.0 is available") as the first item of the full menu, adding it
    /// if it is not there yet; kept for a full menu built later.
    pub fn show_update(&self, app: &AppHandle<R>, label: String) {
        *self.update_label.lock().unwrap_or_else(|e| e.into_inner()) = Some(label.clone());
        let mut full = self.full.lock().unwrap_or_else(|e| e.into_inner());
        let Some(full) = full.as_mut() else {
            return;
        };
        let result = match full.update.as_ref() {
            Some(item) => item.set_text(label),
            None => MenuItem::with_id(app.app_handle(), UPDATE_ID, label, true, None::<&str>)
                .and_then(|item| {
                    full.menu.insert(&item as &dyn IsMenuItem<R>, 0)?;
                    full.update = Some(item);
                    Ok(())
                }),
        };
        if result.is_err() {
            tracing::warn!("the tray's update item could not be shown");
        }
    }

    /// Shows `label` as the use item, adding it after Open Settings if it is not there, or
    /// removes the item when `label` is `None`. Nothing changes while signed out.
    pub fn show_use(&self, app: &AppHandle<R>, label: Option<String>) {
        let mut full = self.full.lock().unwrap_or_else(|e| e.into_inner());
        let Some(full) = full.as_mut() else {
            return;
        };
        // After Open Settings, which the update item comes before when there is one.
        let position = 1 + usize::from(full.update.is_some());
        let result = match (label, full.usage.as_ref()) {
            (Some(label), Some(item)) => item.set_text(label),
            (Some(label), None) => {
                MenuItem::with_id(app.app_handle(), USE_ID, label, false, None::<&str>).and_then(
                    |item| {
                        full.menu.insert(&item as &dyn IsMenuItem<R>, position)?;
                        full.usage = Some(item);
                        Ok(())
                    },
                )
            }
            (None, Some(item)) => {
                let removed = full.menu.remove(item);
                full.usage = None;
                removed
            }
            (None, None) => Ok(()),
        };
        if result.is_err() {
            tracing::warn!("the tray's use item could not be updated");
        }
    }

    /// Ticks Pause Redpen and greys the icon while paused; the normal icon otherwise.
    pub fn show_paused(&self, paused: bool) {
        if let Some(full) = self.full.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            && full.pause.set_checked(paused).is_err()
        {
            tracing::warn!("the tray could not tick Pause Redpen");
        }
        self.show_icon(paused);
    }

    fn show_icon(&self, paused: bool) {
        let icon = if paused {
            grey_image(&self.normal)
        } else {
            self.normal.clone()
        };
        let result = self
            .icon
            .set_icon(Some(icon))
            .and_then(|()| self.icon.set_tooltip(Some(tooltip(paused))));
        if result.is_err() {
            tracing::warn!("the tray could not show the pause state");
        }
    }
}

/// Builds the signed-out menu.
fn signed_out_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;
    for item in signed_out_items() {
        let plain = MenuItem::with_id(app, item.id, &item.label, item.enabled, None::<&str>)?;
        menu.append(&plain)?;
    }
    Ok(menu)
}

/// Builds the full menu.
fn full_menu<R: Runtime>(
    app: &AppHandle<R>,
    use_line: Option<&str>,
    update: Option<&str>,
    paused: bool,
) -> tauri::Result<FullMenu<R>> {
    let menu = Menu::new(app)?;
    let mut update_item = None;
    let mut use_item = None;
    let mut pause_item = None;
    for item in menu_items_with(use_line, update) {
        if item.checked.is_some() {
            let check = CheckMenuItem::with_id(
                app,
                item.id,
                &item.label,
                item.enabled,
                paused,
                None::<&str>,
            )?;
            menu.append(&check)?;
            pause_item = Some(check);
            continue;
        }
        let plain = MenuItem::with_id(app, item.id, &item.label, item.enabled, None::<&str>)?;
        menu.append(&plain)?;
        match item.id {
            USE_ID => use_item = Some(plain),
            UPDATE_ID => update_item = Some(plain),
            _ => {}
        }
    }
    Ok(FullMenu {
        menu,
        update: update_item,
        usage: use_item,
        pause: pause_item.expect("the menu has a pause item"),
    })
}

fn tooltip(paused: bool) -> &'static str {
    if paused { "Redpen (paused)" } else { "Redpen" }
}

fn grey_image(normal: &Image<'_>) -> Image<'static> {
    Image::new_owned(greyed(normal.rgba()), normal.width(), normal.height())
}

#[cfg(test)]
mod tests {
    use super::*;
    use redpen_core::provider::ClaimState;

    fn ids(items: &[TrayItem]) -> Vec<&'static str> {
        items.iter().map(|i| i.id).collect()
    }

    #[test]
    fn signed_out_the_menu_is_sign_in_and_quit() {
        let items = signed_out_items();
        assert_eq!(ids(&items), ["sign_in", "quit"]);
        assert_eq!(items[0].label, "Sign in with publik");
        assert_eq!(items[1].label, "Quit Redpen");
        assert!(items.iter().all(|i| i.enabled && i.checked.is_none()));
    }

    #[test]
    fn no_use_item_without_a_share() {
        assert_eq!(use_label(None), None);
        let status = PublikStatus::new(ClaimState::Claimed, 3_120_000, 0);
        // A balance alone is never shown.
        assert_eq!(use_label(Some(&status)), None);
        let items = menu_items(None);
        assert_eq!(ids(&items), ["settings", "pause", "quit"]);
        assert_eq!(items[0].label, "Open Settings");
        assert_eq!(
            items[1],
            TrayItem {
                id: "pause",
                label: "Pause Redpen".into(),
                enabled: true,
                checked: Some(false)
            }
        );
        assert_eq!(items[2].label, "Quit");
    }

    #[test]
    fn the_use_line_is_a_disabled_item_after_open_settings() {
        let mut status = PublikStatus::new(ClaimState::Claimed, 3_120_000, 0);
        status.remaining_tenths = Some(823);
        status.prepaid_remaining_percent = Some(40);
        let label = use_label(Some(&status)).unwrap();
        assert_eq!(label, "82% of your plan left · 40% prepaid left");
        let items = menu_items(Some(&label));
        assert_eq!(ids(&items), ["settings", "use", "pause", "quit"]);
        assert_eq!(
            items[1],
            TrayItem {
                id: "use",
                label: "82% of your plan left · 40% prepaid left".into(),
                enabled: false,
                checked: None
            }
        );
        assert!(items.iter().all(|i| !i.label.contains('$')));
    }

    #[test]
    fn a_newer_version_is_the_first_item() {
        let label = crate::updates::tray_label(&semver::Version::new(0, 5, 0));
        let items = menu_items_with(None, Some(&label));
        assert_eq!(ids(&items), ["update", "settings", "pause", "quit"]);
        assert_eq!(
            items[0],
            TrayItem {
                id: "update",
                label: "Redpen 0.5.0 is available".into(),
                enabled: true,
                checked: None
            }
        );
        let items = menu_items_with(Some("40% prepaid left"), Some(&label));
        assert_eq!(ids(&items), ["update", "settings", "use", "pause", "quit"]);
        // Without a newer version the menu is as it always was.
        assert_eq!(menu_items_with(None, None), menu_items(None));
        assert!(ids(&menu_items(Some("x"))).iter().all(|id| *id != "update"));
    }

    #[test]
    fn pause_is_the_one_check_item() {
        let items = menu_items(Some("82% of your plan left"));
        let checks: Vec<&str> = items
            .iter()
            .filter(|i| i.checked.is_some())
            .map(|i| i.id)
            .collect();
        assert_eq!(checks, ["pause"]);
    }

    #[test]
    fn the_paused_icon_is_grey_and_keeps_its_alpha() {
        // A red, a black and a transparent white pixel.
        let rgba = [255, 0, 0, 255, 0, 0, 0, 200, 255, 255, 255, 0];
        let grey = greyed(&rgba);
        // Red: luminance 76, halfway to white 165.
        assert_eq!(&grey[0..4], &[165, 165, 165, 255]);
        assert_eq!(&grey[4..8], &[127, 127, 127, 200]);
        assert_eq!(&grey[8..12], &[255, 255, 255, 0]);
        // Every pixel is grey.
        assert!(grey.chunks(4).all(|p| p[0] == p[1] && p[1] == p[2]));
    }
}
