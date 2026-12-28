// SPDX-License-Identifier: MPL-2.0

//! What a skin is fitted to, the device ([`Device`]): what a skin may name of a phone: its keys (each with its
//! functions), its displays (each with its id and size), its lights (each with its group and the part it belongs to),
//! its poses (each with the displays it shows and the keys it reaches) and the parts it can wear. From a board alone
//! ([`Device::board`]): one display, `main`, of the board's screen; the two lights every board has, `display` and
//! `keypad`; one pose; no part. A board's face ([`Device::face`]) adds its own lights, its fitted accessories' lights
//! and the parts it can wear. A package is held to it by [`crate::v5::Package::fit`].

/// A key of a device: its name, what it is for (the face's words: `power`, `hook`, `charger`, `headset`, `sim_out`),
/// and whether it is a switch (a lid's: a pose, never a key a skin places).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceKey {
    /// Its name (`5`, `lsk`).
    pub name: String,
    /// What it is for.
    pub functions: Vec<String>,
    /// A switch the machine carries as a key.
    pub switch: bool,
}

/// A display of a device: its id and its visible size in its own pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceDisplay {
    /// Its id (`main`, `cover`).
    pub id: String,
    /// `[columns, rows]`.
    pub size: [u16; 2],
    /// One cell's width and height, in any one unit: `[1, 1]` on a colour display, whose cells are square.
    pub cell: [u16; 2],
}

impl DeviceDisplay {
    /// A display's cells when they are square.
    pub const SQUARE: [u16; 2] = [1, 1];

    /// The proportions of the area its cells fill, `[across, down]`: its columns and rows, each times its cell.
    #[must_use]
    pub fn area(&self) -> [u32; 2] {
        let [columns, rows] = self.size;
        let [w, h] = self.cell;
        [u32::from(columns) * u32::from(w), u32::from(rows) * u32::from(h)]
    }
}

/// A light of a device, or a group of them (lights and groups share one list of ids).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceLight {
    /// Its id (`keypad`, `grip.upper-left`, `grip.upper-left.red`).
    pub id: String,
    /// The group it glows with, if any.
    pub group: Option<String>,
    /// The part it belongs to (a cover's lights), if any.
    pub part: Option<String>,
}

/// A pose of a device: what is seen and reached in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevicePose {
    /// Its id (`closed`, `open`).
    pub id: String,
    /// The displays it shows, by id.
    pub displays: Vec<String>,
    /// The keys it reaches, by name.
    pub keys: Vec<String>,
}

/// A part a device can wear (a cover).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevicePart {
    /// Its id (`cover-cc140d`).
    pub id: String,
}

/// What a skin is fitted to: a phone (a board of a product) or an accessory (an item of the catalog's
/// inventory).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// A board's id (`rh20-0901`) or an accessory's inventory id (`headset-hs1c`).
    pub id: String,
    /// A board's product's designator (`RH-20`); empty for an accessory.
    pub product: String,
    /// An accessory, not a phone.
    pub accessory: bool,
    /// Its keys, in its face's order.
    pub keys: Vec<DeviceKey>,
    /// Its displays, the main one first.
    pub displays: Vec<DeviceDisplay>,
    /// Its lights and their groups.
    pub lights: Vec<DeviceLight>,
    /// Its poses, the default first; none: one pose.
    pub poses: Vec<DevicePose>,
    /// The parts it can wear.
    pub parts: Vec<DevicePart>,
}

impl Device {
    /// A board as a skin knows it: its keys (`(name, functions)`, in the face's order), one display
    /// `main` of its screen `lcd`, the lights `display` and `keypad`, one pose, no part.
    #[must_use]
    pub fn board<'a>(
        id: &str,
        product: &str,
        keys: impl IntoIterator<Item = (&'a str, Vec<&'a str>)>,
        lcd: [u16; 2],
    ) -> Device {
        Device {
            id: id.to_owned(),
            product: product.to_owned(),
            accessory: false,
            keys: keys
                .into_iter()
                .map(|(name, functions)| DeviceKey {
                    name: name.to_owned(),
                    functions: functions.into_iter().map(str::to_owned).collect(),
                    switch: false,
                })
                .collect(),
            displays: vec![DeviceDisplay {
                id: "main".to_owned(),
                size: lcd,
                cell: DeviceDisplay::SQUARE,
            }],
            lights: ["display", "keypad"]
                .into_iter()
                .map(|id| DeviceLight {
                    id: id.to_owned(),
                    group: None,
                    part: None,
                })
                .collect(),
            poses: Vec::new(),
            parts: Vec::new(),
        }
    }

    /// A board's face as a skin knows it: its keys and display as [`Device::board`] gives them, its own lights in place
    /// of the default two, and the parts it can wear (by id). Its lights are the face's (`(id, group)`, in the face's
    /// order), then those its fitted accessories show that the machine never drives (its `drawn_lights`:
    /// `(id, group, part)`), each its part's; within each list, each group once (a light alone is its own group:
    /// `display`, `keypad`), then each light that is not its own group, with its group. Lights and groups share one
    /// list of ids, so an emitter names either.
    #[must_use]
    pub fn face<'a>(
        id: &str,
        product: &str,
        keys: impl IntoIterator<Item = (&'a str, Vec<&'a str>)>,
        lcd: [u16; 2],
        lights: impl IntoIterator<Item = (&'a str, &'a str)>,
        drawn_lights: impl IntoIterator<Item = (&'a str, &'a str, &'a str)>,
        parts: impl IntoIterator<Item = &'a str>,
    ) -> Device {
        let mut d = Device::board(id, product, keys, lcd);
        d.lights = Device::lights_of(lights.into_iter().map(|(id, group)| (id, group, None)));
        // a skin places them only where it wears their part (the rule of a part's lights)
        d.lights.extend(Device::lights_of(
            drawn_lights
                .into_iter()
                .map(|(id, group, part)| (id, group, Some(part))),
        ));
        d.parts = parts.into_iter().map(|id| DevicePart { id: id.to_owned() }).collect();
        d
    }

    /// The device with its main display's cells `cell` wide and high (a monochrome display's are taller than wide).
    #[must_use]
    pub fn with_cell(mut self, cell: [u16; 2]) -> Device {
        if let Some(main) = self.displays.first_mut() {
            main.cell = cell;
        }
        self
    }

    /// The device with the displays `others` beside its main one, each its id and size.
    #[must_use]
    pub fn with_displays<'a>(mut self, others: impl IntoIterator<Item = (&'a str, [u16; 2])>) -> Device {
        self.displays.extend(others.into_iter().map(|(id, size)| DeviceDisplay {
            id: id.to_owned(),
            size,
            cell: DeviceDisplay::SQUARE,
        }));
        self
    }

    /// The device with the poses a person brings it in, the default first: each its id, then the displays it shows and
    /// the keys it reaches, by their index in the device's.
    #[must_use]
    pub fn with_poses<'a>(mut self, poses: impl IntoIterator<Item = (&'a str, &'a [usize], &'a [usize])>) -> Device {
        self.poses = poses
            .into_iter()
            .map(|(id, displays, keys)| DevicePose {
                id: id.to_owned(),
                displays: displays
                    .iter()
                    .filter_map(|&d| self.displays.get(d))
                    .map(|d| d.id.clone())
                    .collect(),
                keys: keys
                    .iter()
                    .filter_map(|&k| self.keys.get(k))
                    .map(|k| k.name.clone())
                    .collect(),
            })
            .collect();
        self
    }

    /// The lights of one of a face's lists ([`Device::face`]'s rule): each light's id with its group's and its part's,
    /// in the list's order — each group once, then each light that is not its own group, with its group; each with its
    /// part, if any.
    fn lights_of<'a>(lights: impl IntoIterator<Item = (&'a str, &'a str, Option<&'a str>)>) -> Vec<DeviceLight> {
        let rows: Vec<(&str, &str, Option<&str>)> = lights.into_iter().collect();
        let mut out: Vec<DeviceLight> = Vec::new();
        for (_, group, part) in &rows {
            if !out.iter().any(|d| d.id == *group) {
                out.push(DeviceLight {
                    id: (*group).to_owned(),
                    group: None,
                    part: part.map(str::to_owned),
                });
            }
        }
        for (id, group, part) in &rows {
            if id != group && !out.iter().any(|d| d.id == *id) {
                out.push(DeviceLight {
                    id: (*id).to_owned(),
                    group: Some((*group).to_owned()),
                    part: part.map(str::to_owned),
                });
            }
        }
        out
    }

    /// What it is: `the board rh20-0901`, `the accessory headset-hs1c`.
    #[must_use]
    pub fn words(&self) -> String {
        if self.accessory {
            format!("the accessory {}", self.id)
        } else {
            format!("the board {}", self.id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_board_is_a_device_with_one_display_two_lights_and_one_pose() {
        let d = Device::board("tp1-01", "TP-1", [("1", vec![]), ("end", vec!["power"])], [128, 160]);
        assert_eq!(
            d.displays,
            [DeviceDisplay {
                id: "main".into(),
                size: [128, 160],
                cell: DeviceDisplay::SQUARE
            }]
        );
        assert_eq!(
            d.lights.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
            ["display", "keypad"]
        );
        assert!(d.poses.is_empty() && d.parts.is_empty());
        assert_eq!(
            (d.keys[1].name.as_str(), d.keys[1].functions.as_slice()),
            ("end", &["power".to_owned()][..])
        );
        assert_eq!(d.words(), "the board tp1-01");
    }

    /// A face's device: the face's lights in place of the default two (each group once, then each light with its
    /// group), then an accessory's drawn lights (their group once and each light with its group, all its part's), and
    /// the parts it can wear.
    #[test]
    fn a_face_s_device_has_its_lights_then_an_accessory_s_drawn_lights() {
        let d = Device::face(
            "tp1-01",
            "TP-1",
            [("1", vec![]), ("end", vec!["power"])],
            [128, 160],
            [
                ("display", "display"),
                ("keypad.left", "keypad"),
                ("keypad.right", "keypad"),
            ],
            [
                ("a-cover.led-1", "a-cover", "a-cover"),
                ("a-cover.led-2", "a-cover", "a-cover"),
            ],
            ["a-cover"],
        );
        let light = |id: &str, group: Option<&str>, part: Option<&str>| DeviceLight {
            id: id.into(),
            group: group.map(Into::into),
            part: part.map(Into::into),
        };
        let part = Some("a-cover");
        assert_eq!(
            d.lights,
            [
                light("display", None, None),
                light("keypad", None, None),
                light("keypad.left", Some("keypad"), None),
                light("keypad.right", Some("keypad"), None),
                light("a-cover", None, part),
                light("a-cover.led-1", Some("a-cover"), part),
                light("a-cover.led-2", Some("a-cover"), part),
            ]
        );
        assert_eq!(d.parts, [DevicePart { id: "a-cover".into() }]);
        assert_eq!(
            (d.keys[1].functions.as_slice(), d.displays.len(), d.words()),
            (&["power".to_owned()][..], 1, "the board tp1-01".to_owned())
        );
    }
}
