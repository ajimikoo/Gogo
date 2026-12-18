#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetLifecycle {
    Disabled,
    Hidden,
    Background,
    Compact,
    Expanded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifecycleInput {
    pub enabled: bool,
    pub shell_visible: bool,
    pub selected: bool,
    pub background_work: bool,
    pub expanded: bool,
}

pub fn resolve_lifecycle(input: LifecycleInput) -> WidgetLifecycle {
    if !input.enabled {
        WidgetLifecycle::Disabled
    } else if input.shell_visible && input.selected {
        if input.expanded {
            WidgetLifecycle::Expanded
        } else {
            WidgetLifecycle::Compact
        }
    } else if input.background_work {
        WidgetLifecycle::Background
    } else {
        WidgetLifecycle::Hidden
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> LifecycleInput {
        LifecycleInput {
            enabled: true,
            shell_visible: false,
            selected: false,
            background_work: false,
            expanded: false,
        }
    }

    #[test]
    fn lifecycle_distinguishes_disabled_hidden_background_compact_and_expanded() {
        assert_eq!(
            resolve_lifecycle(LifecycleInput {
                enabled: false,
                ..input()
            }),
            WidgetLifecycle::Disabled
        );
        assert_eq!(resolve_lifecycle(input()), WidgetLifecycle::Hidden);
        assert_eq!(
            resolve_lifecycle(LifecycleInput {
                background_work: true,
                ..input()
            }),
            WidgetLifecycle::Background
        );
        assert_eq!(
            resolve_lifecycle(LifecycleInput {
                shell_visible: true,
                selected: true,
                ..input()
            }),
            WidgetLifecycle::Compact
        );
        assert_eq!(
            resolve_lifecycle(LifecycleInput {
                shell_visible: true,
                selected: true,
                expanded: true,
                ..input()
            }),
            WidgetLifecycle::Expanded
        );
    }
}
