use super::*;

impl Client {
    pub(crate) fn process_sim_event(&mut self, effect: korangar_simulation::SimEvent, client_tick: ClientTick) {
        use korangar_simulation::SimEvent;

        match effect {
            SimEvent::EntityDisappearing { entity_id, reason } => {
                let client = self.client_state.follow_mut(client_state());
                match reason {
                    korangar_simulation::DisappearanceState::Died => {
                        let player_died = client.handle_entity_death(entity_id, client_tick);
                        if player_died.is_some() {
                            self.interface_effects.push(InterfaceEffect::OpenRespawnWindow);
                        }
                    }
                    korangar_simulation::DisappearanceState::Vanished => {
                        client.handle_entity_disappear(entity_id, korangar_simulation::DisappearanceReason::OutOfSight, client_tick);
                    }
                }
            }
            SimEvent::EntityPickingUpItem { entity_id, item_position } => {
                let client = self.client_state.follow_mut(client_state());
                if let Some(entity) = client.entities.iter_mut().find(|e| e.get_entity_id() == entity_id) {
                    entity.rotate_towards(item_position);
                    entity.set_pickup(client_tick);
                }
            }
            SimEvent::DamageEffect {
                source_entity_id,
                destination_entity_id,
                damage_amount,
                attack_duration,
                is_critical,
            } => {
                // Gameplay: rotate source entity and set attack animation.
                let target_world_position = self.client_state.follow_mut(client_state()).handle_damage_effect(
                    source_entity_id,
                    destination_entity_id,
                    attack_duration,
                    is_critical,
                    client_tick,
                );

                // Interface: spawn damage/miss particle at target position.
                let particle_position =
                    target_world_position.or_else(|| self.client_state.try_follow(this_entity()).map(|e| e.get_position()));

                if let Some(position) = particle_position {
                    let particle: Box<dyn Particle + Send + Sync> = match damage_amount {
                        Some(amount) => Box::new(DamageNumber::new(position, amount.to_string(), is_critical)),
                        None => Box::new(Miss::new(position)),
                    };

                    self.particle_holder.spawn_particle(particle);
                }
            }
            SimEvent::HealEffect { entity_id, heal_amount } => {
                if let Some(position) = self.client_state.follow(client_state()).get_entity_position(entity_id) {
                    self.particle_holder
                        .spawn_particle(Box::new(HealNumber::new(position, heal_amount.to_string())));
                }
            }
            SimEvent::AddQuestEffect { quest_effect } => {
                if let Some(collision) = self.map_collision_data.as_ref() {
                    let collision = collision.clone();
                    self.particle_holder
                        .add_quest_icon(&self.texture_loader, move |pos| collision.get_world_position(pos), quest_effect);
                }
            }
            SimEvent::RemoveQuestEffect { entity_id } => self.particle_holder.remove_quest_icon(entity_id),
            SimEvent::ItemObtained {
                item_id,
                quantity,
                is_identified,
            } => {
                let name = self.library.get::<ItemName>(ItemNameKey { item_id, is_identified }).to_string();
                let message = format!("You got {name} ({quantity}).");
                self.client_state
                    .follow_mut(client_state())
                    .add_chat_message(message, MessageColor::Information);
            }
            SimEvent::VisualEffect { effect_path, entity_id } => {
                let effect = self.effect_loader.get_or_load(effect_path, &self.texture_loader).unwrap();
                let frame_timer = effect.new_frame_timer();

                self.effect_holder.add_effect(Box::new(EffectWithLight::new(
                    effect,
                    frame_timer,
                    EffectCenter::Entity(entity_id, Point3::new(0.0, 0.0, 0.0)),
                    Vector3::new(0.0, 9.0, 0.0),
                    // FIX: The point light id needs to be unique.
                    // The point light manager uses the id to decide which point light
                    // renders with a shadow. Having duplicate ids might cause some
                    // visual artifacts, such as flickering, as the point lights switch
                    // between shadows and no shadows.
                    PointLightId::new(entity_id.0),
                    Vector3::new(0.0, 12.0, 0.0),
                    Color::WHITE,
                    50.0,
                    false,
                )));
            }
            SimEvent::AddSkillUnit {
                entity_id,
                unit_id,
                position: tile_position,
            } => {
                let Some(collision) = self.map_collision_data.as_ref() else {
                    return;
                };

                let Some(world_position) = collision.get_world_position(tile_position) else {
                    #[cfg(feature = "debug")]
                    print_debug!("[{}] entity with id {:?} is out of map bounds", "error".red(), entity_id);
                    return;
                };

                // UnitId starts at 0x7E (Safetywall). The Rust discriminant via `as u32`
                // gives the variant index (0, 1, 2...), so we add 0x7E to get the packet value.
                let unit_id_numeric = unit_id as u32 + 0x7E;
                #[cfg(feature = "debug")]
                print_debug!("[{}] AddSkillUnit: unit_id={:?} numeric=0x{:X} ({})", "info".cyan(), unit_id, unit_id_numeric, unit_id_numeric);
                let effect_def = self.library.get::<SkillEffectDef>(unit_id_numeric);
                let quality_index = self
                    .client_state
                    .follow(client_state().graphics_settings().effect_quality())
                    .as_level_index();
                let layers = &effect_def.levels[quality_index];

                if layers.is_empty() {
                    return;
                }

                // Collect all unique tile offsets from decal patterns.
                use korangar_simulation::collision::GAT_TILE_SIZE;
                const OFFSET: f32 = 0.5;
                let mut tile_corners = Vec::new();
                for layer in layers {
                    // GroundGlow always uses single tile {0,0} (server sends one event per tile).
                    if matches!(layer, EffectLayerDef::GroundGlow { .. }) {
                        let offset_pos = tile_position;
                        if let Some(corners) = collision.get_tile_corners(offset_pos) {
                            let bx = offset_pos.x as f32 * GAT_TILE_SIZE;
                            let by = offset_pos.y as f32 * GAT_TILE_SIZE;
                            tile_corners.push(TileCorners {
                                upper_left: Point3::new(bx, corners[0] + OFFSET, by),
                                upper_right: Point3::new(bx + GAT_TILE_SIZE, corners[1] + OFFSET, by),
                                lower_left: Point3::new(bx, corners[2] + OFFSET, by + GAT_TILE_SIZE),
                                lower_right: Point3::new(bx + GAT_TILE_SIZE, corners[3] + OFFSET, by + GAT_TILE_SIZE),
                            });
                        }
                        continue;
                    }
                    if let EffectLayerDef::GroundDecal { pattern, .. } = layer {
                        for &(dx, dy) in pattern {
                            let tile_x = tile_position.x as i32 + dx;
                            let tile_y = tile_position.y as i32 + dy;
                            if tile_x < 0 || tile_y < 0 {
                                continue;
                            }
                            let offset_pos = TilePosition {
                                x: tile_x as u16,
                                y: tile_y as u16,
                            };
                            if let Some(corners) = collision.get_tile_corners(offset_pos) {
                                let bx = offset_pos.x as f32 * GAT_TILE_SIZE;
                                let by = offset_pos.y as f32 * GAT_TILE_SIZE;
                                tile_corners.push(TileCorners {
                                    upper_left: Point3::new(bx, corners[0] + OFFSET, by),
                                    upper_right: Point3::new(bx + GAT_TILE_SIZE, corners[1] + OFFSET, by),
                                    lower_left: Point3::new(bx, corners[2] + OFFSET, by + GAT_TILE_SIZE),
                                    lower_right: Point3::new(bx + GAT_TILE_SIZE, corners[3] + OFFSET, by + GAT_TILE_SIZE),
                                });
                            }
                        }
                    }
                }

                // If layers contain a legacy STR effect, load it.
                let (_, _, legacy_str_info) = classify_layers(layers);
                let legacy_effect = legacy_str_info.and_then(|(file, repeating)| {
                    let effect = self.effect_loader.get_or_load(&file, &self.texture_loader).ok()?;
                    let frame_timer = effect.new_frame_timer();
                    Some((effect, frame_timer, repeating))
                });

                let composed = ComposedEffect::new(
                    layers,
                    EffectCenter::Position(world_position),
                    PointLightId::new(unit_id_numeric),
                    tile_corners,
                    legacy_effect,
                );

                self.effect_holder.add_unit(Box::new(composed), entity_id);
            }
            SimEvent::RemoveSkillUnit { entity_id } => {
                self.effect_holder.remove_unit(entity_id);
            }

            // ── Domain events ────────────────────────────────────
            SimEvent::DialogUpdated => {
                self.interface_effects.push(InterfaceEffect::OpenDialogWindow);
            }
            SimEvent::DialogDismissed => {
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Dialog));
            }
            SimEvent::ShopBuyOrSellOffered { shop_id } => {
                self.interface_effects.push(InterfaceEffect::OpenBuyOrSellWindow(shop_id));
            }
            SimEvent::ShopBuyingStarted => {
                self.interface_effects.push(InterfaceEffect::OpenBuyWindow);
                self.interface_effects.push(InterfaceEffect::OpenBuyCartWindow);
            }
            SimEvent::ShopSellingStarted => {
                self.interface_effects.push(InterfaceEffect::OpenSellWindow);
                self.interface_effects.push(InterfaceEffect::OpenSellCartWindow);
            }
            SimEvent::ShopBuyingCompleted => {
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Buy));
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::BuyCart));
            }
            SimEvent::ShopSellingCompleted => {
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Sell));
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::SellCart));
            }
            SimEvent::ErrorOccurred { message } => {
                self.interface_effects.push(InterfaceEffect::ShowError(message));
            }
            SimEvent::PlayerResurrected => {
                self.interface_effects.push(InterfaceEffect::CloseWindowClass(WindowClass::Respawn));
            }
            SimEvent::FriendRequestReceived { friend } => {
                self.interface_effects.push(InterfaceEffect::OpenFriendRequestWindow(friend));
            }
            SimEvent::SkillTargetingRequested { request } => {
                use korangar_simulation::SkillTargetingRequest;
                self.client_state.follow_mut(client_state()).buffered_action = Some(match request {
                    SkillTargetingRequest::Entity {
                        skill_id,
                        skill_level,
                        fallback_self_cast,
                    } => BufferedAction::SkillTargetEntity {
                        skill_id,
                        skill_level,
                        fallback_self_cast,
                    },
                    SkillTargetingRequest::Ground { skill_id, skill_level } => BufferedAction::SkillTargetGround { skill_id, skill_level },
                });
            }
            SimEvent::SkillTargetingResolved => {
                self.client_state.follow_mut(client_state()).buffered_action = None;
            }

            SimEvent::EntityJobChanged { entity_id, job_id } => {
                let client = self.client_state.follow_mut(client_state());
                if let Some(entity) = client.entities.iter_mut().find(|e| e.get_entity_id() == entity_id) {
                    entity.set_job(&self.library, job_id);

                    if let Some(animation_data) = self.async_loader.request_animation_data_load(
                        entity.get_entity_id(),
                        entity.get_entity_type(),
                        entity.get_entity_part_files(&self.library),
                    ) {
                        entity.set_animation_data(animation_data);
                    }
                }

                // Reload skill tree layout if this is the player.
                if self.client_state.try_follow(this_entity()).map(|e| e.get_entity_id()) == Some(entity_id) {
                    let layout = self.async_loader.request_skill_tree_layout_load(job_id, client_tick);
                    *self.client_state.follow_mut(client_state().skill_tree_window().selected_tab()) = layout.tabs.len().saturating_sub(1);
                    self.client_state.follow_mut(client_state().skill_tree()).set_layout(layout);
                    self.client_state
                        .follow_mut(client_state().skill_tree_window().chosen_skill_level())
                        .clear();
                }
            }
            SimEvent::EntityHairChanged { entity_id, hair_id } => {
                let client = self.client_state.follow_mut(client_state());
                if let Some(entity) = client.entities.iter_mut().find(|e| e.get_entity_id() == entity_id) {
                    entity.set_hair(hair_id as usize);

                    if let Some(animation_data) = self.async_loader.request_animation_data_load(
                        entity.get_entity_id(),
                        entity.get_entity_type(),
                        entity.get_entity_part_files(&self.library),
                    ) {
                        entity.set_animation_data(animation_data);
                    }
                }
            }
            SimEvent::SkillVisualEffect { skill_id, entity_id, value } => {
                let effect_def = self.library.get::<SkillVisualEffectDef>(skill_id.0 as u32);
                let quality_index = self
                    .client_state
                    .follow(client_state().graphics_settings().effect_quality())
                    .as_level_index();
                let layers = &effect_def.levels[quality_index];

                // Find the entity position for particles.
                let entity_position = self
                    .client_state
                    .follow(client_state())
                    .entities
                    .iter()
                    .find(|e| e.get_entity_id() == entity_id)
                    .map(|e| e.get_position());

                for layer in layers {
                    match layer {
                        SkillVisualLayerDef::FloatingText { text, color, duration, font_size } => {
                            if let Some(position) = entity_position {
                                let offset_position = position + cgmath::Vector3::new(0.0, 10.0, 0.0);
                                self.particle_holder.spawn_particle(Box::new(
                                    BuffText::new(offset_position, text.clone(), *color, *duration, *font_size),
                                ));
                            }
                        }
                        SkillVisualLayerDef::FloatingValue { color, duration, font_size } => {
                            if let Some(position) = entity_position {
                                let offset_position = position + cgmath::Vector3::new(0.0, 10.0, 0.0);
                                self.particle_holder.spawn_particle(Box::new(
                                    BuffText::new(offset_position, value.to_string(), *color, *duration, *font_size),
                                ));
                            }
                        }
                        SkillVisualLayerDef::ColorFlash { color, duration } => {
                            if let Some(entity) = self
                                .client_state
                                .follow_mut(client_state())
                                .entities
                                .iter_mut()
                                .find(|e| e.get_entity_id() == entity_id)
                            {
                                entity.get_common_mut().color_flash = Some(ColorFlash {
                                    color: *color,
                                    started: std::time::Instant::now(),
                                    duration: *duration,
                                });
                            }
                        }
                        SkillVisualLayerDef::ScreenWiggle {
                            amplitude,
                            frequency,
                            duration,
                        } => {
                            if let Some(entity) = self
                                .client_state
                                .follow_mut(client_state())
                                .entities
                                .iter_mut()
                                .find(|e| e.get_entity_id() == entity_id)
                            {
                                entity.get_common_mut().screen_wiggle = Some(ScreenWiggle {
                                    amplitude: *amplitude,
                                    frequency: *frequency,
                                    started: std::time::Instant::now(),
                                    duration: *duration,
                                });
                            }
                        }
                        SkillVisualLayerDef::TexturedBillboard {
                            texture_path,
                            color,
                            width,
                            height,
                            offset_y,
                            rotation_speed,
                            scale_from,
                            scale_to,
                            duration,
                            easing,
                            fade_in,
                            fade_out,
                        } => {
                            use crate::loaders::ImageType;
                            use crate::world::timing::{EasingCurve, EffectTiming};

                            if let Ok(texture) = self.texture_loader.get_or_load(texture_path, ImageType::Color) {
                                let timing = EffectTiming {
                                    duration: *duration,
                                    fade_in: *fade_in,
                                    fade_out: *fade_out,
                                    easing: EasingCurve::from_str(easing),
                                    ..Default::default()
                                };
                                self.effect_holder.add_effect(Box::new(TexturedBillboardEffect::new(
                                    EffectCenter::Entity(entity_id, entity_position.unwrap_or(Point3::new(0.0, 0.0, 0.0))),
                                    texture,
                                    *color,
                                    *width,
                                    *height,
                                    *offset_y,
                                    *rotation_speed,
                                    *scale_from,
                                    *scale_to,
                                    timing,
                                )));
                            } else {
                                #[cfg(feature = "debug")]
                                print_debug!("[{}] failed to load billboard texture: {}", "warning".yellow(), texture_path);
                            }
                        }
                        SkillVisualLayerDef::VerticalBeam {
                            color,
                            radius,
                            height,
                            duration,
                        } => {
                            // Vertical beam: use a tall narrow dome.
                            let layers = vec![EffectLayerDef::Dome {
                                color: *color,
                                radius: *radius,
                                height: *height,
                            }];
                            let mut composed = ComposedEffect::new(
                                &layers,
                                EffectCenter::Entity(entity_id, Point3::new(0.0, 0.0, 0.0)),
                                PointLightId::new(entity_id.0.wrapping_add(3000)),
                                Vec::new(),
                                None,
                            );
                            composed.set_duration(*duration);
                            self.effect_holder.add_effect(Box::new(composed));
                        }
                        SkillVisualLayerDef::AuraRing {
                            color,
                            inner_radius,
                            outer_radius,
                            rotation_speed,
                            ring_opacity,
                            duration,
                        } => {
                            self.effect_holder.add_effect(Box::new(AuraRingEffect::new(
                                EffectCenter::Entity(entity_id, entity_position.unwrap_or(Point3::new(0.0, 0.0, 0.0))),
                                *color,
                                *inner_radius,
                                *outer_radius,
                                *rotation_speed,
                                *ring_opacity,
                                *duration,
                            )));
                        }
                        SkillVisualLayerDef::RisingShield {
                            color,
                            radius,
                            height,
                            rise_time,
                            duration,
                        } => {
                            self.effect_holder.add_effect(Box::new(RisingShieldEffect::new(
                                EffectCenter::Entity(entity_id, entity_position.unwrap_or(Point3::new(0.0, 0.0, 0.0))),
                                *color,
                                *radius,
                                *height,
                                *rise_time,
                                *duration,
                            )));
                        }
                        SkillVisualLayerDef::OrbitingSpheres {
                            color,
                            count,
                            orbit_radius,
                            sphere_radius,
                            height,
                            speed,
                            duration,
                        } => {
                            self.effect_holder.add_effect(Box::new(OrbitingSpheresEffect::new(
                                EffectCenter::Entity(entity_id, entity_position.unwrap_or(Point3::new(0.0, 0.0, 0.0))),
                                *color,
                                *count,
                                *orbit_radius,
                                *sphere_radius,
                                *height,
                                *speed,
                                *duration,
                            )));
                        }
                        SkillVisualLayerDef::EntityDome {
                            color,
                            radius,
                            height,
                            duration,
                        } => {
                            // Spawn a timed dome effect attached to the entity.
                            let layers = vec![EffectLayerDef::Dome {
                                color: *color,
                                radius: *radius,
                                height: *height,
                            }];
                            let mut composed = ComposedEffect::new(
                                &layers,
                                EffectCenter::Entity(entity_id, Point3::new(0.0, 0.0, 0.0)),
                                PointLightId::new(entity_id.0.wrapping_add(1000)),
                                Vec::new(),
                                None,
                            );
                            composed.set_duration(*duration);
                            self.effect_holder.add_effect(Box::new(composed));
                        }
                        SkillVisualLayerDef::LightPillar {
                            color,
                            height,
                            duration,
                        } => {
                            if let Some(pos) = entity_position {
                                // Create synthetic tile corners around the entity for glow walls.
                                let half = 2.5; // half tile size
                                let tile_corners = vec![TileCorners {
                                    upper_left: Point3::new(pos.x - half, pos.y, pos.z - half),
                                    upper_right: Point3::new(pos.x + half, pos.y, pos.z - half),
                                    lower_left: Point3::new(pos.x - half, pos.y, pos.z + half),
                                    lower_right: Point3::new(pos.x + half, pos.y, pos.z + half),
                                }];

                                let layers = vec![EffectLayerDef::GroundGlow {
                                    color: *color,
                                    tip_color: Color::rgba(
                                        (color.red + 0.3).min(1.0),
                                        (color.green + 0.3).min(1.0),
                                        (color.blue + 0.3).min(1.0),
                                        color.alpha,
                                    ),
                                    height: *height,
                                    opacity: 0.4,
                                    speed: 2.0,
                                }];
                                let mut composed = ComposedEffect::new(
                                    &layers,
                                    EffectCenter::Entity(entity_id, Point3::new(0.0, 0.0, 0.0)),
                                    PointLightId::new(entity_id.0.wrapping_add(2000)),
                                    tile_corners,
                                    None,
                                );
                                composed.set_duration(*duration);
                                self.effect_holder.add_effect(Box::new(composed));
                            }
                        }
                    }
                }
            }
        }
    }

    #[cfg(feature = "debug")]
    pub(crate) fn update_combat_stat(cached: &mut Vec<(String, String)>, stat_type: &korangar_simulation::StatType) {
        use korangar_simulation::StatType;

        let (name, value) = match stat_type {
            StatType::Attack1(v) => ("ATK Min", format!("{v}")),
            StatType::Attack2(v) => ("ATK Max", format!("{v}")),
            StatType::MagicAttack1(v) => ("MATK Min", format!("{v}")),
            StatType::MagicAttack2(v) => ("MATK Max", format!("{v}")),
            StatType::Defense1(v) => ("DEF", format!("{v}")),
            StatType::Defense2(v) => ("DEF Bonus", format!("{v}")),
            StatType::MagicDefense1(v) => ("MDEF", format!("{v}")),
            StatType::MagicDefense2(v) => ("MDEF Bonus", format!("{v}")),
            StatType::Hit(v) => ("HIT", format!("{v}")),
            StatType::Flee1(v) => ("FLEE", format!("{v}")),
            StatType::Flee2(v) => ("Perfect Dodge", format!("{v}")),
            StatType::Critical(v) => ("CRIT", format!("{v}")),
            StatType::Zeny(v) => ("Zeny", format!("{v}")),
            StatType::Weight(v) => ("Weight", format!("{v}")),
            StatType::MaximumWeight(v) => ("Max Weight", format!("{v}")),
            StatType::BaseExperience(v) => ("Base EXP", format!("{v}")),
            StatType::JobExperience(v) => ("Job EXP", format!("{v}")),
            StatType::NextBaseExperience(v) => ("Next Base EXP", format!("{v}")),
            StatType::NextJobExperience(v) => ("Next Job EXP", format!("{v}")),
            StatType::Karma(v) => ("Karma", format!("{v}")),
            StatType::Manner(v) => ("Manner", format!("{v}")),
            StatType::PhysicalAttack(v) => ("Physical ATK", format!("{v}")),
            StatType::SpellMagicAttack(v) => ("Spell MATK", format!("{v}")),
            StatType::Resistance(v) => ("Resistance", format!("{v}")),
            StatType::MagicResistance(v) => ("Magic Resistance", format!("{v}")),
            StatType::CriticalDamageRate(v) => ("Crit Damage Rate", format!("{v}")),
            _ => return, // Stats handled by Player::update_stat
        };

        if let Some(entry) = cached.iter_mut().find(|(n, _)| n == name) {
            entry.1 = value;
        } else {
            cached.push((name.to_owned(), value));
        }
    }
}
