use super::*;

impl Client {
    #[allow(unused_variables)]
    pub(crate) fn handle_game_action(&mut self, event: GameEvent, client_tick: ClientTick, event_loop: &ActiveEventLoop) {
        match event {
            GameEvent::Exit => event_loop.exit(),
            GameEvent::LogIn {
                service_id,
                username,
                password,
            } => {
                let service = self
                    .client_state
                    .follow(client_state().client_info().services())
                    .iter()
                    .find(|service| service.service_id() == service_id)
                    .unwrap();

                let packet_version = service.packet_version.as_ref().map(|pv| match pv {
                    PacketVersion::_20220406 => 20220406u64,
                    PacketVersion::Unsupported(v) => *v,
                });

                self.send_command(korangar_simulation::SimThreadCommand::Lobby(korangar_simulation::LobbyCommand::Login {
                    address: service.address.clone(),
                    port: service.port,
                    username,
                    password,
                    packet_version,
                }));
            }
            GameEvent::SelectServer {
                character_server_information,
            } => {
                self.send_command(korangar_simulation::SimThreadCommand::Lobby(
                    korangar_simulation::LobbyCommand::DisconnectFromLogin,
                ));

                // The sim thread gets login_data from LobbyState and
                // packet_version from the orchestrator's login_packet_version.
                self.send_command(korangar_simulation::SimThreadCommand::Lobby(
                    korangar_simulation::LobbyCommand::SelectServer {
                        server: character_server_information,
                    },
                ));
            }
            GameEvent::Respawn => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(korangar_simulation::GameCommand::Respawn));
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Respawn));
            }
            GameEvent::LogOut => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(korangar_simulation::GameCommand::LogOut));
            }
            GameEvent::LogOutCharacter => {
                self.send_command(korangar_simulation::SimThreadCommand::Lobby(
                    korangar_simulation::LobbyCommand::DisconnectFromCharacter,
                ));
            }
            GameEvent::CreateCharacter { slot, name } => {
                self.send_command(korangar_simulation::SimThreadCommand::Lobby(
                    korangar_simulation::LobbyCommand::CreateCharacter { slot, name },
                ));
            }
            GameEvent::DeleteCharacter { character_id } => {
                let client = self.client_state.follow_mut(client_state());
                if !client.is_deletion_in_progress() {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Lobby(
                        korangar_simulation::LobbyCommand::DeleteCharacter(character_id),
                    ));
                    client.start_character_deletion(character_id);
                }
            }
            GameEvent::SwitchCharacterSlot {
                origin_slot,
                destination_slot,
            } => {
                self.send_command(korangar_simulation::SimThreadCommand::Lobby(
                    korangar_simulation::LobbyCommand::SwitchCharacterSlot {
                        origin_slot,
                        destination_slot,
                    },
                ));
            }
            GameEvent::PlayerMove { destination } => {
                if self.client_state.try_follow(this_entity()).is_some() {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Game(
                        korangar_simulation::GameCommand::PlayerMoveRequest { destination },
                    ));
                }
            }
            GameEvent::PlayerInteract { entity_id } => {
                let auto_attack = *self.client_state.follow(client_state().game_settings().auto_attack());
                self.sim_thread.send(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::PlayerInteractRequest { entity_id, auto_attack },
                ));
            }
            GameEvent::PickUpItem { entity_id } => {
                self.mouse_cursor.set_state(MouseCursorState::PickUpItem, client_tick);
                // Sim thread handles distance check, pathfinding, and pickup.
                self.sim_thread.send(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::PickUpItemRequest { entity_id },
                ));
            }
            #[cfg(feature = "debug")]
            GameEvent::WarpToMap { map_name, position } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::WarpToMap { map_name, position },
                ));
            }
            GameEvent::SendMessage { text } => {
                // Handle special client commands.
                if text.as_str() == "/nc" {
                    let auto_attack = self.client_state.follow_mut(client_state().game_settings().auto_attack());
                    *auto_attack = !*auto_attack;
                    return;
                }

                let player_name = self.client_state.follow(client_state()).player_name.clone();
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::SendMessage { player_name, text },
                ));
            }
            GameEvent::NextDialog { npc_id } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::NextDialog(npc_id),
                ));
            }
            GameEvent::CloseDialog { npc_id } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::CloseDialog(npc_id),
                ));
                self.client_state.follow_mut(client_state().dialog_window()).end();
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Dialog));
            }
            GameEvent::ChooseDialogOption { npc_id, option } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::ChooseDialogOption { npc_id, option },
                ));

                if option == -1 {
                    self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Dialog));
                }
            }
            GameEvent::UseItem { index } => {
                // The sim thread gets account_id from its own state.
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::UseItem(index),
                ));
            }
            GameEvent::MoveItem { source, destination, item } => match (source, destination) {
                (ItemSource::Inventory, ItemSource::Equipment { position }) => {
                    self.send_command(korangar_simulation::SimThreadCommand::Game(
                        korangar_simulation::GameCommand::EquipItem {
                            index: item.index,
                            position,
                        },
                    ));
                }
                (ItemSource::Equipment { .. }, ItemSource::Inventory) => {
                    self.send_command(korangar_simulation::SimThreadCommand::Game(
                        korangar_simulation::GameCommand::UnequipItem(item.index),
                    ));
                }
                _ => {}
            },
            GameEvent::MoveSkill {
                source,
                destination,
                skill,
            } => {
                let send_hotkey = |tab, slot, hotkey_data| {
                    self.sim_thread.send(korangar_simulation::SimThreadCommand::Game(
                        korangar_simulation::GameCommand::SetHotkeyData { tab, slot, hotkey_data },
                    ));
                };
                match (source, destination) {
                    (SkillSource::SkillTree, SkillSource::Hotbar { slot }) => {
                        self.client_state
                            .follow_mut(client_state())
                            .hotbar
                            .update_slot(&send_hotkey, slot, skill);
                    }
                    (SkillSource::Hotbar { slot }, SkillSource::SkillTree) => {
                        self.client_state.follow_mut(client_state()).hotbar.clear_slot(&send_hotkey, slot);
                    }
                    (SkillSource::Hotbar { slot: source_slot }, SkillSource::Hotbar { slot: destination_slot }) => {
                        self.client_state
                            .follow_mut(client_state())
                            .hotbar
                            .swap_slot(&send_hotkey, source_slot, destination_slot);
                    }
                    _ => {}
                }
            }
            GameEvent::ActivateHotbarSlot { slot } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::ActivateHotbarSlot { slot },
                ));
            }
            GameEvent::StopSkill { slot } => {
                if let Some(HotbarSlotContent::Skill(skill)) = self.client_state.follow(client_state()).hotbar.get_slot(slot)
                    && skill.skill_id == ROLLING_CUTTER_ID
                {
                    self.send_command(korangar_simulation::SimThreadCommand::Game(
                        korangar_simulation::GameCommand::StopChannelingSkill(skill.skill_id),
                    ));
                }
            }
            GameEvent::ResolveSkillTarget { mouse_target } => {
                let target_entity = match mouse_target {
                    PickerTarget::Entity(id) => Some(id),
                    _ => None,
                };
                let target_position = match mouse_target {
                    PickerTarget::Tile { x, y } => Some(TilePosition { x, y }),
                    _ => None,
                };
                // Clear buffered action immediately — sim thread handles resolution.
                self.client_state.follow_mut(client_state()).buffered_action = None;
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::ResolveSkillTarget {
                        target_entity,
                        target_position,
                    },
                ));
            }
            GameEvent::CancelSkillTarget => {
                if self
                    .client_state
                    .follow(client_state())
                    .buffered_action
                    .is_some_and(|ba| ba.is_skill_targeting())
                {
                    self.client_state.follow_mut(client_state()).buffered_action = None;
                }
            }
            GameEvent::AddFriend { character_name } => {
                if character_name.len() > 24 {
                    #[cfg(feature = "debug")]
                    print_debug!("[{}] friend name {} is too long", "error".red(), character_name.magenta());
                } else {
                    self.send_command(korangar_simulation::SimThreadCommand::Game(
                        korangar_simulation::GameCommand::AddFriend(character_name),
                    ));
                }
            }
            GameEvent::RemoveFriend { account_id, character_id } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::RemoveFriend { account_id, character_id },
                ));
            }
            GameEvent::RejectFriendRequest { account_id, character_id } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::RejectFriendRequest { account_id, character_id },
                ));
                self.interface_effects
                    .push(InterfaceEffect::CloseWindowClass(WindowClass::FriendRequest));
            }
            GameEvent::AcceptFriendRequest { account_id, character_id } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::AcceptFriendRequest { account_id, character_id },
                ));
                self.interface_effects
                    .push(InterfaceEffect::CloseWindowClass(WindowClass::FriendRequest));
            }
            GameEvent::BuyItems { items } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::PurchaseItems(items),
                ));
            }
            GameEvent::CloseShop => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(korangar_simulation::GameCommand::CloseShop));

                self.client_state.follow_mut(client_state()).clear_shop_carts();

                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Buy));
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::BuyCart));
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Sell));
                self.interface_effects
                    .push(InterfaceEffect::CloseWindowClass(WindowClass::SellCart));
            }
            GameEvent::BuyOrSell { shop_id, buy_or_sell } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::SelectBuyOrSell { shop_id, buy_or_sell },
                ));
                self.interface_effects
                    .push(InterfaceEffect::CloseWindowClass(WindowClass::BuyOrSell));
            }
            GameEvent::SellItems { items } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::SellItems(items),
                ));
            }
            GameEvent::StatUp { stat_type } => {
                self.send_command(korangar_simulation::SimThreadCommand::Game(
                    korangar_simulation::GameCommand::RequestStatUp(stat_type),
                ));
            }
            GameEvent::DistributePointsForSkill { skill_id } => {
                if let Some(available_skill_points) = self.client_state.try_follow(this_player().skill_points()).copied() {
                    let job_id = self.client_state.follow(this_entity().manually_asserted()).get_job_id();
                    let pending_skill_points = self
                        .client_state
                        .follow(client_state().skill_tree_window().pending_skill_points())
                        .len();
                    let available_skill_points = (available_skill_points as usize).saturating_sub(pending_skill_points);

                    let skill_information = self.library.get::<SkillListInformation>(skill_id);
                    let learned_skills = self.client_state.follow(client_state()).skill_tree.skills();

                    let mut new_skill_points = self
                        .client_state
                        .follow(client_state().skill_tree_window().pending_skill_points())
                        .clone();

                    let current_skill_level = learned_skills
                        .iter()
                        .find(|skill| skill.skill_id == skill_id)
                        .map(|skill| skill.skill_level.0)
                        .unwrap_or_default()
                        + new_skill_points
                            .iter()
                            .filter(|pending_skill_level| **pending_skill_level == skill_id)
                            .count() as u16;

                    // If the skill is already at max level we don't do anything
                    if current_skill_level < skill_information.maximum_level.0 {
                        let target_skill_level = SkillLevel(current_skill_level + 1);

                        bring_skill_to_level(
                            &mut new_skill_points,
                            &self.library,
                            learned_skills,
                            job_id,
                            skill_id,
                            target_skill_level,
                            available_skill_points,
                        );

                        *self
                            .client_state
                            .follow_mut(client_state().skill_tree_window().pending_skill_points()) = new_skill_points;
                    }
                }
            }
            GameEvent::LevelUpSkills { skill_ids } => {
                for skill_id in skill_ids {
                    self.send_command(korangar_simulation::SimThreadCommand::Game(
                        korangar_simulation::GameCommand::LevelUpSkill(skill_id),
                    ));
                }
            }
        }
    }
}
