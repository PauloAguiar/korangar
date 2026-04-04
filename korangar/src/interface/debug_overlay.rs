use std::num::NonZeroU32;

use korangar_debug::overlay::egui;
use ragnarok_formats::map::TileFlags;
use korangar_simulation::{EntityId, SimPerformanceMetrics, TilePosition};

use crate::graphics::{Color, PARTITION_COUNT, RenderOptions};
use crate::world::Map;

/// Snapshot of player action state for the debug overlay.
pub struct PlayerActionInfo {
    // Rendering sprite state
    pub animation_action: &'static str,
    pub animation_progress: Option<f32>,
    pub animation_looping: bool,

    // Sim thread state
    pub sim_idle: bool,
    pub sim_moving: bool,
    pub sim_tile: (u16, u16),
    pub sim_world_pos: (f32, f32, f32),
    pub sim_direction: String,
    pub sim_movement_speed: usize,
    pub sim_picking_up: Option<(u16, u16)>,

    // Buffered action
    pub buffered_target: Option<EntityId>,

    // Main thread entity state
    pub entity_direction: String,
    pub health: (usize, usize),
}

/// Tracks recent state changes with timestamps for hysteresis display.
pub struct ActionHistory {
    entries: Vec<(std::time::Instant, String)>,
    last_animation: String,
    last_sim_status: String,
    max_entries: usize,
}

impl ActionHistory {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            last_animation: String::new(),
            last_sim_status: String::new(),
            max_entries: 30,
        }
    }

    /// Update with current state. Records changes with timestamp.
    pub fn update(&mut self, info: &PlayerActionInfo) {
        let now = std::time::Instant::now();

        if info.animation_action != self.last_animation {
            self.entries.push((now, format!("Anim: {} → {}", self.last_animation, info.animation_action)));
            self.last_animation = info.animation_action.to_string();
        }

        let sim_status = if info.sim_moving { "Moving" } else if info.sim_idle { "Idle" } else { "?" };
        if sim_status != self.last_sim_status {
            self.entries.push((now, format!("Sim:  {} → {}", self.last_sim_status, sim_status)));
            self.last_sim_status = sim_status.to_string();
        }

        // Trim old entries.
        if self.entries.len() > self.max_entries {
            self.entries.drain(..self.entries.len() - self.max_entries);
        }
    }
}

pub fn render_options_section(ui: &mut egui::Ui, options: &mut RenderOptions) {
    egui::CollapsingHeader::new("Render Options")
        .default_open(false)
        .show(ui, |ui| {
            egui::CollapsingHeader::new("General")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.use_debug_camera, "Debug camera");
                    if options.use_debug_camera {
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            if ui.small_button("Reset to Player").on_hover_text("Snap debug camera to the player camera position").clicked() {
                                ui.data_mut(|d| d.insert_temp(egui::Id::new("camera_cmd"), "reset_to_player".to_owned()));
                            }
                            if ui.small_button("Top-down Map").on_hover_text("Center camera above the map, looking straight down").clicked() {
                                ui.data_mut(|d| d.insert_temp(egui::Id::new("camera_cmd"), "center_on_map".to_owned()));
                            }
                        });
                    }
                    ui.checkbox(&mut options.show_frames_per_second, "Show FPS");
                    ui.checkbox(&mut options.show_wireframe, "Wireframe");
                    ui.checkbox(&mut options.frustum_culling, "Frustum culling");
                    ui.checkbox(&mut options.show_bounding_boxes, "Bounding boxes");
                    ui.checkbox(&mut options.show_entities_debug, "Entities debug");
                    ui.checkbox(&mut options.show_entities_paper, "Entities paper");
                });

            egui::CollapsingHeader::new("World")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.show_map, "Map");
                    ui.checkbox(&mut options.show_objects, "Objects");
                    ui.checkbox(&mut options.show_entities, "Entities");
                    ui.checkbox(&mut options.show_ground_items, "Ground items");
                    ui.checkbox(&mut options.show_water, "Water");
                    ui.checkbox(&mut options.show_indicators, "Indicators");
                });

            egui::CollapsingHeader::new("Lighting")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.enable_ambient_lighting, "Ambient");
                    ui.checkbox(&mut options.enable_directional_lighting, "Directional");
                    ui.checkbox(&mut options.enable_point_lights, "Point lights");
                    ui.checkbox(&mut options.enable_particle_lighting, "Particle lighting");
                });

            egui::CollapsingHeader::new("Markers")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.show_object_markers, "Objects");
                    ui.checkbox(&mut options.show_light_markers, "Lights");
                    ui.checkbox(&mut options.show_sound_markers, "Sounds");
                    ui.checkbox(&mut options.show_effect_markers, "Effects");
                    ui.checkbox(&mut options.show_particle_markers, "Particles");
                    ui.checkbox(&mut options.show_entity_markers, "Entities");
                    ui.checkbox(&mut options.show_shadow_markers, "Shadows");
                });

            egui::CollapsingHeader::new("Grid")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.show_map_tiles, "Map tiles");
                    ui.checkbox(&mut options.show_pathing, "Pathing");
                });

            egui::CollapsingHeader::new("Interface")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.show_rectangle_instructions, "Rectangle instructions");
                    ui.checkbox(&mut options.show_glyph_instructions, "Glyph instructions");
                    ui.checkbox(&mut options.show_sprite_instructions, "Sprite instructions");
                    ui.checkbox(&mut options.show_sdf_instructions, "SDF instructions");
                });

            egui::CollapsingHeader::new("Buffers")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.show_picker_buffer, "Picker");

                    render_shadow_map_selector(
                        ui,
                        "Directional shadow",
                        &mut options.show_directional_shadow_map,
                        PARTITION_COUNT as u32,
                    );
                    render_shadow_map_selector(ui, "Point shadow", &mut options.show_point_shadow_map, 6);

                    ui.checkbox(&mut options.show_light_culling_count_buffer, "Light cull count");
                    ui.checkbox(&mut options.show_sdsm_partitions, "SDSM partitions");
                    ui.checkbox(&mut options.show_font_map, "Font map");
                });
        });
}

/// Summary of an entity for the debug entity list.
pub struct EntityInfo {
    pub entity_id: u32,
    pub entity_type: String,
    pub job_id: u32,
    pub name: String,
    pub tile_x: u16,
    pub tile_y: u16,
    pub world_pos: [f32; 3],
    pub hp: usize,
    pub max_hp: usize,
    pub move_speed: usize,
    pub scale: f32,
    pub is_dead: bool,
}

/// Returns an optional (map_name, TilePosition) warp request from right-clicking the tile grid.
pub fn render_map_details_window(
    ctx: &egui::Context,
    open: &mut bool,
    map: &mut Map,
    map_name: &str,
    entities: &[EntityInfo],
) -> Option<(String, TilePosition)> {
    let mut warp_request = None;

    egui::Window::new("Map Viewer")
        .open(open)
        .default_width(500.0)
        .default_height(600.0)
        .resizable(true)
        .constrain(false)
        .vscroll(true)
        .show(ctx, |ui| {
            let (width, height) = map.map_dimensions();
            let id = egui::Id::new(MAP_EDITOR_ID);

            // Header
            ui.horizontal(|ui| {
                ui.strong(map_name);
                ui.separator();
                ui.label(format!("{width}x{height} tiles"));
            });

            // Toolbar: Lighting / Water buttons
            ui.horizontal(|ui| {
                let lit_selected = is_selected(ui, "lighting", 0);
                if ui.selectable_label(lit_selected, "Lighting").clicked() {
                    if lit_selected {
                        ui.data_mut(|d| d.remove_temp::<(String, u32)>(id.with("selected")));
                    } else {
                        select_resource(ui, "lighting", 0);
                    }
                }
                if map.water_plane_mut().is_some() {
                    let water_selected = is_selected(ui, "water", 0);
                    if ui.selectable_label(water_selected, "Water").clicked() {
                        if water_selected {
                            ui.data_mut(|d| d.remove_temp::<(String, u32)>(id.with("selected")));
                        } else {
                            select_resource(ui, "water", 0);
                        }
                    }
                }
            });

            ui.separator();

            // Tile minimap with zoom/pan
            let (warp, bounds) = render_minimap_viewport(ui, map, map_name, width, height, entities);
            warp_request = warp;

            ui.separator();

            // Search filter
            let mut search = ui.data_mut(|d| d.get_temp::<String>(id.with("search")).unwrap_or_default());
            ui.horizontal(|ui| {
                ui.label("Filter:");
                ui.add(egui::TextEdit::singleline(&mut search).desired_width(ui.available_width()));
            });
            let search_lower = search.to_lowercase();
            ui.data_mut(|d| d.insert_temp(id.with("search"), search));

            // Resource lists — compact selectable rows, no inline expansion
            egui::ScrollArea::vertical().show(ui, |ui| {
                render_compact_light_list(ui, map, &bounds, &search_lower);
                render_compact_object_list(ui, map, &bounds, &search_lower);
                render_compact_sound_list(ui, map, &bounds, &search_lower);
                render_compact_effect_list(ui, map, &bounds, &search_lower);
                render_compact_entity_list(ui, entities, &bounds, &search_lower);
            });
        });

    // Properties window — shows details of the selected resource
    let id = egui::Id::new(MAP_EDITOR_ID);
    let selected = ctx.data_mut(|d| d.get_temp::<(String, u32)>(id.with("selected")).clone());
    if let Some((category, key)) = &selected {
        let mut properties_open = true;
        egui::Window::new(format!("Properties: {} #{}", category, key))
            .id(egui::Id::new("map_properties"))
            .open(&mut properties_open)
            .default_width(350.0)
            .resizable(true)
            .constrain(false)
            .vscroll(true)
            .show(ctx, |ui| {
                render_selected_properties(ui, map, entities, category, *key);
            });
        if !properties_open {
            ctx.data_mut(|d| d.remove_temp::<(String, u32)>(id.with("selected")));
        }
    }

    warp_request
}

fn render_lighting_section(ui: &mut egui::Ui, lighting: &mut crate::world::Lighting) {
    egui::CollapsingHeader::new("Lighting")
        .default_open(true)
        .show(ui, |ui| {
            ui.label("Ambient color");
            render_color_editor(ui, "ambient", lighting.ambient_color_mut());

            ui.add_space(4.0);
            ui.label("Diffuse color");
            render_color_editor(ui, "diffuse", lighting.diffuse_color_mut());

            ui.add_space(4.0);
            egui::Grid::new("lighting_params_grid")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Latitude");
                    ui.add(egui::DragValue::new(lighting.light_latitude_mut()).speed(0.5).range(-90.0..=90.0));
                    ui.end_row();

                    ui.label("Longitude");
                    ui.add(egui::DragValue::new(lighting.light_longitude_mut()).speed(0.5).range(-180.0..=180.0));
                    ui.end_row();
                });
        });
}

fn render_water_section(ui: &mut egui::Ui, water: &mut crate::world::WaterPlane) {
    egui::CollapsingHeader::new("Water")
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("water_params_grid")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Opacity");
                    ui.add(egui::Slider::new(water.water_opacity_mut(), 0.0..=1.0));
                    ui.end_row();

                    ui.label("Wave height");
                    ui.add(egui::DragValue::new(water.wave_height_mut()).speed(0.1).range(-50.0..=50.0));
                    ui.end_row();

                    ui.label("Wave speed");
                    ui.add(egui::DragValue::new(water.wave_speed_mut()).speed(0.01).range(0.0..=10.0));
                    ui.end_row();

                    ui.label("Wave pitch");
                    ui.add(egui::DragValue::new(water.wave_pitch_mut()).speed(0.01).range(0.0..=100.0));
                    ui.end_row();

                    ui.label("Texture cycling");
                    ui.add(egui::DragValue::new(water.texture_cycling_interval_mut()).range(1..=100));
                    ui.end_row();

                    ui.label("Texture repeat");
                    ui.add(egui::DragValue::new(water.texture_repeat_mut()).speed(0.1).range(0.01..=100.0));
                    ui.end_row();
                });
        });
}

/// World-space bounds visible in the minimap viewport.
#[derive(Clone, Copy)]
struct VisibleBounds {
    /// Min/max world X (tile_x * 5.0)
    min_x: f32,
    max_x: f32,
    /// Min/max world Z (tile_y * 5.0)
    min_z: f32,
    max_z: f32,
}

impl VisibleBounds {
    fn contains(&self, world_x: f32, world_z: f32) -> bool {
        world_x >= self.min_x && world_x <= self.max_x && world_z >= self.min_z && world_z <= self.max_z
    }
}

fn render_minimap_viewport(
    ui: &mut egui::Ui,
    map: &Map,
    map_name: &str,
    width: u16,
    height: u16,
    entities: &[EntityInfo],
) -> (Option<(String, TilePosition)>, VisibleBounds) {
    let mut warp_request = None;
    let tiles = map.tiles();

    // Zoom/pan/selection state stored in egui memory with a fixed global ID
    let id = egui::Id::new(MAP_EDITOR_ID);
    let mut zoom = ui.data_mut(|d| d.get_temp::<f32>(id.with("zoom")).unwrap_or(1.0));
    let mut pan = ui.data_mut(|d| d.get_temp::<egui::Vec2>(id.with("pan")).unwrap_or(egui::Vec2::ZERO));
    let selected_resource = ui.data_mut(|d| d.get_temp::<(String, u32)>(id.with("selected")).clone());

    // Zoom controls
    ui.horizontal(|ui| {
        if ui.button("-").clicked() {
            zoom = (zoom / 1.5).max(0.1);
        }
        ui.label(format!("{:.0}%", zoom * 100.0));
        if ui.button("+").clicked() {
            zoom = (zoom * 1.5).min(40.0);
        }
        if ui.button("Fit").clicked() {
            zoom = 1.0;
            pan = egui::Vec2::ZERO;
        }
        if selected_resource.is_some() {
            if ui.button("Deselect").clicked() {
                ui.data_mut(|d| d.remove_temp::<(String, u32)>(id.with("selected")));
            }
        }
        ui.separator();
        ui.weak("Scroll zoom | Drag pan | Right-click warp");
    });

    // Viewport
    let viewport_size = egui::vec2(ui.available_width(), 300.0);
    let (response, mut painter) = ui.allocate_painter(viewport_size, egui::Sense::click_and_drag());
    let rect = response.rect;

    painter.rect_filled(rect, 2.0, egui::Color32::from_rgb(15, 15, 25));

    let base_scale = (rect.width() / width as f32).min(rect.height() / height as f32);

    // Handle pan (middle or left drag)
    if response.dragged_by(egui::PointerButton::Middle) || response.dragged_by(egui::PointerButton::Primary) {
        pan += response.drag_delta();
    }

    // Handle zoom (scroll) — zoom towards cursor
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let old_zoom = zoom;
            // Smooth proportional zoom: larger scroll = bigger zoom step
            let factor = (1.0 + scroll * 0.003).clamp(0.80, 1.25);
            zoom = (zoom * factor).clamp(0.1, 40.0);

            // Keep the map point under the cursor fixed:
            // Before zoom: cursor_map = (cursor_screen - rect_center - pan) / (base_scale * old_zoom)
            // After zoom:  cursor_screen = cursor_map * (base_scale * new_zoom) + rect_center + new_pan
            // Solving: new_pan = pan + (cursor_screen - rect_center - pan) * (1 - new_zoom/old_zoom)
            if let Some(hover_pos) = response.hover_pos() {
                let cursor_rel = hover_pos.to_vec2() - rect.center().to_vec2() - pan;
                pan += cursor_rel * (1.0 - zoom / old_zoom);
            }
        }
    }

    // Compute derived values after zoom/pan updates
    let tile_size = base_scale * zoom;
    let map_pixel_w = width as f32 * tile_size;
    let map_pixel_h = height as f32 * tile_size;

    let map_origin = egui::pos2(
        rect.center().x - map_pixel_w / 2.0 + pan.x,
        rect.center().y - map_pixel_h / 2.0 + pan.y,
    );

    // Save state
    ui.data_mut(|d| {
        d.insert_temp(id.with("zoom"), zoom);
        d.insert_temp(id.with("pan"), pan);
    });

    // Clip to viewport
    painter.set_clip_rect(rect);

    // Only draw tiles that are visible in the viewport
    let visible_x_start = ((rect.left() - map_origin.x) / tile_size).floor().max(0.0) as u16;
    let visible_x_end = ((rect.right() - map_origin.x) / tile_size).ceil().min(width as f32) as u16;
    let visible_y_start = ((rect.top() - map_origin.y) / tile_size).floor().max(0.0) as u16;
    let visible_y_end = ((rect.bottom() - map_origin.y) / tile_size).ceil().min(height as f32) as u16;

    // Convert visible tile range to world-space bounds (GAT_TILE_SIZE = 5.0)
    // Screen Y is flipped: visible_y_start (top of screen) = highest tile Y
    let tile_y_min = height.saturating_sub(visible_y_end);
    let tile_y_max = height.saturating_sub(visible_y_start);
    let visible_bounds = VisibleBounds {
        min_x: visible_x_start as f32 * 5.0,
        max_x: visible_x_end as f32 * 5.0,
        min_z: tile_y_min as f32 * 5.0,
        max_z: tile_y_max as f32 * 5.0,
    };

    // Render tile grid as a cached texture for performance and artifact-free scaling.
    let tex_id = id.with("tile_texture");
    let needs_rebuild = ui.data_mut(|d| {
        let cached_dims = d.get_temp::<(u16, u16)>(tex_id.with("dims"));
        cached_dims != Some((width, height))
    });

    let texture_id = if needs_rebuild {
        // Build the tile image (1 pixel per tile, Y-flipped)
        let bg = egui::Color32::from_rgb(15, 15, 25);
        let mut pixels = vec![bg; width as usize * height as usize];

        for tile_y in 0..height {
            let screen_y = height - 1 - tile_y;
            for tile_x in 0..width {
                let tile_index = tile_x as usize + tile_y as usize * width as usize;
                if tile_index >= tiles.len() {
                    continue;
                }
                let color = tile_color(tiles[tile_index].flags).unwrap_or(bg);
                pixels[screen_y as usize * width as usize + tile_x as usize] = color;
            }
        }

        let image = egui::ColorImage::new([width as usize, height as usize], pixels);
        let handle = ui.ctx().load_texture("tile_grid", image, egui::TextureOptions::NEAREST);
        let tex_id_val = handle.id();
        ui.data_mut(|d| {
            d.insert_temp(tex_id.with("dims"), (width, height));
            d.insert_temp(tex_id.with("handle"), handle);
        });
        tex_id_val
    } else {
        ui.data_mut(|d| {
            d.get_temp::<egui::TextureHandle>(tex_id.with("handle"))
                .map(|h| h.id())
                .unwrap_or(egui::TextureId::default())
        })
    };

    // Draw the tile texture scaled to the map area
    let map_rect = egui::Rect::from_min_size(map_origin, egui::vec2(map_pixel_w, map_pixel_h));
    painter.image(texture_id, map_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);

    // Helper to convert world position to screen position
    let world_to_screen = |world_x: f32, world_z: f32| -> egui::Pos2 {
        let tx = world_x / 5.0;
        let ty = height as f32 - world_z / 5.0;
        egui::pos2(map_origin.x + tx * tile_size, map_origin.y + ty * tile_size)
    };

    // Draw light source positions on the minimap
    for (key, light) in map.light_sources_iter() {
        let pos = world_to_screen(light.position.x, light.position.z);
        if rect.contains(pos) {
            let is_selected = selected_resource.as_ref() == Some(&("light".to_owned(), key));
            let radius = (tile_size * 0.8).clamp(2.0, if is_selected { 8.0 } else { 5.0 });
            let color = if is_selected { egui::Color32::from_rgb(255, 255, 100) } else { egui::Color32::YELLOW };
            painter.circle_filled(pos, radius, color);
            if is_selected {
                painter.circle_stroke(pos, radius + 2.0, egui::Stroke::new(2.0, egui::Color32::WHITE));
            }
        }
    }

    // Draw object positions
    for (key, obj) in map.objects_iter() {
        let pos = world_to_screen(obj.transform.position.x, obj.transform.position.z);
        if rect.contains(pos) {
            let is_selected = selected_resource.as_ref() == Some(&("object".to_owned(), key));
            let radius = (tile_size * 0.6).clamp(1.5, if is_selected { 7.0 } else { 4.0 });
            let color = if is_selected { egui::Color32::from_rgb(150, 255, 150) } else { egui::Color32::from_rgb(80, 200, 80) };
            painter.circle_filled(pos, radius, color);
            if is_selected {
                painter.circle_stroke(pos, radius + 2.0, egui::Stroke::new(2.0, egui::Color32::WHITE));
            }
        }
    }

    // Draw sound source positions
    for (index, sound) in map.sound_sources().iter().enumerate() {
        let pos = world_to_screen(sound.position.x, sound.position.z);
        if rect.contains(pos) {
            let is_selected = selected_resource.as_ref() == Some(&("sound".to_owned(), index as u32));
            let radius = (tile_size * 0.6).clamp(1.5, if is_selected { 7.0 } else { 4.0 });
            let color = if is_selected { egui::Color32::from_rgb(150, 200, 255) } else { egui::Color32::from_rgb(80, 150, 220) };
            painter.circle_filled(pos, radius, color);
            if is_selected {
                painter.circle_stroke(pos, radius + 2.0, egui::Stroke::new(2.0, egui::Color32::WHITE));
            }
        }
    }

    // Draw effect source positions
    for (index, effect) in map.effect_sources().iter().enumerate() {
        let pos = world_to_screen(effect.position.x, effect.position.z);
        if rect.contains(pos) {
            let is_selected = selected_resource.as_ref() == Some(&("effect".to_owned(), index as u32));
            let radius = (tile_size * 0.6).clamp(1.5, if is_selected { 7.0 } else { 4.0 });
            let color = if is_selected { egui::Color32::from_rgb(255, 150, 255) } else { egui::Color32::from_rgb(200, 80, 200) };
            painter.circle_filled(pos, radius, color);
            if is_selected {
                painter.circle_stroke(pos, radius + 2.0, egui::Stroke::new(2.0, egui::Color32::WHITE));
            }
        }
    }

    // Draw entity positions
    for entity in entities {
        let pos = world_to_screen(entity.world_pos[0], entity.world_pos[2]);
        if rect.contains(pos) {
            let is_selected = selected_resource.as_ref() == Some(&("entity".to_owned(), entity.entity_id));
            let radius = (tile_size * 0.8).clamp(2.0, if is_selected { 8.0 } else { 5.0 });
            let base_color = if entity.is_dead {
                egui::Color32::from_rgb(120, 50, 50)
            } else {
                match entity.entity_type.as_str() {
                    "Player" => egui::Color32::from_rgb(100, 200, 255),
                    "Npc" => egui::Color32::from_rgb(255, 180, 100),
                    _ => egui::Color32::from_rgb(255, 100, 100),
                }
            };
            let color = if is_selected { egui::Color32::WHITE } else { base_color };
            painter.circle_filled(pos, radius, color);
            if is_selected {
                painter.circle_stroke(pos, radius + 2.0, egui::Stroke::new(2.0, egui::Color32::WHITE));
            }
        }
    }

    // Hover + right-click
    if let Some(hover_pos) = response.hover_pos() {
        let rel = hover_pos - map_origin;
        let tile_x = (rel.x / tile_size) as i32;
        let screen_y_idx = (rel.y / tile_size) as i32;
        let tile_y = height as i32 - 1 - screen_y_idx;

        if tile_x >= 0 && tile_x < width as i32 && tile_y >= 0 && tile_y < height as i32 {
            let tile_x = tile_x as u16;
            let tile_y = tile_y as u16;
            let tile_index = tile_x as usize + tile_y as usize * width as usize;

            let flags = if tile_index < tiles.len() {
                tiles[tile_index].flags
            } else {
                TileFlags::empty()
            };

            let walkable = flags.contains(TileFlags::WALKABLE);
            let flags_str = tile_flags_string(flags);

            response.clone().on_hover_text(format!(
                "({tile_x}, {tile_y}) - {flags_str}{}",
                if walkable { "\nRight-click to warp" } else { "" }
            ));

            // Highlight
            let highlight_px = map_origin.x + tile_x as f32 * tile_size;
            let highlight_py = map_origin.y + screen_y_idx as f32 * tile_size;
            painter.rect_stroke(
                egui::Rect::from_min_size(
                    egui::pos2(highlight_px, highlight_py),
                    egui::vec2(tile_size.max(2.0), tile_size.max(2.0)),
                ),
                0.0,
                egui::Stroke::new(1.0, egui::Color32::WHITE),
                egui::StrokeKind::Outside,
            );

            if response.secondary_clicked() && walkable {
                warp_request = Some((map_name.to_owned(), TilePosition { x: tile_x, y: tile_y }));
            }
        }
    }

    (warp_request, visible_bounds)
}

fn tile_color(flags: TileFlags) -> Option<egui::Color32> {
    if flags.contains(TileFlags::WALKABLE) {
        Some(if flags.contains(TileFlags::WATER) {
            egui::Color32::from_rgb(40, 80, 140)
        } else if flags.contains(TileFlags::SNIPABLE) {
            egui::Color32::from_rgb(120, 140, 60)
        } else {
            egui::Color32::from_rgb(80, 120, 80)
        })
    } else if flags.contains(TileFlags::WATER) {
        Some(egui::Color32::from_rgb(30, 50, 100))
    } else if flags.contains(TileFlags::CLIFF) {
        Some(egui::Color32::from_rgb(100, 60, 40))
    } else {
        None
    }
}

fn tile_flags_string(flags: TileFlags) -> String {
    let mut names = Vec::new();
    if flags.contains(TileFlags::WALKABLE) { names.push("walkable"); }
    if flags.contains(TileFlags::WATER) { names.push("water"); }
    if flags.contains(TileFlags::SNIPABLE) { names.push("snipable"); }
    if flags.contains(TileFlags::CLIFF) { names.push("cliff"); }
    if names.is_empty() { "blocked".to_owned() } else { names.join(", ") }
}

const MAP_EDITOR_ID: &str = "map_editor_state";

fn select_resource(ui: &egui::Ui, category: &str, key: u32) {
    let id = egui::Id::new(MAP_EDITOR_ID);
    ui.data_mut(|d| d.insert_temp(id.with("selected"), (category.to_owned(), key)));
}

// === Compact list functions (selectable rows, no inline details) ===

fn is_selected(ui: &egui::Ui, category: &str, key: u32) -> bool {
    let selected = ui.data_mut(|d| d.get_temp::<(String, u32)>(egui::Id::new(MAP_EDITOR_ID).with("selected")).clone());
    selected.as_ref() == Some(&(category.to_owned(), key))
}

fn render_compact_light_list(ui: &mut egui::Ui, map: &Map, bounds: &VisibleBounds, filter: &str) {
    let visible = map.light_sources_iter().filter(|(_, ls)| bounds.contains(ls.position.x, ls.position.z)).count();
    let total = map.light_sources_iter().count();

    egui::CollapsingHeader::new(format!("Light Sources ({visible}/{total})"))
        .id_salt("light_sources_list")
        .default_open(false)
        .show(ui, |ui| {
            for (key, ls) in map.light_sources_iter() {
                if !bounds.contains(ls.position.x, ls.position.z) && !is_selected(ui, "light", key) {
                    continue;
                }
                let name = if ls.name.is_empty() { "unnamed" } else { &ls.name };
                if !filter.is_empty() && !name.to_lowercase().contains(filter) {
                    continue;
                }
                if ui.selectable_label(is_selected(ui, "light", key), format!("#{key} {name}")).clicked() {
                    select_resource(ui, "light", key);
                }
            }
        });
}

fn render_compact_object_list(ui: &mut egui::Ui, map: &Map, bounds: &VisibleBounds, filter: &str) {
    let visible = map.objects_iter().filter(|(_, o)| bounds.contains(o.transform.position.x, o.transform.position.z)).count();
    let total = map.objects_iter().count();

    egui::CollapsingHeader::new(format!("Objects ({visible}/{total})"))
        .id_salt("objects_list")
        .default_open(false)
        .show(ui, |ui| {
            for (key, obj) in map.objects_iter() {
                if !bounds.contains(obj.transform.position.x, obj.transform.position.z) && !is_selected(ui, "object", key) {
                    continue;
                }
                let name = obj.name.as_deref().unwrap_or("unnamed");
                if !filter.is_empty() && !name.to_lowercase().contains(filter) {
                    continue;
                }
                if ui.selectable_label(is_selected(ui, "object", key), format!("#{key} {name}")).clicked() {
                    select_resource(ui, "object", key);
                }
            }
        });
}

fn render_compact_sound_list(ui: &mut egui::Ui, map: &Map, bounds: &VisibleBounds, filter: &str) {
    let visible = map.sound_sources().iter().filter(|s| bounds.contains(s.position.x, s.position.z)).count();
    let total = map.sound_sources().len();

    egui::CollapsingHeader::new(format!("Sound Sources ({visible}/{total})"))
        .id_salt("sound_sources_list")
        .default_open(false)
        .show(ui, |ui| {
            for (index, sound) in map.sound_sources().iter().enumerate() {
                if !bounds.contains(sound.position.x, sound.position.z) && !is_selected(ui, "sound", index as u32) {
                    continue;
                }
                let name = if sound.name.is_empty() { "unnamed" } else { &sound.name };
                if !filter.is_empty() && !name.to_lowercase().contains(filter) {
                    continue;
                }
                if ui.selectable_label(is_selected(ui, "sound", index as u32), format!("#{index} {name}")).clicked() {
                    select_resource(ui, "sound", index as u32);
                }
            }
        });
}

fn render_compact_effect_list(ui: &mut egui::Ui, map: &Map, bounds: &VisibleBounds, filter: &str) {
    let visible = map.effect_sources().iter().filter(|e| bounds.contains(e.position.x, e.position.z)).count();
    let total = map.effect_sources().len();

    egui::CollapsingHeader::new(format!("Effect Sources ({visible}/{total})"))
        .id_salt("effect_sources_list")
        .default_open(false)
        .show(ui, |ui| {
            for (index, effect) in map.effect_sources().iter().enumerate() {
                if !bounds.contains(effect.position.x, effect.position.z) && !is_selected(ui, "effect", index as u32) {
                    continue;
                }
                let name = if effect.name.is_empty() { "unnamed" } else { &effect.name };
                if !filter.is_empty() && !name.to_lowercase().contains(filter) {
                    continue;
                }
                if ui.selectable_label(is_selected(ui, "effect", index as u32), format!("#{index} {name}")).clicked() {
                    select_resource(ui, "effect", index as u32);
                }
            }
        });
}

fn render_compact_entity_list(ui: &mut egui::Ui, entities: &[EntityInfo], bounds: &VisibleBounds, filter: &str) {
    let visible = entities.iter().filter(|e| bounds.contains(e.world_pos[0], e.world_pos[2])).count();

    egui::CollapsingHeader::new(format!("Entities ({visible}/{})", entities.len()))
        .id_salt("entities_list")
        .default_open(false)
        .show(ui, |ui| {
            for entity in entities {
                if !bounds.contains(entity.world_pos[0], entity.world_pos[2]) && !is_selected(ui, "entity", entity.entity_id) {
                    continue;
                }
                let label = if entity.name.is_empty() {
                    format!("{} #{}", entity.entity_type, entity.entity_id)
                } else {
                    format!("{} \"{}\"", entity.entity_type, entity.name)
                };
                if !filter.is_empty() && !label.to_lowercase().contains(filter) {
                    continue;
                }
                if ui.selectable_label(is_selected(ui, "entity", entity.entity_id), label).clicked() {
                    select_resource(ui, "entity", entity.entity_id);
                }
            }
        });
}

// === Properties panel (shows details of selected resource) ===

fn render_selected_properties(ui: &mut egui::Ui, map: &mut Map, entities: &[EntityInfo], category: &str, key: u32) {
    match category {
        "lighting" => render_lighting_section(ui, map.lighting_mut()),
        "water" => {
            if let Some(water) = map.water_plane_mut() {
                render_water_section(ui, water);
            }
        }
        "light" => render_light_properties(ui, map, key),
        "object" => render_object_properties(ui, map, key),
        "sound" => render_sound_properties(ui, map, key),
        "effect" => render_effect_properties(ui, map, key),
        "entity" => {
            if let Some(entity) = entities.iter().find(|e| e.entity_id == key) {
                render_entity_properties(ui, entity);
            }
        }
        _ => {
            ui.label("Unknown resource type");
        }
    }
}

fn render_light_properties(ui: &mut egui::Ui, map: &mut Map, key: u32) {
    // Read values first
    let Some(ls) = map.light_sources_iter().find(|(k, _)| *k == key).map(|(_, ls)| ls) else {
        ui.label("Light source not found");
        return;
    };
    let name = ls.name.clone();
    let mut pos = [ls.position.x, ls.position.y, ls.position.z];
    let mut color = [ls.color.red, ls.color.green, ls.color.blue];
    let mut range = ls.range;

    let mut changed = false;

    egui::Grid::new("prop_light").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label("Name");
        ui.label(&name);
        ui.end_row();

        ui.label("Position");
        ui.horizontal(|ui| {
            changed |= ui.add(egui::DragValue::new(&mut pos[0]).speed(1.0).prefix("x:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut pos[1]).speed(1.0).prefix("y:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut pos[2]).speed(1.0).prefix("z:")).changed();
        });
        ui.end_row();

        ui.label("Color");
        changed |= ui.color_edit_button_rgb(&mut color).changed();
        ui.end_row();

        ui.label("Range");
        changed |= ui.add(egui::DragValue::new(&mut range).speed(1.0).range(0.0..=1000.0)).changed();
        ui.end_row();
    });

    if changed {
        if let Some(ls) = map.light_source_mut(key) {
            ls.position.x = pos[0]; ls.position.y = pos[1]; ls.position.z = pos[2];
            ls.color.red = color[0]; ls.color.green = color[1]; ls.color.blue = color[2];
            ls.range = range;
        }
    }
}

fn render_object_properties(ui: &mut egui::Ui, map: &mut Map, key: u32) {
    // Get ObjectData for extra fields
    let obj_data = map.get_map_data().resources.objects.get(key as usize);

    let Some(obj) = map.objects_iter().find(|(k, _)| *k == key).map(|(_, o)| o) else {
        ui.label("Object not found");
        return;
    };
    let name = obj.name.clone().unwrap_or_default();
    let model = obj.model_name.clone();
    let mut pos = [obj.transform.position.x, obj.transform.position.y, obj.transform.position.z];
    let mut rot = [obj.transform.rotation.x.0, obj.transform.rotation.y.0, obj.transform.rotation.z.0];
    let mut scale = [obj.transform.scale.x, obj.transform.scale.y, obj.transform.scale.z];

    let mut changed = false;

    egui::Grid::new("prop_object").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
        if !name.is_empty() {
            ui.label("Name");
            ui.label(&name);
            ui.end_row();
        }

        ui.label("Model");
        ui.label(&model);
        ui.end_row();

        if let Some(od) = obj_data {
            ui.label("Node");
            ui.label(&od._node_name);
            ui.end_row();

            if let Some(v) = od._animation_type {
                ui.label("Anim type"); ui.label(format!("{v}")); ui.end_row();
            }
            if let Some(v) = od._animation_speed {
                ui.label("Anim speed"); ui.label(format!("{v:.2}")); ui.end_row();
            }
            if let Some(v) = od._block_type {
                ui.label("Block type"); ui.label(format!("{v}")); ui.end_row();
            }
        }

        ui.label("Position");
        ui.horizontal(|ui| {
            changed |= ui.add(egui::DragValue::new(&mut pos[0]).speed(1.0).prefix("x:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut pos[1]).speed(1.0).prefix("y:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut pos[2]).speed(1.0).prefix("z:")).changed();
        });
        ui.end_row();

        ui.label("Rotation");
        ui.horizontal(|ui| {
            changed |= ui.add(egui::DragValue::new(&mut rot[0]).speed(0.01).prefix("x:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut rot[1]).speed(0.01).prefix("y:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut rot[2]).speed(0.01).prefix("z:")).changed();
        });
        ui.end_row();

        ui.label("Scale");
        ui.horizontal(|ui| {
            changed |= ui.add(egui::DragValue::new(&mut scale[0]).speed(0.1).prefix("x:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut scale[1]).speed(0.1).prefix("y:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut scale[2]).speed(0.1).prefix("z:")).changed();
        });
        ui.end_row();
    });

    if changed {
        if let Some(obj) = map.object_mut(key) {
            obj.transform.position.x = pos[0]; obj.transform.position.y = pos[1]; obj.transform.position.z = pos[2];
            obj.transform.rotation.x.0 = rot[0]; obj.transform.rotation.y.0 = rot[1]; obj.transform.rotation.z.0 = rot[2];
            obj.transform.scale.x = scale[0]; obj.transform.scale.y = scale[1]; obj.transform.scale.z = scale[2];
        }
    }
}

fn render_sound_properties(ui: &mut egui::Ui, map: &mut Map, key: u32) {
    let Some(sound) = map.sound_sources().get(key as usize) else {
        ui.label("Sound source not found");
        return;
    };
    let name = sound.name.clone();
    let sound_file = sound.sound_file.clone();
    let mut pos = [sound.position.x, sound.position.y, sound.position.z];
    let mut volume = sound.volume;
    let mut width = sound.width;
    let mut height = sound.height;
    let mut range = sound.range;
    let mut cycle = sound.cycle.unwrap_or(4.0);
    let has_cycle = sound.cycle.is_some();

    let mut changed = false;

    egui::Grid::new("prop_sound").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label("Name"); ui.label(&name); ui.end_row();
        ui.label("Sound file"); ui.label(&sound_file); ui.end_row();

        ui.label("Position");
        ui.horizontal(|ui| {
            changed |= ui.add(egui::DragValue::new(&mut pos[0]).speed(1.0).prefix("x:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut pos[1]).speed(1.0).prefix("y:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut pos[2]).speed(1.0).prefix("z:")).changed();
        });
        ui.end_row();

        ui.label("Volume");
        changed |= ui.add(egui::DragValue::new(&mut volume).speed(0.01).range(0.0..=1.0)).changed();
        ui.end_row();

        ui.label("Width");
        changed |= ui.add(egui::DragValue::new(&mut width).speed(1.0)).changed();
        ui.end_row();

        ui.label("Height");
        changed |= ui.add(egui::DragValue::new(&mut height).speed(1.0)).changed();
        ui.end_row();

        ui.label("Range");
        changed |= ui.add(egui::DragValue::new(&mut range).speed(1.0).range(0.0..=1000.0)).changed();
        ui.end_row();

        if has_cycle {
            ui.label("Cycle");
            changed |= ui.add(egui::DragValue::new(&mut cycle).speed(0.1).range(0.0..=100.0)).changed();
            ui.end_row();
        }
    });

    if changed {
        if let Some(s) = map.sound_source_mut(key) {
            s.position.x = pos[0]; s.position.y = pos[1]; s.position.z = pos[2];
            s.volume = volume;
            s.width = width;
            s.height = height;
            s.range = range;
            if has_cycle { s.cycle = Some(cycle); }
        }
    }
}

fn render_effect_properties(ui: &mut egui::Ui, map: &mut Map, key: u32) {
    let Some(effect) = map.effect_sources().get(key as usize) else {
        ui.label("Effect source not found");
        return;
    };
    let name = effect.name.clone();
    let mut pos = [effect.position.x, effect.position.y, effect.position.z];
    let mut effect_type = effect.effect_type;
    let mut emit_speed = effect.emit_speed;
    let mut params = [effect._param0, effect._param1, effect._param2, effect._param3];

    let mut changed = false;

    egui::Grid::new("prop_effect").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label("Name"); ui.label(&name); ui.end_row();

        ui.label("Position");
        ui.horizontal(|ui| {
            changed |= ui.add(egui::DragValue::new(&mut pos[0]).speed(1.0).prefix("x:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut pos[1]).speed(1.0).prefix("y:")).changed();
            changed |= ui.add(egui::DragValue::new(&mut pos[2]).speed(1.0).prefix("z:")).changed();
        });
        ui.end_row();

        ui.label("Effect type");
        changed |= ui.add(egui::DragValue::new(&mut effect_type).speed(1.0)).changed();
        ui.end_row();

        ui.label("Emit speed");
        changed |= ui.add(egui::DragValue::new(&mut emit_speed).speed(0.1)).changed();
        ui.end_row();

        for (i, param) in params.iter_mut().enumerate() {
            ui.label(format!("Param {i}"));
            changed |= ui.add(egui::DragValue::new(param).speed(0.1)).changed();
            ui.end_row();
        }
    });

    if changed {
        if let Some(e) = map.effect_source_mut(key) {
            e.position.x = pos[0]; e.position.y = pos[1]; e.position.z = pos[2];
            e.effect_type = effect_type;
            e.emit_speed = emit_speed;
            e._param0 = params[0]; e._param1 = params[1]; e._param2 = params[2]; e._param3 = params[3];
        }
    }
}

fn render_entity_properties(ui: &mut egui::Ui, entity: &EntityInfo) {
    ui.weak("Values may be overridden by server packets");
    ui.add_space(2.0);

    egui::Grid::new("prop_entity").num_columns(2).spacing([6.0, 4.0]).show(ui, |ui| {
        ui.label("Entity ID"); ui.label(format!("{}", entity.entity_id)); ui.end_row();
        ui.label("Type"); ui.label(&entity.entity_type); ui.end_row();
        ui.label("Job ID"); ui.label(format!("{}", entity.job_id)); ui.end_row();
        if !entity.name.is_empty() {
            ui.label("Name"); ui.label(&entity.name); ui.end_row();
        }
        ui.label("Tile"); ui.label(format!("({}, {})", entity.tile_x, entity.tile_y)); ui.end_row();
        ui.label("World pos"); ui.label(format!("({:.1}, {:.1}, {:.1})", entity.world_pos[0], entity.world_pos[1], entity.world_pos[2])); ui.end_row();

        ui.label("HP");
        let hp_text = format!("{} / {}", entity.hp, entity.max_hp);
        if entity.is_dead {
            ui.colored_label(egui::Color32::from_rgb(255, 80, 80), format!("{hp_text} (dead)"));
        } else if entity.max_hp > 0 {
            let hp_pct = entity.hp as f32 / entity.max_hp as f32;
            let color = if hp_pct > 0.5 { egui::Color32::from_rgb(100, 220, 100) }
                else if hp_pct > 0.25 { egui::Color32::from_rgb(220, 200, 60) }
                else { egui::Color32::from_rgb(220, 80, 80) };
            ui.colored_label(color, hp_text);
        } else {
            ui.label(hp_text);
        }
        ui.end_row();

        ui.label("Move speed"); ui.label(format!("{}", entity.move_speed)); ui.end_row();
        ui.label("Scale"); ui.label(format!("{:.2}", entity.scale)); ui.end_row();
    });
}

fn render_color_editor(ui: &mut egui::Ui, _id: &str, color: &mut Color) {
    let mut rgb = [color.red, color.green, color.blue];
    if ui.color_edit_button_rgb(&mut rgb).changed() {
        color.red = rgb[0];
        color.green = rgb[1];
        color.blue = rgb[2];
    }
}

fn render_shadow_map_selector(ui: &mut egui::Ui, label: &str, value: &mut Option<NonZeroU32>, max_index: u32) {
    let options: Vec<Option<NonZeroU32>> = (0..=max_index).map(NonZeroU32::new).collect();
    let current_label = match *value {
        None => "Off".to_owned(),
        Some(v) => v.get().to_string(),
    };

    ui.horizontal(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(label)
            .selected_text(current_label)
            .show_ui(ui, |ui| {
                for option in &options {
                    let text = match option {
                        None => "Off".to_owned(),
                        Some(v) => v.get().to_string(),
                    };
                    ui.selectable_value(value, *option, text);
                }
            });
    });
}

/// Render all recent-change indicators inline. Shows each transition
/// fading from yellow→transparent over 1.5 seconds, newest first.
fn render_change_hints(ui: &mut egui::Ui, history: &ActionHistory, prefix: &str) {
    let now = std::time::Instant::now();
    for (time, desc) in history.entries.iter().rev().filter(|(_, d)| d.starts_with(prefix)) {
        let ago = now.duration_since(*time).as_secs_f32();
        if ago < 1.5 {
            let alpha = ((1.5 - ago) / 1.5 * 255.0) as u8;
            let color = egui::Color32::from_rgba_unmultiplied(255, 255, 100, alpha);
            ui.colored_label(color, format!("          ↑ {}", desc));
        }
    }
}

pub fn render_player_actions_panel(ui: &mut egui::Ui, info: &PlayerActionInfo, history: &mut ActionHistory) {
    history.update(info);
    let now = std::time::Instant::now();
    // Expire entries older than 1.5 seconds.
    history.entries.retain(|(t, _)| now.duration_since(*t).as_secs_f32() < 1.5);

    egui::CollapsingHeader::new("Player Actions")
        .default_open(true)
        .show(ui, |ui| {
            ui.style_mut().override_text_style = Some(egui::TextStyle::Monospace);

            egui::CollapsingHeader::new("Animation")
                .default_open(true)
                .show(ui, |ui| {
                    ui.label(format!("Action:   {}", info.animation_action));
                    render_change_hints(ui, history, "Anim:");
                    ui.label(format!("Looping:  {}", info.animation_looping));
                    if let Some(progress) = info.animation_progress {
                        let bar = egui::ProgressBar::new(progress)
                            .text(format!("{:.0}%", progress * 100.0));
                        ui.add(bar);
                    }
                });

            egui::CollapsingHeader::new("Simulation")
                .default_open(true)
                .show(ui, |ui| {
                    let status = if info.sim_moving {
                        "Moving"
                    } else if info.sim_idle {
                        "Idle"
                    } else {
                        "Unknown"
                    };
                    ui.label(format!("Status:   {}", status));
                    render_change_hints(ui, history, "Sim:");
                    ui.label(format!("Tile:     ({}, {})", info.sim_tile.0, info.sim_tile.1));
                    ui.label(format!("World:    ({:.1}, {:.1}, {:.1})", info.sim_world_pos.0, info.sim_world_pos.1, info.sim_world_pos.2));
                    ui.label(format!("Dir:      {}", info.sim_direction));
                    ui.label(format!("Speed:    {}", info.sim_movement_speed));
                    if let Some((x, y)) = info.sim_picking_up {
                        ui.label(format!("Pickup:   ({}, {})", x, y));
                    }
                });

            egui::CollapsingHeader::new("Target")
                .default_open(true)
                .show(ui, |ui| {
                    match info.buffered_target {
                        Some(id) => ui.label(format!("Target:   Entity({})", id.0)),
                        None => ui.label("Target:   None"),
                    };
                    ui.label(format!("HP:       {} / {}", info.health.0, info.health.1));
                });
        });
}

/// Tracks cumulative counters and computes per-second rates over a 1s window.
pub struct PerformanceRateTracker {
    last_sample_time: std::time::Instant,
    // Previous cumulative values (sampled every ~1 second).
    prev_packets_sent: u64,
    prev_packets_received: u64,
    prev_bytes_sent: u64,
    prev_bytes_received: u64,
    // Computed rates (updated every ~1 second).
    pub packets_sent_per_sec: f32,
    pub packets_received_per_sec: f32,
    pub bytes_sent_per_sec: f32,
    pub bytes_received_per_sec: f32,
}

impl PerformanceRateTracker {
    pub fn new() -> Self {
        Self {
            last_sample_time: std::time::Instant::now(),
            prev_packets_sent: 0,
            prev_packets_received: 0,
            prev_bytes_sent: 0,
            prev_bytes_received: 0,
            packets_sent_per_sec: 0.0,
            packets_received_per_sec: 0.0,
            bytes_sent_per_sec: 0.0,
            bytes_received_per_sec: 0.0,
        }
    }

    /// Update rates from current cumulative counters. Call every frame;
    /// rates are recomputed once per second.
    pub fn update(&mut self, metrics: &SimPerformanceMetrics) {
        let now = std::time::Instant::now();
        let elapsed = now.duration_since(self.last_sample_time).as_secs_f32();
        if elapsed >= 1.0 {
            let inv = 1.0 / elapsed;
            self.packets_sent_per_sec = (metrics.packets_sent - self.prev_packets_sent) as f32 * inv;
            self.packets_received_per_sec = (metrics.packets_received - self.prev_packets_received) as f32 * inv;
            self.bytes_sent_per_sec = (metrics.bytes_sent - self.prev_bytes_sent) as f32 * inv;
            self.bytes_received_per_sec = (metrics.bytes_received - self.prev_bytes_received) as f32 * inv;

            self.prev_packets_sent = metrics.packets_sent;
            self.prev_packets_received = metrics.packets_received;
            self.prev_bytes_sent = metrics.bytes_sent;
            self.prev_bytes_received = metrics.bytes_received;
            self.last_sample_time = now;
        }
    }
}

fn format_bytes_rate(bytes_per_sec: f32) -> String {
    if bytes_per_sec >= 1_048_576.0 {
        format!("{:.1} MB/s", bytes_per_sec / 1_048_576.0)
    } else if bytes_per_sec >= 1024.0 {
        format!("{:.1} KB/s", bytes_per_sec / 1024.0)
    } else {
        format!("{:.0} B/s", bytes_per_sec)
    }
}

pub fn render_performance_panel(
    ui: &mut egui::Ui,
    fps: usize,
    frame_time_ms: f32,
    metrics: &SimPerformanceMetrics,
    rates: &mut PerformanceRateTracker,
    gpu_device_name: &str,
    gpu_backend: &str,
) {
    rates.update(metrics);

    egui::CollapsingHeader::new("Performance")
        .default_open(true)
        .show(ui, |ui| {
            ui.style_mut().override_text_style = Some(egui::TextStyle::Monospace);

            egui::CollapsingHeader::new("Main Thread")
                .default_open(true)
                .show(ui, |ui| {
                    ui.label(format!("FPS:   {}        Frame: {:.1}ms", fps, frame_time_ms));
                });

            egui::CollapsingHeader::new("Sim Thread")
                .default_open(true)
                .show(ui, |ui| {
                    let tick_ms = metrics.tick_duration_us as f32 / 1000.0;
                    let target_ms = metrics.target_tick_duration_us as f32 / 1000.0;
                    let usage = if target_ms > 0.0 { tick_ms / target_ms } else { 0.0 };
                    let bar = egui::ProgressBar::new(usage.clamp(0.0, 1.0))
                        .text(format!("{:.1}ms / {:.1}ms ({:.0}%)", tick_ms, target_ms, usage * 100.0));
                    ui.add(bar);
                    ui.label(format!(
                        "Entities: {}    Cmds: {}    Events: {}",
                        metrics.entity_count,
                        metrics.commands_processed,
                        metrics.network_events_processed,
                    ));
                });

            egui::CollapsingHeader::new("Network")
                .default_open(true)
                .show(ui, |ui| {
                    ui.label(format!(
                        "In:   {:.0} pkt/s   {}",
                        rates.packets_received_per_sec,
                        format_bytes_rate(rates.bytes_received_per_sec),
                    ));
                    ui.label(format!(
                        "Out:  {:.0} pkt/s   {}",
                        rates.packets_sent_per_sec,
                        format_bytes_rate(rates.bytes_sent_per_sec),
                    ));
                });

            egui::CollapsingHeader::new("GPU")
                .default_open(true)
                .show(ui, |ui| {
                    ui.label(format!("Device:  {}", gpu_device_name));
                    ui.label(format!("Backend: {}", gpu_backend));
                });
        });
}
