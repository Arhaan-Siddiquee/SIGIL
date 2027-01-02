//! X11 global menus for desktops implementing the AppMenu registrar. Keep
//! in-window navigation available when a panel vanishes or Wayland is in use.
use super::{Dispatch, GROUPS};
use std::{collections::HashMap, time::Duration};
use zbus::{
    blocking::{Connection, connection::Builder},
    fdo,
    message::Header,
    zvariant::{ObjectPath, OwnedValue, Str, Value},
};

const SERVICE: &str = "com.canonical.AppMenu.Registrar";
const REGISTRAR: &str = "/com/canonical/AppMenu/Registrar";
const PATH: &str = "/org/sigil/Menu";
type Properties = HashMap<String, OwnedValue>;
type Layout = (i32, Properties, Vec<OwnedValue>);
type Event = (i32, String, OwnedValue, u32);

struct Menu {
    dispatch: Dispatch,
    clients: Vec<String>,
    items: Vec<Item>,
}

struct Item {
    parent: i32,
    label: &'static str,
    group: bool,
}

fn properties(item: &Item, filter: &[String]) -> Properties {
    let mut values = Properties::new();
    if !item.label.is_empty() {
        values.insert("label".into(), Str::from(item.label).into());
    }
    if item.group {
        values.insert("children-display".into(), Str::from("submenu").into());
    }
    values.insert("enabled".into(), true.into());
    values.insert("visible".into(), true.into());
    if !filter.is_empty() {
        values.retain(|k, _| filter.contains(k));
    }
    values
}

impl Menu {
    fn new(dispatch: Dispatch, clients: Vec<String>) -> Self {
        let mut items = vec![Item {
            parent: -1,
            label: "",
            group: true,
        }];
        for &(label, entries) in GROUPS {
            let parent = items.len() as i32;
            items.push(Item {
                parent: 0,
                label,
                group: true,
            });
            items.extend(entries.iter().map(|label| Item {
                parent,
                label,
                group: false,
            }));
        }
        Self {
            dispatch,
            clients,
            items,
        }
    }
    fn layout(&self, id: i32, depth: i32, filter: &[String]) -> fdo::Result<Layout> {
        let node = self
            .items
            .get(id as usize)
            .ok_or_else(|| fdo::Error::InvalidArgs("Unknown menu item".into()))?;
        let mut children = vec![];
        if depth != 0 && node.group {
            for (i, child) in self.items.iter().enumerate() {
                if child.parent == id {
                    let layout =
                        self.layout(i as i32, if depth > 0 { depth - 1 } else { -1 }, filter)?;
                    children.push(
                        OwnedValue::try_from(Value::from(layout))
                            .map_err(|e| fdo::Error::Failed(e.to_string()))?,
                    );
                }
            }
        }
        Ok((id, properties(node, filter), children))
    }
    fn authorize(&self, header: &Header<'_>) -> fdo::Result<()> {
        if header
            .sender()
            .is_some_and(|s| self.clients.iter().any(|c| c == s.as_str()))
        {
            Ok(())
        } else {
            Err(fdo::Error::AccessDenied("Unregistered menu client".into()))
        }
    }
    fn activate(&self, id: i32, action: &str) -> fdo::Result<()> {
        let item = self
            .items
            .get(id as usize)
            .ok_or_else(|| fdo::Error::InvalidArgs("Unknown menu item".into()))?;
        if action == "clicked" && !item.group {
            self.dispatch.submit(item.label);
        }
        Ok(())
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        vec![]
    }

    #[zbus(out_args("revision", "layout"))]
    fn get_layout(&self, id: i32, depth: i32, filter: Vec<String>) -> fdo::Result<(u32, Layout)> {
        Ok((1, self.layout(id, depth, &filter)?))
    }
    fn get_group_properties(&self, ids: Vec<i32>, filter: Vec<String>) -> Vec<(i32, Properties)> {
        self.items
            .iter()
            .enumerate()
            .filter(|(i, _)| ids.is_empty() || ids.contains(&(*i as i32)))
            .map(|(i, node)| (i as i32, properties(node, &filter)))
            .collect()
    }
    fn get_property(&self, id: i32, key: &str) -> fdo::Result<OwnedValue> {
        self.items
            .get(id as usize)
            .and_then(|item| properties(item, &[]).remove(key))
            .ok_or_else(|| fdo::Error::InvalidArgs("Unknown menu property".into()))
    }
    fn event(
        &self,
        id: i32,
        action: &str,
        _data: OwnedValue,
        _timestamp: u32,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        self.authorize(&header)?;
        self.activate(id, action)
    }
    fn event_group(
        &self,
        events: Vec<Event>,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<Vec<i32>> {
        self.authorize(&header)?;
        if events.len() > 64 {
            return Err(fdo::Error::LimitsExceeded("Too many menu events".into()));
        }
        Ok(events
            .into_iter()
            .filter_map(|(id, action, _, _)| self.activate(id, &action).err().map(|_| id))
            .collect())
    }
    fn about_to_show(&self, _id: i32) -> bool {
        false
    }
    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (
            vec![],
            ids.into_iter()
                .filter(|id| self.items.get(*id as usize).is_none())
                .collect(),
        )
    }
}

pub(super) fn register(xid: u32, dispatch: Dispatch) -> zbus::Result<Connection> {
    let conn = Builder::session()?
        .method_timeout(Duration::from_secs(2))
        .build()?;
    let owner = |name: &str| -> zbus::Result<String> {
        let result = conn.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &(name,),
        )?;
        result.body().deserialize()
    };
    // Query ownership before doing anything else. Never start a desktop service.
    let registrar = owner(SERVICE)?;
    let mut clients = vec![registrar.clone()];
    for name in ["org.kde.plasmashell", "org.gnome.Shell"] {
        if let Ok(client) = owner(name) {
            clients.push(client);
        }
    }
    conn.object_server()
        .at(PATH, Menu::new(dispatch, clients))?;
    conn.call_method(
        Some(registrar.as_str()),
        REGISTRAR,
        Some(SERVICE),
        "RegisterWindow",
        &(xid, ObjectPath::try_from(PATH)?),
    )?;
    Ok(conn)
}

#[test]
fn menu_layout_is_bounded_and_dispatches_only_clicks() {
    use zbus::zvariant::Type;
    let (queue, rx) = crossbeam_channel::bounded(1);
    let menu = Menu::new(
        Dispatch {
            queue,
            context: egui::Context::default(),
        },
        vec![],
    );
    assert_eq!(Layout::SIGNATURE.to_string(), "(ia{sv}av)");
    let layout = menu.layout(0, -1, &[]).unwrap();
    assert_eq!(layout.2.len(), GROUPS.len());
    assert!(menu.layout(-1, -1, &[]).is_err());
    assert!(menu.layout(1, 0, &["label".into()]).unwrap().2.is_empty());
    menu.activate(2, "hovered").unwrap();
    menu.activate(1, "clicked").unwrap();
    assert!(rx.is_empty());
    menu.activate(2, "clicked").unwrap();
    assert_eq!(rx.try_recv().unwrap(), "New");
}
