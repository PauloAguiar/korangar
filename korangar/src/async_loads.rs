use super::*;

impl Client {
    /// Handle completed async loads (map loading, animation data, sprites,
    /// etc.).
    pub(crate) fn process_async_loads(&mut self, client_tick: ClientTick) {
        for completed in self.async_loader.take_completed() {
            match completed {
                (LoaderId::AnimationData(entity_id), LoadableResource::AnimationData(animation_data)) => {
                    if let Some(entity) = self
                        .client_state
                        .follow_mut(client_state())
                        .entities
                        .iter_mut()
                        .find(|entity| entity.get_entity_id() == entity_id)
                    {
                        entity.set_animation_data(animation_data);
                    } else if let Some(entity) = self
                        .client_state
                        .follow_mut(client_state())
                        .dead_entities
                        .iter_mut()
                        .find(|entity| entity.get_entity_id() == entity_id)
                    {
                        entity.set_animation_data(animation_data);
                    } else if let Some(item) = self
                        .client_state
                        .follow_mut(client_state())
                        .ground_items
                        .iter_mut()
                        .find(|item| item.get_entity_id() == entity_id)
                    {
                        item.set_animation_data(animation_data);
                    }
                }
                (LoaderId::ItemSprite(item_id), LoadableResource::ItemSprite { texture }) => {
                    self.client_state
                        .follow_mut(client_state())
                        .shop_items
                        .iter_mut()
                        .filter(|item| item.item_id == item_id)
                        .for_each(|item| item.metadata.texture = Some(texture.clone()));

                    self.client_state
                        .follow_mut(client_state())
                        .inventory
                        .update_item_sprite(item_id, texture);
                }
                (LoaderId::Map(..), LoadableResource::Map { map, position }) => {
                    match self.client_state.try_follow(this_player()).is_none() {
                        true => {
                            // Load of main menu map
                            let cd = Arc::new(map.extract_collision_data());
                            self.sim_thread
                                .send(korangar_simulation::SimThreadCommand::SetCollisionData(cd.clone()));
                            self.map_collision_data = Some(cd);
                            let map = self.map.insert(map);

                            map.set_ambient_sound_sources(&self.audio_engine);
                            self.audio_engine.play_background_music_track(DEFAULT_BACKGROUND_MUSIC);

                            self.interface_effects.push(InterfaceEffect::OpenCharacterSelectionWindow);

                            self.start_camera.set_focus_point(START_CAMERA_FOCUS_POINT);
                            self.directional_shadow_camera.set_level_bound(map.get_level_bound());
                            self.sim_thread.send(korangar_simulation::SimThreadCommand::MapReady);
                        }
                        false => {
                            // Normal map switch
                            let cd = Arc::new(map.extract_collision_data());
                            self.sim_thread
                                .send(korangar_simulation::SimThreadCommand::SetCollisionData(cd.clone()));
                            self.map_collision_data = Some(cd);
                            let map = self.map.insert(map);

                            map.set_ambient_sound_sources(&self.audio_engine);
                            self.audio_engine.play_background_music_track(map.background_music_track_name());

                            if let Some(position) = position {
                                // `manually_asserted` is safe because we are in the branch where `this_player`
                                // is not `None`.
                                let player = self.client_state.follow_mut(this_entity().manually_asserted());

                                player.set_position(map, position, client_tick);
                                self.player_camera.set_focus_point(player.get_position());
                            }

                            self.directional_shadow_camera.set_level_bound(map.get_level_bound());
                            // Signal the sim thread that map data is current.
                            // This is sent AFTER SetCollisionData and SetPlayerEntity,
                            // so the sim thread processes them first (commands are sequential).
                            // The sim thread sends MapLoaded + RequestClientTick to the
                            // server automatically when it processes MapReady.
                            self.sim_thread.send(korangar_simulation::SimThreadCommand::MapReady);
                        }
                    }
                }
                (LoaderId::SkillSprite(skill_id), LoadableResource::SkillSprite { sprite }) => {
                    self.client_state
                        .follow_mut(client_state())
                        .hotbar
                        .slots_mut()
                        .iter_mut()
                        .filter_map(|slot| slot.as_mut())
                        .filter_map(|content| match content {
                            HotbarSlotContent::Skill(skill) => Some(skill),
                            _ => None,
                        })
                        .filter(|skill| skill.skill_id == skill_id)
                        .for_each(|skill| {
                            skill.sprite = Some(sprite.clone());
                        });

                    if let Some(skill) = self
                        .client_state
                        .follow_mut(client_state())
                        .skill_tree
                        .layout_mut()
                        .tabs
                        .iter_mut()
                        .flat_map(|tab| tab.skills.values_mut())
                        .find(|skill| skill.skill_id == skill_id)
                    {
                        skill.sprite = Some(sprite);
                    }
                }
                (LoaderId::SkillActions(skill_id), LoadableResource::SkillActions { actions }) => {
                    self.client_state
                        .follow_mut(client_state())
                        .hotbar
                        .slots_mut()
                        .iter_mut()
                        .filter_map(|slot| slot.as_mut())
                        .filter_map(|content| match content {
                            HotbarSlotContent::Skill(skill) => Some(skill),
                            _ => None,
                        })
                        .filter(|skill| skill.skill_id == skill_id)
                        .for_each(|skill| {
                            skill.actions = Some(actions.clone());
                        });

                    if let Some(skill) = self
                        .client_state
                        .follow_mut(client_state())
                        .skill_tree
                        .layout_mut()
                        .tabs
                        .iter_mut()
                        .flat_map(|tab| tab.skills.values_mut())
                        .find(|skill| skill.skill_id == skill_id)
                    {
                        skill.actions = Some(actions);
                    }
                }
                _ => {}
            }
        }
    }
}
