//! Deciding where an icon goes never changes the list supplied by Windows.
use crate::fb::Icon;
use crate::language::tr;
use crate::paint::{Menu, MenuEntry};
use crate::tray_choice::{Choice, Rule};

/// The facts needed for a single paint. No program or window handles are involved.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub choice: Option<Choice>,
    pub system: bool,
    pub inactive: bool,
    pub order: Option<usize>,
}

impl Item {
    pub fn hidden(self, rule: Rule) -> bool {
        let Some(choice) = self.choice else { return false };
        // Bevel95's own speaker, network and battery show in every look until they are hidden on
        // purpose: none goes behind XP's arrow by itself. Vista's separate checks apply even when
        // automatic hiding is switched off; under XP nothing is hidden then.
        if self.system {
            choice == Choice::Hide && rule != Rule::Xp { hide_inactive: false }
        } else {
            rule.hides(choice, self.inactive)
        }
    }
}

/// Index the same table of keys and pictures for both surfaces. Equal or absent ranks
/// keep their arrival order. Leave the original list intact even while all are shown.
pub fn places(items: &[Item], rule: Rule, show_all: bool) -> (Vec<usize>, Vec<usize>) {
    let (mut bar, mut hidden): (Vec<_>, Vec<_>) =
        (0..items.len()).partition(|&i| show_all || !items[i].hidden(rule));
    if rule == Rule::Seven {
        let place = |&i: &usize| items[i].order.unwrap_or(usize::MAX);
        bar.sort_by_key(place);
        hidden.sort_by_key(place);
    }
    (bar, hidden)
}

/// Vista's system switches sit outside the list of programs the round arrow reveals.
/// Keep their positions reportable even with no expandable icons.
pub fn take_switched_off(items: &[Item], rule: Rule, hidden: &mut Vec<usize>) -> Vec<usize> {
    let mut off = Vec::new();
    if matches!(rule, Rule::Vista { .. }) {
        hidden.retain(|&i| {
            if items[i].system {
                off.push(i);
                return false;
            }
            true
        });
    }
    off
}

/// Titles are outside text. A program cannot define a hotkey, tab column or second row.
pub fn menu_label(tip: &str, fallback: &str) -> String {
    let first = |line: &&str| !line.trim().is_empty();
    let label = tip.lines().find(first).or_else(|| fallback.lines().find(first)).unwrap_or_else(|| tr("Notification icon"));
    label.trim().replace(char::is_control, " ").replace('&', "&&")
}

pub fn hidden_menu(icons: impl Iterator<Item = (String, Option<Icon>)>) -> Menu {
    let entries = icons.map(|(label, picture)| MenuEntry::submenu(&label, picture)).collect();
    Menu::new(entries)
}

pub fn clicks() -> Menu {
    let mut left = MenuEntry::item(tr("Left click"), None);
    left.bold = true;
    Menu::new(vec![left, MenuEntry::item(tr("Right click"), None)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hiding_closes_the_gap_without_changing_any_identity() {
        let first = Item { choice: Some(Choice::Default), inactive: true, system: false, order: None };
        let hidden = Item { choice: Some(Choice::Hide), ..first };
        let system = Item { system: true, ..first };
        let unknown = Item { choice: None, ..first };
        let shown = Item { choice: Some(Choice::Show), ..first };
        let items = [first, hidden, system, unknown, shown];
        assert_eq!(places(&items, Rule::Classic, false), (vec![0, 2, 3, 4], vec![1]));
        assert_eq!(places(&items, Rule::Xp { hide_inactive: true }, false), (vec![2, 3, 4], vec![0, 1]), "the system icon, left alone, stays");
        assert_eq!(places(&items, Rule::Vista { hide_inactive: true }, false), (vec![2, 3, 4], vec![0, 1]));
        let indicators = [hidden, Item { system: true, ..hidden }];
        assert_eq!(places(&indicators, Rule::Vista { hide_inactive: false }, false), (vec![0], vec![1]));
        assert_eq!(places(&indicators, Rule::Xp { hide_inactive: false }, false), (vec![0, 1], vec![]));
        let mut behind = vec![0, 1];
        assert!(take_switched_off(&indicators, Rule::Xp { hide_inactive: true }, &mut behind).is_empty());
        assert_eq!(take_switched_off(&indicators, Rule::Vista { hide_inactive: true }, &mut behind), [1]);
        assert_eq!(behind, [0]);
        assert_eq!(places(&items, Rule::Xp { hide_inactive: false }, false), ((0..5).collect(), vec![]));
        assert_eq!(places(&items, Rule::Seven, false), (vec![2, 3, 4], vec![0, 1]));
        for rule in [Rule::Classic, Rule::Xp { hide_inactive: true }, Rule::Vista { hide_inactive: true }, Rule::Seven] {
            assert!(Item { system: true, ..hidden }.hidden(rule));
            assert!(!system.hidden(rule));
        }
    }

    #[test]
    fn an_explicit_order_survives_showing_everything() {
        let mut items = [Item { choice: Some(Choice::Show), inactive: false, system: false, order: None }; 5];
        items[0].choice = Some(Choice::Hide);
        items[3].choice = Some(Choice::Hide);
        items[1].order = Some(2);
        items[3].order = Some(0);
        items[4].order = Some(1);
        assert_eq!(places(&items, Rule::Seven, false), (vec![4, 1, 2], vec![3, 0]));
        assert_eq!(places(&items, Rule::Seven, true), (vec![3, 4, 1, 0, 2], vec![]));
    }

    #[test]
    fn tooltips_are_literal_menu_text() {
        let label = menu_label("\r\n A&B\tMore\nNext", "Program");
        assert_eq!(label, "A&&B More");
        assert_eq!(menu_label("", "B"), "B");
        let menu = hidden_menu([(label, None)].into_iter());
        assert_eq!(menu.entries[0].kind, crate::paint::EntryKind::Submenu);
        let actions = clicks();
        assert!(actions.entries[0].bold);
        assert_eq!(actions.entries.len(), 2);
    }
}
