use std::num::NonZeroU32;

use korangar_debug::overlay::egui;

use crate::graphics::RenderOptions;

pub fn render_options_section(ui: &mut egui::Ui, options: &mut RenderOptions) {
    egui::CollapsingHeader::new("Render Options")
        .default_open(false)
        .show(ui, |ui| {
            ui.checkbox(&mut options.show_frames_per_second, "Show FPS");
            ui.checkbox(&mut options.frustum_culling, "Frustum culling");
            ui.checkbox(&mut options.use_debug_camera, "Debug camera");

            egui::CollapsingHeader::new("Visibility")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.show_map, "Map");
                    ui.checkbox(&mut options.show_objects, "Objects");
                    ui.checkbox(&mut options.show_entities, "Entities");
                    ui.checkbox(&mut options.show_entities_paper, "Entities (paper)");
                    ui.checkbox(&mut options.show_entities_debug, "Entities (debug)");
                    ui.checkbox(&mut options.show_ground_items, "Ground items");
                    ui.checkbox(&mut options.show_water, "Water");
                    ui.checkbox(&mut options.show_indicators, "Indicators");
                    ui.checkbox(&mut options.show_bounding_boxes, "Bounding boxes");
                    ui.checkbox(&mut options.show_wireframe, "Wireframe");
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

            egui::CollapsingHeader::new("Debug Buffers")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.show_map_tiles, "Map tiles");
                    ui.checkbox(&mut options.show_pathing, "Pathing");
                    ui.checkbox(&mut options.show_picker_buffer, "Picker buffer");
                    ui.checkbox(&mut options.show_light_culling_count_buffer, "Light culling");
                    ui.checkbox(&mut options.show_font_map, "Font map");
                    ui.checkbox(&mut options.show_sdsm_partitions, "SDSM partitions");

                    render_optional_index_selector(ui, "Directional shadow map", &mut options.show_directional_shadow_map);
                    render_optional_index_selector(ui, "Point shadow map", &mut options.show_point_shadow_map);
                });

            egui::CollapsingHeader::new("Interface Debug")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.show_rectangle_instructions, "Rectangles");
                    ui.checkbox(&mut options.show_glyph_instructions, "Glyphs");
                    ui.checkbox(&mut options.show_sprite_instructions, "Sprites");
                    ui.checkbox(&mut options.show_sdf_instructions, "SDF");
                });
        });
}

fn render_optional_index_selector(ui: &mut egui::Ui, label: &str, value: &mut Option<NonZeroU32>) {
    let mut enabled = value.is_some();
    let mut index = value.map_or(1, |v| v.get());

    ui.horizontal(|ui| {
        if ui.checkbox(&mut enabled, label).changed() {
            *value = if enabled { NonZeroU32::new(index) } else { None };
        }
        if enabled {
            if ui
                .add(egui::DragValue::new(&mut index).range(1..=16).prefix("index: "))
                .changed()
            {
                *value = NonZeroU32::new(index);
            }
        }
    });
}
