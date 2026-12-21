use crate::core::model::PanelMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequiredService {
    Media,
    Time,
    Device,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetDescriptor {
    pub stable_id: &'static str,
    pub mode: PanelMode,
    pub display_name: &'static str,
    pub services: &'static [RequiredService],
    pub compact: bool,
    pub expanded: bool,
}

impl WidgetDescriptor {
    pub const fn new(
        stable_id: &'static str,
        mode: PanelMode,
        display_name: &'static str,
        services: &'static [RequiredService],
        compact: bool,
        expanded: bool,
    ) -> Self {
        Self {
            stable_id,
            mode,
            display_name,
            services,
            compact,
            expanded,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WidgetRegistry<const N: usize> {
    entries: [WidgetDescriptor; N],
}

impl<const N: usize> WidgetRegistry<N> {
    pub const fn new(entries: [WidgetDescriptor; N]) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[WidgetDescriptor] {
        &self.entries
    }

    pub fn find_mode(&self, mode: PanelMode) -> Option<&WidgetDescriptor> {
        self.entries.iter().find(|widget| widget.mode == mode)
    }

    pub fn contains_mode(&self, mode: PanelMode) -> bool {
        self.find_mode(mode).is_some()
    }

    pub fn modes(&self) -> impl Iterator<Item = PanelMode> + '_ {
        self.entries.iter().map(|widget| widget.mode)
    }
}

pub const PRODUCTION_WIDGETS: WidgetRegistry<5> = WidgetRegistry::new([
    WidgetDescriptor::new(
        "music",
        PanelMode::Music,
        "Music",
        &[RequiredService::Media],
        true,
        true,
    ),
    WidgetDescriptor::new(
        "time",
        PanelMode::Focus,
        "Pomodoro",
        &[RequiredService::Time],
        true,
        true,
    ),
    WidgetDescriptor::new("today", PanelMode::Today, "Today", &[], true, true),
    WidgetDescriptor::new("notes", PanelMode::Notes, "Notes", &[], false, true),
    WidgetDescriptor::new(
        "control_center",
        PanelMode::ControlCenter,
        "Control Center",
        &[RequiredService::Device],
        false,
        true,
    ),
]);
pub const DEVICE_SOURCE: WidgetDescriptor = WidgetDescriptor::new(
    "device",
    PanelMode::Device,
    "Device",
    &[RequiredService::Device],
    true,
    false,
);
#[cfg(test)]
const TEST_WIDGETS: WidgetRegistry<7> = WidgetRegistry::new([
    PRODUCTION_WIDGETS.entries[0],
    PRODUCTION_WIDGETS.entries[1],
    PRODUCTION_WIDGETS.entries[2],
    PRODUCTION_WIDGETS.entries[3],
    PRODUCTION_WIDGETS.entries[4],
    DEVICE_SOURCE,
    WidgetDescriptor::new("test.dummy", PanelMode::Weather, "Dummy", &[], true, true),
]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_widget_registers_without_changing_production_widgets() {
        assert_eq!(PRODUCTION_WIDGETS.entries().len(), 5);
        assert!(!PRODUCTION_WIDGETS.contains_mode(PanelMode::Weather));
        assert!(TEST_WIDGETS.contains_mode(PanelMode::Weather));
        assert_eq!(
            TEST_WIDGETS
                .find_mode(PanelMode::Weather)
                .unwrap()
                .stable_id,
            "test.dummy"
        );
        assert_eq!(
            PRODUCTION_WIDGETS.modes().collect::<Vec<_>>(),
            crate::core::model::DEFAULT_PICKER_ORDER
        );
    }
}
