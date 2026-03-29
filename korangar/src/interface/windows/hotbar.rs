use korangar_interface::window::{CustomWindow, Window};
use rust_state::Path;

use crate::interface::windows::WindowClass;
use crate::state::hotbar::HotbarSlotContent;
use crate::state::localization::LocalizationPathExt;
use crate::state::theme::InterfaceThemeType;
use crate::state::{ClientState, ClientStatePathExt, client_state};

pub struct HotbarWindow<A, const N: usize> {
    hotbar_path: A,
}

impl<A, const N: usize> HotbarWindow<A, N> {
    pub fn new(hotbar_path: A) -> Self {
        Self { hotbar_path }
    }
}

impl<A, const N: usize> CustomWindow<ClientState> for HotbarWindow<A, N>
where
    A: Path<ClientState, [Option<HotbarSlotContent>; N]>,
{
    fn window_class() -> Option<WindowClass> {
        Some(WindowClass::Hotbar)
    }

    fn to_window<'a>(self) -> impl Window<ClientState> + 'a {
        use korangar_interface::prelude::*;

        window! {
            title: client_state().localization().hotbar_window_title(),
            class: Self::window_class(),
            theme: InterfaceThemeType::InGame,
            elements: (
                split! {
                    gaps: theme().window().gaps(),
                    children: std::array::from_fn::<_, N, _>(|_slot| {
                        // TODO: Render skill_box for Skill variants and item display for Item
                        // variants. Currently showing empty placeholders because the skill_box
                        // component requires a LearnableSkill path, which does not match the
                        // HotbarSlotContent enum. A new hotbar_slot_box component is needed.
                        text! {
                            text: "",
                        }
                    }),
                },
            )
        }
    }
}
