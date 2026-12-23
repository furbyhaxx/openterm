//! The fields of the group editor.

use hobel::TextEdit;
use openterm_core::{Group, ZellijPolicy};
use uuid::Uuid;

use super::host_form::ZellijMode;

/// What is wrong with the group form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupFormErrors {
    pub name: Option<String>,
}

impl GroupFormErrors {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Values {
    parent: Option<Uuid>,
    identity_id: Option<Uuid>,
    theme_id: Option<String>,
    zellij: ZellijMode,
}

/// The group editor: one group being added or changed, with the defaults its hosts follow.
#[derive(Clone, Debug, Default)]
pub struct GroupForm {
    /// The group being changed; `None` for a new one.
    pub existing: Option<Uuid>,
    pub name: TextEdit,
    pub zellij_session: TextEdit,
    pub parent: Option<Uuid>,
    pub identity_id: Option<Uuid>,
    pub theme_id: Option<String>,
    pub zellij: ZellijMode,
    pub tried_save: bool,
    baseline: (String, String, Values),
}

impl GroupForm {
    pub fn blank(parent: Option<Uuid>) -> Self {
        let mut form = Self {
            parent,
            zellij_session: TextEdit::new("main"),
            ..Self::default()
        };
        form.mark_clean();
        form
    }

    pub fn edit(group: &Group) -> Self {
        let session = match &group.default_zellij {
            Some(ZellijPolicy::AutoAttach { session }) => session.clone(),
            _ => "main".to_owned(),
        };
        let mut form = Self {
            existing: Some(group.id),
            name: TextEdit::new(&group.name),
            zellij_session: TextEdit::new(&session),
            parent: group.parent_id,
            identity_id: group.default_identity_id,
            theme_id: group.default_theme_id.clone(),
            zellij: group.default_zellij.as_ref().map_or(ZellijMode::Default, ZellijMode::of),
            ..Self::default()
        };
        form.mark_clean();
        form
    }

    fn snapshot(&self) -> (String, String, Values) {
        (
            self.name.text.clone(),
            self.zellij_session.text.clone(),
            Values {
                parent: self.parent,
                identity_id: self.identity_id,
                theme_id: self.theme_id.clone(),
                zellij: self.zellij,
            },
        )
    }

    pub fn mark_clean(&mut self) {
        self.baseline = self.snapshot();
    }

    pub fn is_dirty(&self) -> bool {
        self.snapshot() != self.baseline
    }

    /// The default Zellij policy to store; looking for Zellij is what happens without one.
    pub fn zellij_policy(&self) -> Option<ZellijPolicy> {
        match self.zellij {
            ZellijMode::Default => None,
            mode => Some(mode.policy(&self.zellij_session.text)),
        }
    }

    pub fn errors(&self, siblings: &[&Group]) -> GroupFormErrors {
        let name = self.name.text.trim();
        let taken = siblings.iter().any(|g| {
            Some(g.id) != self.existing && g.parent_id == self.parent && g.name.eq_ignore_ascii_case(name)
        });
        GroupFormErrors {
            name: if name.is_empty() {
                Some("Give the group a name.".into())
            } else if taken {
                Some("A group with this name is already there.".into())
            } else {
                None
            },
        }
    }
}
