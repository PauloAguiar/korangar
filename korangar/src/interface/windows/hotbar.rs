use korangar_interface::window::{CustomWindow, Window};
use rust_state::{Path, PathExt};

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

        let hotbar_path = self.hotbar_path;

        window! {
            title: client_state().localization().hotbar_window_title(),
            class: Self::window_class(),
            theme: InterfaceThemeType::InGame,
            elements: (
                split! {
                    gaps: theme().window().gaps(),
                    children: std::array::from_fn::<_, N, _>(|slot| {
                        let label = ComputedSelector::new_default(move |state: &ClientState| {
                            match &hotbar_path.follow_safe(state)[slot] {
                                Some(HotbarSlotContent::Skill { skill, .. }) => format!("{}", skill.skill_name),
                                Some(HotbarSlotContent::Item { name, .. }) => name.clone(),
                                None => format!("{}", slot + 1),
                            }
                        });
                        button! {
                            text: label,
                            event: crate::input::InputEvent::Game(crate::input::GameEvent::ActivateHotbarSlot { slot: korangar_simulation::HotbarSlot(slot as u16) }),
                        }
                    }),
                },
            )
        }
    }
}
