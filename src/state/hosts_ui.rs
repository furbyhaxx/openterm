//! What the Hosts screens remember between frames: the search field, the group filter, and the
//! forms of the host editor, the group editor and the network scan.

mod discovery;
mod group_form;
mod host_form;
mod list;

pub use discovery::{Discovery, ScanPhase};
pub use group_form::{GroupForm, GroupFormErrors};
pub use host_form::{
    EnvRow, FormSection, HostForm, HostFormErrors, SignIn, StartUp, ZellijMode, KEEPALIVE_CHOICES,
};
pub use list::{HostList, HostSection, QuickConnect, SectionKind};

use hobel::TextEdit;
use uuid::Uuid;

/// Which hosts the list shows besides what the search field asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupFilter {
    #[default]
    All,
    /// Hosts that are in no group.
    Ungrouped,
    /// One group and the groups inside it.
    Group(Uuid),
}

/// State of every Hosts screen: the list, the two editors and the network scan.
#[derive(Clone, Debug, Default)]
pub struct HostsUi {
    /// The one field that searches hosts and takes addresses to connect to.
    pub query: TextEdit,
    pub filter: GroupFilter,
    pub host: HostForm,
    pub group: GroupForm,
    pub scan: Discovery,
}
