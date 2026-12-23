#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Update,
    Install,
    Uninstall,
}

impl Action {
    pub(crate) fn select(requested: [bool; 3], state: [bool; 2]) -> Option<Self> {
        let [update, install, uninstall] = requested;
        let [has_update, is_installed] = state;
        if update && has_update {
            Some(Self::Update)
        } else if install && !is_installed {
            Some(Self::Install)
        } else if uninstall && is_installed {
            Some(Self::Uninstall)
        } else {
            None
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Install => "installation",
            Self::Uninstall => "uninstallation",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Action;

    #[test]
    fn selection_keeps_update_install_uninstall_precedence() {
        assert_eq!(
            Action::select([true, true, true], [true, false]),
            Some(Action::Update)
        );
        assert_eq!(
            Action::select([false, true, true], [false, false]),
            Some(Action::Install)
        );
        assert_eq!(
            Action::select([false, true, true], [false, true]),
            Some(Action::Uninstall)
        );
        assert_eq!(Action::select([false, true, false], [false, true]), None);
    }
}
