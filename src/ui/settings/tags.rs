//! The shared order on Tags and Tag Mapping. A group and its children are separate selectable rows.

use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use gtk::{
    accessible::{Property, State},
    gdk, glib,
    prelude::*,
};
use slop_media_organizer::tags::{Custom, Field, Use};

use super::dialog::{Draft, Page, note};
use crate::ui::reorder::Reorder;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Item {
    Group(&'static str),
    Tag(Field),
}

impl Item {
    pub(super) fn tag(self) -> Option<Field> {
        match self {
            Self::Tag(field) => Some(field),
            Self::Group(_) => None,
        }
    }

    fn parent(self) -> Option<Self> {
        self.tag()?.group().map(Self::Group)
    }

    fn includes(self, field: Field) -> bool {
        match self {
            Self::Group(group) => field.group() == Some(group),
            Self::Tag(tag) => field == tag,
        }
    }

    fn name(self, tags: &Custom) -> &str {
        match self {
            Self::Tag(field) => tags.name(field),
            Self::Group(group) => group,
        }
    }

    fn label(self, tags: &Custom) -> String {
        let name = self.name(tags);
        let Some(Self::Group(group)) = self.parent() else {
            return name.to_owned();
        };
        let prefix = match group {
            "iTunes playback" | "iTunes Store IDs" => "iTunes",
            _ => group,
        };
        if name == "AcoustID" {
            return "ID".into();
        }
        let mut chars = name
            .strip_prefix(prefix)
            .unwrap_or(name)
            .trim_start()
            .chars();
        let first = chars.next().unwrap_or_default();
        format!("{}{}", first.to_uppercase(), chars.as_str())
    }
}

fn rows(tags: &Custom, mapping: bool, open: &BTreeSet<&str>) -> Vec<(Item, String)> {
    let mut rows = Vec::new();
    let mut top = 0;
    let mut child = 0;
    let mut previous = None;
    for &tag in tags.order() {
        if tag.companion_of().is_some() || !mapping && tags.hidden(tag) {
            continue;
        }
        let group = tag.group();
        if let Some(name) = group {
            if group != previous {
                top += 1;
                child = 0;
                rows.push((Item::Group(name), top.to_string()));
            }
            if open.contains(name) {
                child += 1;
                rows.push((Item::Tag(tag), format!("{top}.{child}")));
            }
        } else {
            top += 1;
            rows.push((Item::Tag(tag), top.to_string()));
        }
        previous = group;
    }
    rows
}

/// Move a top-level row past the whole target group, even when it is open. Children stay inside.
fn move_item(tags: &mut Custom, rows: &[(Item, String)], from: usize, to: usize) -> bool {
    let item = rows[from].0;
    let mut target = rows[to].0;
    if item.parent().is_none() {
        target = target.parent().unwrap_or(target);
        if item == target {
            let Some(next) = rows
                .iter()
                .skip(to + 1)
                .find(|(row, _)| row.parent().is_none())
            else {
                return false;
            };
            target = next.0;
        }
    } else if item.parent() != target.parent() {
        return false;
    }
    let mut moving = Vec::new();
    let mut order = tags.order().to_vec();
    order.retain(|&tag| {
        if item.includes(tag) {
            moving.push(tag);
            false
        } else {
            true
        }
    });
    let mut targets = order
        .iter()
        .enumerate()
        .filter(|(_, tag)| target.includes(**tag));
    let index = if from < to {
        targets.next_back().unwrap().0 + 1
    } else {
        targets.next().unwrap().0
    };
    order.splice(index..index, moving);
    tags.reorder(order);
    true
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let table = Table::new(draft, &content, false);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    table.activate(|_| {});
    table.moves(&buttons);
    content.append(&buttons);
    content.append(&note(
        "This order applies to lists of tags. Columns have their own order. To show hidden tags \
         or add custom tags, go to Tag Mapping under Advanced.",
    ));
    Page {
        category: "Tagging",
        name: "Tags",
        content,
        show: Box::new(move || table.fill(None)),
        reset: Box::new(|settings| settings.tags.reorder([])),
    }
}

pub(super) struct Table {
    pub(super) list: gtk::ListBox,
    draft: Rc<Draft>,
    mapping: bool,
    rows: RefCell<Vec<(Item, String)>>,
    open: RefCell<BTreeSet<&'static str>>,
    sizes: [gtk::SizeGroup; 4],
}

impl Table {
    pub(super) fn new(draft: &Rc<Draft>, content: &gtk::Box, mapping: bool) -> Rc<Self> {
        let list = gtk::ListBox::builder()
            .activate_on_single_click(false)
            .selection_mode(if mapping {
                gtk::SelectionMode::Multiple
            } else {
                gtk::SelectionMode::Single
            })
            .accessible_role(gtk::AccessibleRole::Tree)
            .build();
        list.update_property(&[Property::Label("Tags")]);
        let table = Rc::new(Self {
            list: list.clone(),
            draft: draft.clone(),
            mapping,
            rows: RefCell::default(),
            open: RefCell::default(),
            sizes: std::array::from_fn(|_| gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal)),
        });
        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        if mapping {
            let header = table.header();
            body.append(&header);
            body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        }
        body.append(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .height_request(300)
                .vexpand(true)
                .child(&list)
                .build(),
        );
        content.append(&gtk::Frame::builder().child(&body).vexpand(true).build());
        let known = RefCell::new(draft.read(|settings| settings.tags.clone()));
        draft.connect_changed(glib::clone!(
            #[weak]
            table,
            move |settings| {
                if *known.borrow() != settings.tags {
                    known.replace(settings.tags.clone());
                    if !table.list.is_mapped() {
                        table.fill(None);
                    }
                }
            }
        ));
        table.keys();
        table
    }

    pub(super) fn moves(self: &Rc<Self>, buttons: &gtk::Box) {
        let reorder = Reorder::within(
            &self.list,
            glib::clone!(
                #[weak(rename_to=table)]
                self,
                #[upgrade_or]
                0,
                move |from, to| {
                    let item = table.rows.borrow()[from].0;
                    let mut tags = table.tags();
                    if move_item(&mut tags, &table.rows.borrow(), from, to) {
                        table.draft.change(|s| s.tags = tags);
                        table.fill(Some(item));
                    }
                    from
                }
            ),
        );
        let keys = reorder.keys();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        self.list.add_controller(keys);
        reorder.add_buttons(
            buttons,
            "Move the selected tag or group up (Alt+Up)",
            "Move the selected tag or group down (Alt+Down)",
        );
    }

    fn tags(&self) -> Custom {
        self.draft.read(|s| s.tags.clone())
    }

    pub(super) fn item(&self, row: &gtk::ListBoxRow) -> Option<Item> {
        self.rows
            .borrow()
            .get(usize::try_from(row.index()).ok()?)
            .map(|pair| pair.0)
    }

    pub(super) fn selected(&self) -> Vec<Item> {
        self.list
            .selected_rows()
            .iter()
            .filter_map(|row| self.item(row))
            .collect()
    }

    pub(super) fn single(&self) -> Option<Field> {
        match self.selected().as_slice() {
            [item] => item.tag(),
            _ => None,
        }
    }

    pub(super) fn selection(&self) -> Vec<Field> {
        let selected = self.selected();
        self.tags()
            .order()
            .iter()
            .copied()
            .filter(|&tag| selected.iter().any(|item| item.includes(tag)))
            .collect()
    }

    pub(super) fn activate(self: &Rc<Self>, edit: impl Fn(Field) + 'static) {
        self.list.connect_row_activated(glib::clone!(
            #[weak(rename_to=table)]
            self,
            move |_, row| match table.item(row) {
                Some(Item::Group(group)) => table.toggle(group),
                Some(Item::Tag(tag)) if table.single() == Some(tag) => edit(tag),
                _ => {}
            }
        ));
    }

    fn keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to=table)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                if state.intersects(
                    gdk::ModifierType::CONTROL_MASK
                        | gdk::ModifierType::ALT_MASK
                        | gdk::ModifierType::SHIFT_MASK,
                ) {
                    return glib::Propagation::Proceed;
                }
                let row = table
                    .list
                    .focus_child()
                    .and_downcast::<gtk::ListBoxRow>()
                    .or_else(|| table.list.selected_rows().pop());
                let Some(item) = row.and_then(|row| table.item(&row)) else {
                    return glib::Propagation::Proceed;
                };
                match (key, item) {
                    (gdk::Key::space, _) if table.mapping => table.hide(item),
                    (gdk::Key::Right | gdk::Key::Left, Item::Group(group))
                        if table.open.borrow().contains(group) == (key == gdk::Key::Left) =>
                    {
                        table.toggle(group);
                    }
                    (gdk::Key::Left, _) if item.parent().is_some() => {
                        table.later(move |table| table.fill(item.parent()));
                    }
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        self.list.add_controller(keys);
    }

    fn toggle(self: &Rc<Self>, group: &'static str) {
        if !self.open.borrow_mut().remove(group) {
            self.open.borrow_mut().insert(group);
        }
        self.later(move |table| table.fill(Some(Item::Group(group))));
    }

    // GTK still uses the activated row or its child until signal emission returns.
    fn later(self: &Rc<Self>, action: impl FnOnce(&Rc<Self>) + 'static) {
        let table = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(table) = table.upgrade() {
                action(&table);
            }
        });
    }

    fn hide(self: &Rc<Self>, item: Item) {
        let tags = self.tags();
        let fields = tags
            .order()
            .iter()
            .copied()
            .filter(|&tag| item.includes(tag) && tag.has_column());
        let hide = fields.clone().any(|tag| !tags.hidden(tag));
        self.draft.change(|s| {
            for field in fields {
                s.tags.set_hidden(field, hide);
            }
        });
        self.later(Self::refresh);
    }

    /// Keep the same rows for check boxes and bulk changes, including the selection anchor.
    pub(super) fn refresh(self: &Rc<Self>) {
        let tags = self.tags();
        for (index, (item, number)) in (0..).zip(self.rows.borrow().iter()) {
            if let Some(row) = self.list.row_at_index(index) {
                self.populate(&row, &tags, *item, number);
            }
        }
    }

    pub(super) fn fill(self: &Rc<Self>, select: Option<Item>) {
        let previous = self.selected();
        let tags = self.tags();
        self.list.remove_all();
        self.rows
            .replace(rows(&tags, self.mapping, &self.open.borrow()));
        let mut focus = None;
        for (item, number) in &*self.rows.borrow() {
            let row = gtk::ListBoxRow::builder()
                .accessible_role(gtk::AccessibleRole::TreeItem)
                .build();
            self.populate(&row, &tags, *item, number);
            self.list.append(&row);
            if select.map_or_else(|| previous.contains(item), |one| one == *item) {
                self.list.select_row(Some(&row));
                focus = Some(row);
            }
        }
        if focus.is_none() {
            focus = self.list.row_at_index(0);
            self.list.select_row(focus.as_ref());
        }
        if self.list.is_mapped()
            && let Some(row) = focus
        {
            glib::idle_add_local_once(glib::clone!(
                #[weak]
                row,
                move || {
                    row.grab_focus();
                }
            ));
        }
    }

    fn header(&self) -> gtk::Box {
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        header.set_margin_start(6);
        header.set_margin_end(14);
        header.set_margin_top(6);
        header.set_margin_bottom(6);
        for (index, title) in ["", "Tag", "Hidden", "What a save does", "Fields"]
            .into_iter()
            .enumerate()
        {
            let label = gtk::Label::builder()
                .label(title)
                .xalign(0.0)
                .css_classes(["heading"])
                .build();
            if index == 1 {
                label.set_hexpand(true);
                label.set_margin_start(44);
            } else {
                self.sizes[index.saturating_sub(1)].add_widget(&label);
            }
            header.append(&label);
        }
        header
    }

    fn populate(self: &Rc<Self>, row: &gtk::ListBoxRow, tags: &Custom, item: Item, number: &str) {
        let fields: Vec<_> = tags
            .order()
            .iter()
            .copied()
            .filter(|&tag| item.includes(tag) && (self.mapping || !tags.hidden(tag)))
            .collect();
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        content.set_margin_start(4);
        content.set_margin_end(12);
        content.set_margin_top(2);
        content.set_margin_bottom(2);
        let number = gtk::Label::builder()
            .label(number)
            .xalign(1.0)
            .css_classes(["dim-label"])
            .build();
        self.sizes[0].add_widget(&number);
        content.append(&number);
        let name = item.name(tags);
        row.update_property(&[
            Property::Label(name),
            Property::Level(if item.parent().is_some() { 2 } else { 1 }),
        ]);
        let label = gtk::Label::builder()
            .label(item.label(tags))
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        label.set_tooltip_text(Some(name));
        if let Item::Group(group) = item {
            let open = self.open.borrow().contains(group);
            row.update_state(&[State::Expanded(Some(open))]);
            let button = gtk::Button::builder()
                .icon_name(if open {
                    "pan-down-symbolic"
                } else {
                    "pan-end-symbolic"
                })
                .css_classes(["flat", "circular"])
                .focusable(false)
                .tooltip_text(if open {
                    "Collapse group"
                } else {
                    "Expand group"
                })
                .build();
            button.connect_clicked(glib::clone!(
                #[weak(rename_to=table)]
                self,
                move |_| table.toggle(group)
            ));
            content.append(&button);
            content.append(&label);
            let count = fields.len();
            let unit = if count == 1 { "tag" } else { "tags" };
            content.append(&note(&format!("{count} {unit}")));
        } else {
            label.set_margin_start(if item.parent().is_some() { 60 } else { 44 });
            content.append(&label);
        }
        if self.mapping {
            self.mapping_cells(row, &content, tags, item, &fields);
        }
        let custom = matches!(item, Item::Tag(Field::Custom(_)));
        if custom || self.mapping {
            let changed = fields
                .iter()
                .copied()
                .flat_map(Field::panels)
                .any(|f| tags.chosen(f).is_some());
            let kind = if custom {
                "Custom tag"
            } else if changed {
                "Changed"
            } else {
                "Built-in"
            };
            let kind = gtk::Label::builder()
                .label(kind)
                .xalign(0.0)
                .css_classes(["dim-label"])
                .build();
            self.sizes[3].add_widget(&kind);
            content.append(&kind);
        }
        row.set_child(Some(&content));
    }

    fn mapping_cells(
        self: &Rc<Self>,
        row: &gtk::ListBoxRow,
        content: &gtk::Box,
        tags: &Custom,
        item: Item,
        fields: &[Field],
    ) {
        let name = item.name(tags);
        let available = fields.iter().filter(|field| field.has_column());
        let all = available.clone().all(|&field| tags.hidden(field));
        let mixed = !all && available.clone().any(|&field| tags.hidden(field));
        // Keyboard focus stays on the tree item when Space changes its check box.
        let state = if mixed {
            gtk::AccessibleTristate::Mixed
        } else if all {
            gtk::AccessibleTristate::True
        } else {
            gtk::AccessibleTristate::False
        };
        row.update_state(&[State::Checked(state)]);
        row.update_property(&[Property::Description("Hidden")]);
        let check = gtk::CheckButton::builder()
            .active(all)
            .inconsistent(mixed)
            .sensitive(available.count() > 0)
            .focusable(false)
            .halign(gtk::Align::Center)
            .build();
        check.update_property(&[Property::Label(&format!("Hidden: {name}"))]);
        if !check.is_sensitive() {
            check.set_opacity(0.5);
            check.set_tooltip_text(Some("These fields have no value to show in a column"));
        }
        let cell = gtk::CenterBox::new();
        cell.set_center_widget(Some(&check));
        self.sizes[1].add_widget(&cell);
        check.connect_toggled(glib::clone!(
            #[weak(rename_to=table)]
            self,
            move |_| table.hide(item)
        ));
        content.append(&cell);
        let usage = gtk::Label::builder()
            .label(summary(tags, fields))
            .xalign(0.0)
            .build();
        self.sizes[2].add_widget(&usage);
        content.append(&usage);
    }
}

fn summary(tags: &Custom, fields: &[Field]) -> &'static str {
    let uses = || {
        fields
            .iter()
            .copied()
            .flat_map(Field::panels)
            .flat_map(|f| tags.keys(f))
            .map(|k| k.usage)
    };
    if uses().any(Use::writes) {
        return Use::Write.title();
    }
    let mut uses = uses();
    let Some(first) = uses.next() else {
        return "No fields";
    };
    if uses.all(|u| u == first) {
        first.title()
    } else {
        "Mixed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interleaved_group_moves_together_and_members_stay_inside() {
        let mut tags = Custom::default();
        let gain = Field::ReplayGainTrackGain;
        let peak = Field::ReplayGainAlbumPeak;
        let mut order = tags.order().to_vec();
        order.retain(|tag| *tag != peak);
        order.insert(0, peak);
        tags.reorder(order);
        assert_eq!(&tags.order()[..2], &[peak, gain]);
        let open = BTreeSet::from(["ReplayGain"]);
        let list = rows(&tags, true, &open);
        assert_eq!(list[1], (Item::Tag(peak), "1.1".into()));
        assert!(!move_item(&mut tags, &list, 1, 0));
        assert!(move_item(&mut tags, &list, 1, 2));
        assert_eq!(&tags.order()[..2], &[gain, peak]);
        assert!(move_item(&mut tags, &list, 0, 1));
        assert_eq!(tags.order()[0], Field::Title);
        assert_eq!(tags.order()[1], gain);
        assert_eq!(tags.order()[2], peak);
        assert!(
            !rows(&tags, false, &open)
                .iter()
                .any(|(i, _)| *i == Item::Tag(gain))
        );
    }

    #[test]
    fn save_summary_checks_all_panels() {
        let mut tags = Custom::default();
        tags.choose(Field::Artist, Some(Vec::new()));
        assert_eq!(summary(&tags, &[Field::Artist]), "Read and write");
        tags.choose_for_all(&[Field::Artist], Use::Ignore).unwrap();
        assert_eq!(summary(&tags, &[Field::Artist]), "Ignore");
        assert_eq!(
            summary(&tags, &[Field::Artist, Field::ReplayGainTrackPeak]),
            "Mixed"
        );
    }
}
