use super::*;

impl Client {
    /// Reactive entity sync: read entity_states from shared state and
    /// create/update/remove rendering entities as needed.
    pub(crate) fn sync_entities(
        &mut self,
        sim_entity_states: &Option<Vec<korangar_simulation::SimEntityState>>,
        sim_entity_states_generation: u64,
        sim_ready: bool,
        client_tick: ClientTick,
        delta_time: f64,
    ) {
        // Collect job changes that need skill tree reload (deferred to avoid borrow conflict).
        let mut player_job_changed: Option<korangar_simulation::JobId> = None;

        if let Some(sim_entity_states) = sim_entity_states {
        if sim_ready && !sim_entity_states.is_empty() {
            let client = self.client_state.follow_mut(client_state());
            let player_entity_id = client.entities.first().map(|e| e.get_entity_id());

            for sim_entity in sim_entity_states {
                // Check if we already have a rendering entity for this ID.
                let existing = client.entities.iter_mut().find(|e| e.get_entity_id() == sim_entity.entity_id);

                if let Some(entity) = existing {
                    // Update existing entity.
                    entity.apply_sim_result(sim_entity, client_tick, delta_time);

                    // Detect job_id / head changes for model/animation reload.
                    let prev = self.entity_appearance.get(&sim_entity.entity_id).copied();
                    let current = (sim_entity.job_id, sim_entity.head);
                    if let Some((prev_job, prev_head)) = prev {
                        if prev_job != sim_entity.job_id {
                            // Job changed: reload animation.
                            entity.set_job(&self.library, sim_entity.job_id);

                            if let Some(animation_data) = self.async_loader.request_animation_data_load(
                                entity.get_entity_id(),
                                entity.get_entity_type(),
                                entity.get_entity_part_files(&self.library),
                            ) {
                                entity.set_animation_data(animation_data);
                            }

                            // If this is the player, defer skill tree reload.
                            if player_entity_id == Some(sim_entity.entity_id) {
                                player_job_changed = Some(sim_entity.job_id);
                            }
                        } else if prev_head != sim_entity.head {
                            // Head changed: reload animation.
                            entity.set_hair(sim_entity.head as usize);

                            if let Some(animation_data) = self.async_loader.request_animation_data_load(
                                entity.get_entity_id(),
                                entity.get_entity_type(),
                                entity.get_entity_part_files(&self.library),
                            ) {
                                entity.set_animation_data(animation_data);
                            }
                        }
                    }
                    self.entity_appearance.insert(sim_entity.entity_id, current);

                    // Update details if changed.
                    if let Some(name) = &sim_entity.details {
                        if entity.get_details() != Some(name) {
                            entity.set_details(name.clone());
                        }
                    }

                    // Update health.
                    entity.update_health(sim_entity.health_points as usize, sim_entity.maximum_health_points as usize);
                } else {
                    // New entity -- create rendering entity from sim state.
                    if let Some(collision) = self.map_collision_data.as_ref() {
                        let entity_data = korangar_simulation::EntityData {
                            entity_id: sim_entity.entity_id,
                            movement_speed: sim_entity.movement_speed as u16,
                            job_id: sim_entity.job_id,
                            head: sim_entity.head,
                            position: korangar_simulation::WorldPosition {
                                x: sim_entity.tile_position.x,
                                y: sim_entity.tile_position.y,
                                direction: sim_entity.direction,
                            },
                            destination: None,
                            health_points: sim_entity.health_points as i32,
                            maximum_health_points: sim_entity.maximum_health_points as i32,
                            head_direction: 0,
                            sex: sim_entity.sex,
                        };

                        if let Some(npc) = Npc::new(
                            &self.library,
                            |pos| collision.get_world_position(pos),
                            entity_data,
                            client_tick,
                        ) {
                            let mut npc = Entity::Npc(npc);

                            let entity_id = npc.get_entity_id();
                            let entity_type = npc.get_entity_type();
                            let entity_part_files = npc.get_entity_part_files(&self.library);

                            if let Some(animation_data) =
                                self.async_loader
                                    .request_animation_data_load(entity_id, entity_type, entity_part_files)
                            {
                                npc.set_animation_data(animation_data);
                            }

                            if let Some(name) = &sim_entity.details {
                                npc.set_details(name.clone());
                            }

                            client.replace_or_add_entity(npc, client_tick);

                            // Store initial appearance for change detection.
                            self.entity_appearance.insert(sim_entity.entity_id, (sim_entity.job_id, sim_entity.head));
                        }
                    }
                }
            }
        }
        }

        // Update entity_states generation counter after processing.
        if sim_entity_states.is_some() {
            self.generations.entity_states = sim_entity_states_generation;
        }

        // Deferred skill tree reload after entity sync (avoids borrow conflict).
        if let Some(job_id) = player_job_changed {
            let layout = self.async_loader.request_skill_tree_layout_load(job_id, client_tick);
            *self.client_state.follow_mut(client_state().skill_tree_window().selected_tab()) = layout.tabs.len().saturating_sub(1);
            self.client_state.follow_mut(client_state()).skill_tree.set_layout(layout);
            self.client_state
                .follow_mut(client_state().skill_tree_window().chosen_skill_level())
                .clear();
        }
    }

    pub(crate) fn update_entities(
        &mut self,
        currently_playing: bool,
        #[cfg(feature = "debug")] render_options: &RenderOptions,
        client_tick: ClientTick,
    ) {
        let current_camera: &(dyn Camera + Send + Sync) = match currently_playing {
            #[cfg(feature = "debug")]
            _ if render_options.use_debug_camera => &self.debug_camera,
            true => &self.player_camera,
            false => &self.start_camera,
        };

        // Phase 1: Animation and fade updates (main thread only).
        // Movement interpolation is handled by the simulation thread.
        // Positions have already been applied from sim_output above.
        {
            let client = self.client_state.follow_mut(client_state());

            client.entities.iter_mut().for_each(|entity| entity.update_animation_and_fade(client_tick));
            client.dead_entities.iter_mut().for_each(|entity| entity.update_animation_and_fade(client_tick));
            client.process_dead_entity_fades(client_tick);
            client.cleanup_faded(client_tick);
        }

        // Phase 2: Interface updates (need camera + audio).
        // These stay on the main thread.
        {
            let client = self.client_state.follow_mut(client_state());

            client.entities.iter_mut().for_each(|entity| {
                entity.update_interface(&self.audio_engine, current_camera, client_tick);
            });
            client.dead_entities.iter_mut().for_each(|entity| {
                entity.update_interface(&self.audio_engine, current_camera, client_tick);
            });
        }

        // Buffered actions (attack/pickup after walk) are handled entirely
        // by the sim thread. It detects when the player stops moving and
        // executes the buffered action directly.
    }
}
