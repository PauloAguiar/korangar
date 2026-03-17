use std::num::NonZeroU32;

use korangar_debug::overlay::egui;

use crate::graphics::{Color, PARTITION_COUNT, RenderOptions};
use crate::world::Map;

pub fn render_options_section(ui: &mut egui::Ui, options: &mut RenderOptions) {
    egui::CollapsingHeader::new("Render Options")
        .default_open(false)
        .show(ui, |ui| {
            egui::CollapsingHeader::new("General")
                .default_open(false)
                .show(ui, |ui| {
                    ui.checkbox(&mut options.use_debug_camera, "Debug camera");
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

pub fn render_map_details_window(ctx: &egui::Context, open: &mut bool, map: &mut Map) {
    egui::Window::new("Map Details")
        .open(open)
        .default_width(360.0)
        .resizable(true)
        .constrain(false)
        .vscroll(true)
        .show(ctx, |ui| {
            render_lighting_section(ui, map.lighting_mut());

            if let Some(water) = map.water_plane_mut() {
                render_water_section(ui, water);
            }
        });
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
