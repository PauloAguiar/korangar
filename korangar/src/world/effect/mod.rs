pub mod timing;

use std::sync::Arc;

use cgmath::{Point3, Rad, Vector2, Vector3};
use korangar_collision::{Frustum, Sphere};
use korangar_container::Cacheable;
use korangar_simulation::EntityId;
use ragnarok_formats::map::EffectSource;
use wgpu::BlendFactor;

use crate::graphics::{Color, GroundEffectInstruction, Texture};
use crate::renderer::EffectRenderer;
#[cfg(feature = "debug")]
use crate::renderer::MarkerRenderer;
#[cfg(feature = "debug")]
use crate::world::MarkerIdentifier;
use crate::world::library::EffectLayerDef;
use crate::world::{Camera, PointLightId, PointLightManager};

pub trait EffectBase {
    fn update(&mut self, entities: &[crate::world::Entity], delta_time: f32) -> bool;

    fn mark_for_deletion(&mut self);

    fn register_point_lights(&self, point_light_manager: &mut PointLightManager, camera: &dyn Camera);

    fn render(&self, renderer: &mut EffectRenderer, camera: &dyn Camera);

    fn render_ground_effect(&self, _instructions: &mut Vec<GroundEffectInstruction>) {}
}

pub trait EffectSourceExt {
    fn offset(&mut self, offset: Vector3<f32>);

    #[cfg(feature = "debug")]
    fn render_marker(&self, renderer: &mut impl MarkerRenderer, camera: &dyn Camera, marker_identifier: MarkerIdentifier, hovered: bool);
}

impl EffectSourceExt for EffectSource {
    fn offset(&mut self, offset: Vector3<f32>) {
        self.position += offset;
    }

    #[cfg(feature = "debug")]
    fn render_marker(&self, renderer: &mut impl MarkerRenderer, camera: &dyn Camera, marker_identifier: MarkerIdentifier, hovered: bool) {
        renderer.render_marker(camera, marker_identifier, self.position, hovered);
    }
}

pub struct Effect {
    frames_per_second: usize,
    max_key: usize,
    layers: Vec<Layer>,
}

impl Effect {
    pub fn new(frames_per_second: usize, max_key: usize, layers: Vec<Layer>) -> Self {
        Self {
            frames_per_second,
            max_key,
            layers,
        }
    }
}

impl Effect {
    pub fn new_frame_timer(&self) -> FrameTimer {
        FrameTimer {
            total_timer: 0.0,
            frames_per_second: self.frames_per_second,
            max_key: self.max_key,
            current_frame: 0,
        }
    }

    pub fn render(&self, renderer: &mut EffectRenderer, camera: &dyn Camera, frame_timer: &FrameTimer, position: Point3<f32>) {
        for layer in &self.layers {
            let Some(frame) = layer.interpolate_frame(frame_timer) else {
                continue;
            };

            if frame.texture_index > layer.textures.len() {
                continue;
            }

            renderer.render_effect(
                camera,
                position,
                layer.textures[frame.texture_index].clone(),
                [
                    Vector2::new(frame.xy[0], frame.xy[4]),
                    Vector2::new(frame.xy[1], frame.xy[5]),
                    Vector2::new(frame.xy[3], frame.xy[7]),
                    Vector2::new(frame.xy[2], frame.xy[6]),
                ],
                [
                    Vector2::new(frame.uv[0] + frame.uv[2], frame.uv[3] + frame.uv[1]),
                    Vector2::new(frame.uv[0] + frame.uv[2], frame.uv[1]),
                    Vector2::new(frame.uv[0], frame.uv[1]),
                    Vector2::new(frame.uv[0], frame.uv[3] + frame.uv[1]),
                ],
                frame.offset,
                frame.angle,
                frame.color,
                frame.source_blend_factor,
                frame.destination_blend_factor,
            );
        }
    }
}

impl Cacheable for Effect {
    fn size(&self) -> usize {
        // We cache effects only by count.
        0
    }
}

pub struct Layer {
    textures: Vec<Arc<Texture>>,
    indices: Vec<Option<usize>>,
    frames: Vec<Frame>,
}

impl Layer {
    pub fn new(textures: Vec<Arc<Texture>>, indices: Vec<Option<usize>>, frames: Vec<Frame>) -> Self {
        Self { textures, indices, frames }
    }
}

impl Layer {
    fn interpolate_frame(&self, frame_timer: &FrameTimer) -> Option<Frame> {
        if let Some(frame_index) = self.indices[frame_timer.current_frame] {
            if let Some(next_frame) = self.frames.get(frame_index + 2) {
                Some(Self::interpolate(
                    &self.frames[frame_index],
                    next_frame,
                    frame_timer.current_frame,
                ))
            } else {
                Some(self.frames[frame_index].clone())
            }
        } else {
            None
        }
    }

    fn interpolate(first: &Frame, second: &Frame, frame_index: usize) -> Frame {
        let time = 1.0 / (second.frame_index - first.frame_index) as f32 * (frame_index - first.frame_index) as f32;
        let sub_mult = 1.0;

        // TODO: angle bias
        let angle = Self::ease_interpolate(first.angle.0, second.angle.0, time, 0.0, sub_mult);
        let color = (second.color - first.color) * time + first.color * sub_mult;

        let uv = (0..8)
            .map(|index| (second.uv[index] - first.uv[index]) * time + first.uv[index] * sub_mult)
            .next_chunk()
            .unwrap();

        // TODO: scale bias
        let xy = (0..8)
            .map(|index| Self::ease_interpolate(first.xy[index], second.xy[index], time, 0.0, sub_mult))
            .next_chunk()
            .unwrap();

        // TODO: additional logic for animation type 2 and 3
        let texture_index = first.texture_index;

        // TODO: bezier curves
        let offset_x = (second.offset.x - first.offset.x) * time + first.offset.x * sub_mult;
        let offset_y = (second.offset.y - first.offset.y) * time + first.offset.y * sub_mult;

        Frame {
            frame_index,
            frame_type: first.frame_type,
            offset: Vector2::new(offset_x, offset_y),
            uv,
            xy,
            texture_index,
            animation_type: first.animation_type,
            delay: first.delay,
            angle: Rad(angle),
            color,
            source_blend_factor: first.source_blend_factor,
            destination_blend_factor: first.destination_blend_factor,
            mt_present: first.mt_present,
        }
    }

    fn ease_interpolate(start_value: f32, end_value: f32, time: f32, bias: f32, sub_multiplier: f32) -> f32 {
        if bias > 0.0 {
            (end_value - start_value) * time.powf(1.0 + bias / 5.0) + start_value * sub_multiplier
        } else if bias < 0.0 {
            (end_value - start_value) * (1.0 - (1.0 - time).powf(-bias / 5.0 + 1.0)) + start_value * sub_multiplier
        } else {
            (end_value - start_value) * time + start_value * sub_multiplier
        }
    }
}

#[derive(Debug, Clone)]
pub struct Frame {
    frame_index: usize,
    frame_type: FrameType,
    offset: Vector2<f32>,
    uv: [f32; 8],
    xy: [f32; 8],
    texture_index: usize,
    animation_type: AnimationType,
    delay: f32,
    angle: Rad<f32>,
    color: Color,
    source_blend_factor: BlendFactor,
    destination_blend_factor: BlendFactor,
    mt_present: MultiTexturePresent,
}

impl Frame {
    pub fn new(
        frame_index: usize,
        frame_type: FrameType,
        offset: Vector2<f32>,
        uv: [f32; 8],
        xy: [f32; 8],
        texture_index: usize,
        animation_type: AnimationType,
        delay: f32,
        angle: Rad<f32>,
        color: Color,
        source_blend_factor: BlendFactor,
        destination_blend_factor: BlendFactor,
        mt_present: MultiTexturePresent,
    ) -> Self {
        Self {
            frame_index,
            frame_type,
            offset,
            uv,
            xy,
            texture_index,
            animation_type,
            delay,
            angle,
            color,
            source_blend_factor,
            destination_blend_factor,
            mt_present,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum AnimationType {
    Type0,
    Type1,
    Type2,
    Type3,
}

#[derive(Debug, Clone, Copy)]
pub enum FrameType {
    Basic,
    Morphing,
}

#[derive(Debug, Clone, Copy)]
pub enum MultiTexturePresent {
    None,
}

pub struct FrameTimer {
    total_timer: f32,
    frames_per_second: usize,
    max_key: usize,
    current_frame: usize,
}

impl FrameTimer {
    pub fn update(&mut self, delta_time: f32) -> bool {
        self.total_timer += delta_time;
        self.current_frame = (self.total_timer / (1.0 / self.frames_per_second as f32)) as usize;

        if self.current_frame >= self.max_key {
            // TODO: better wrapping
            self.total_timer = 0.0;
            self.current_frame = 0;
            return false;
        }

        true
    }
}

pub enum EffectCenter {
    Entity(EntityId, Point3<f32>),
    Position(Point3<f32>),
}

impl EffectCenter {
    fn to_position(&self) -> Point3<f32> {
        match self {
            EffectCenter::Entity(_, position) | EffectCenter::Position(position) => *position,
        }
    }
}

pub struct EffectWithLight {
    effect: Arc<Effect>,
    frame_timer: FrameTimer,
    center: EffectCenter,
    effect_offset: Vector3<f32>,
    point_light_id: PointLightId,
    light_offset: Vector3<f32>,
    light_color: Color,
    light_intensity: f32,
    repeating: bool,
    current_light_intensity: f32,
    gets_deleted: bool,
}

impl EffectWithLight {
    pub fn new(
        effect: Arc<Effect>,
        frame_timer: FrameTimer,
        center: EffectCenter,
        effect_offset: Vector3<f32>,
        point_light_id: PointLightId,
        light_offset: Vector3<f32>,
        light_color: Color,
        light_intensity: f32,
        repeating: bool,
    ) -> Self {
        Self {
            effect,
            frame_timer,
            center,
            effect_offset,
            point_light_id,
            light_offset,
            light_color,
            light_intensity,
            repeating,
            current_light_intensity: 0.0,
            gets_deleted: false,
        }
    }
}

impl EffectBase for EffectWithLight {
    fn update(&mut self, entities: &[crate::world::Entity], delta_time: f32) -> bool {
        const FADE_SPEED: f32 = 5.0;

        if let EffectCenter::Entity(entity_id, position) = &mut self.center
            && let Some(entity) = entities.iter().find(|entity| entity.get_entity_id() == *entity_id)
        {
            let new_position = entity.get_position();
            *position = new_position;
        }

        if !self.gets_deleted && !self.frame_timer.update(delta_time) && !self.repeating {
            self.gets_deleted = true;
        }

        let (target, clamping_function): (f32, fn(f32, f32) -> f32) = match self.gets_deleted {
            true => (0.0, f32::max),
            false => (self.light_intensity, f32::min),
        };

        self.current_light_intensity += (target - self.current_light_intensity) * FADE_SPEED * delta_time;
        self.current_light_intensity = clamping_function(self.current_light_intensity, target);

        !self.gets_deleted || self.current_light_intensity > 0.1
    }

    fn mark_for_deletion(&mut self) {
        self.gets_deleted = true;
    }

    fn register_point_lights(&self, point_light_manager: &mut PointLightManager, camera: &dyn Camera) {
        let frustum = Frustum::new(camera.view_projection_matrix(), true);

        let light_position = self.center.to_position() + self.light_offset;

        if frustum.intersects_sphere(&Sphere::new(light_position, self.current_light_intensity)) {
            point_light_manager.register_fading(
                self.point_light_id,
                light_position,
                self.light_color,
                self.current_light_intensity,
                self.light_intensity,
            )
        }
    }

    fn render(&self, renderer: &mut EffectRenderer, camera: &dyn Camera) {
        if !self.gets_deleted {
            self.effect.render(
                renderer,
                camera,
                &self.frame_timer,
                self.center.to_position() + self.effect_offset,
            );
        }
    }
}

/// Extracted point light parameters from Lua layer definitions.
#[derive(Debug, Clone)]
pub struct PointLightParams {
    pub color: Color,
    pub intensity: f32,
    pub offset_y: f32,
}

/// Classifies effect layers into shader layers (for GPU rendering) and
/// extracted point light parameters.
pub fn classify_layers(layers: &[EffectLayerDef]) -> (Vec<EffectLayerDef>, Vec<PointLightParams>, Option<(String, bool)>) {
    let mut shader_layers = Vec::new();
    let mut point_lights = Vec::new();
    let mut legacy_str = None;

    for layer in layers {
        match layer {
            EffectLayerDef::GroundDecal { .. } | EffectLayerDef::GroundGlow { .. } | EffectLayerDef::Dome { .. } => {
                shader_layers.push(layer.clone());
            }
            EffectLayerDef::PointLight {
                color,
                intensity,
                offset_y,
            } => {
                point_lights.push(PointLightParams {
                    color: *color,
                    intensity: *intensity,
                    offset_y: *offset_y,
                });
            }
            EffectLayerDef::LegacyStr { file, repeating } => {
                legacy_str = Some((file.clone(), *repeating));
            }
        }
    }

    (shader_layers, point_lights, legacy_str)
}

/// A composed skill effect built from Lua-defined layers.
///
/// Handles both shader-based layers (ground decal, dome) and legacy STR
/// effects in a single unified structure.
/// Tile corner positions for terrain-conforming decal rendering.
#[derive(Debug, Clone)]
pub struct TileCorners {
    pub upper_left: Point3<f32>,
    pub upper_right: Point3<f32>,
    pub lower_left: Point3<f32>,
    pub lower_right: Point3<f32>,
}

pub struct ComposedEffect {
    center: EffectCenter,
    shader_layers: Vec<EffectLayerDef>,
    point_light_params: Vec<PointLightParams>,
    point_light_id: PointLightId,
    tile_corners: Vec<TileCorners>,
    legacy_effect: Option<(Arc<Effect>, FrameTimer, bool)>,
    total_time: f32,
    opacity: f32,
    current_light_intensity: f32,
    gets_deleted: bool,
    /// Optional auto-expire duration in seconds. `None` = permanent (until RemoveSkillUnit).
    auto_duration: Option<f32>,
}

impl ComposedEffect {
    /// Creates a new composed effect. The `legacy_effect` is provided pre-loaded
    /// by the caller (since loading requires file I/O through EffectLoader).
    /// `tile_corners` provides terrain-conforming positions for decal rendering.
    pub fn new(
        layers: &[EffectLayerDef],
        center: EffectCenter,
        point_light_id: PointLightId,
        tile_corners: Vec<TileCorners>,
        legacy_effect: Option<(Arc<Effect>, FrameTimer, bool)>,
    ) -> Self {
        let (shader_layers, point_light_params, _legacy_str) = classify_layers(layers);

        Self {
            center,
            shader_layers,
            point_light_params,
            point_light_id,
            tile_corners,
            legacy_effect,
            total_time: 0.0,
            opacity: 0.0,
            current_light_intensity: 0.0,
            gets_deleted: false,
            auto_duration: None,
        }
    }

    /// Set an auto-expire duration. After this many seconds the effect fades out.
    pub fn set_duration(&mut self, duration: f32) {
        self.auto_duration = Some(duration);
    }
}

impl EffectBase for ComposedEffect {
    fn update(&mut self, entities: &[crate::world::Entity], delta_time: f32) -> bool {
        const FADE_SPEED: f32 = 5.0;

        if let EffectCenter::Entity(entity_id, position) = &mut self.center
            && let Some(entity) = entities.iter().find(|entity| entity.get_entity_id() == *entity_id)
        {
            let new_position = entity.get_position();
            *position = new_position;
        }

        self.total_time += delta_time;

        // Auto-expire if duration is set.
        if let Some(duration) = self.auto_duration {
            if self.total_time >= duration {
                self.gets_deleted = true;
            }
        }

        // Update legacy STR effect frame timer.
        if let Some((_, frame_timer, repeating)) = &mut self.legacy_effect {
            if !self.gets_deleted && !frame_timer.update(delta_time) && !*repeating {
                self.gets_deleted = true;
            }
        }

        // Fade opacity in/out.
        let (target_opacity, opacity_clamp): (f32, fn(f32, f32) -> f32) = match self.gets_deleted {
            true => (0.0, f32::max),
            false => (1.0, f32::min),
        };
        self.opacity += (target_opacity - self.opacity) * FADE_SPEED * delta_time;
        self.opacity = opacity_clamp(self.opacity, target_opacity);

        // Fade point light intensity.
        if let Some(params) = self.point_light_params.first() {
            let (target_intensity, intensity_clamp): (f32, fn(f32, f32) -> f32) = match self.gets_deleted {
                true => (0.0, f32::max),
                false => (params.intensity, f32::min),
            };
            self.current_light_intensity += (target_intensity - self.current_light_intensity) * FADE_SPEED * delta_time;
            self.current_light_intensity = intensity_clamp(self.current_light_intensity, target_intensity);
        }

        !self.gets_deleted || self.opacity > 0.01 || self.current_light_intensity > 0.1
    }

    fn mark_for_deletion(&mut self) {
        self.gets_deleted = true;
    }

    fn register_point_lights(&self, point_light_manager: &mut PointLightManager, camera: &dyn Camera) {
        if let Some(params) = self.point_light_params.first() {
            let frustum = Frustum::new(camera.view_projection_matrix(), true);
            let light_position = self.center.to_position() + Vector3::new(0.0, params.offset_y, 0.0);

            if frustum.intersects_sphere(&Sphere::new(light_position, self.current_light_intensity)) {
                point_light_manager.register_fading(
                    self.point_light_id,
                    light_position,
                    params.color,
                    self.current_light_intensity,
                    params.intensity,
                );
            }
        }
    }

    fn render(&self, renderer: &mut EffectRenderer, camera: &dyn Camera) {
        if !self.gets_deleted {
            if let Some((effect, frame_timer, _)) = &self.legacy_effect {
                effect.render(renderer, camera, frame_timer, self.center.to_position());
            }
        }
    }

    fn render_ground_effect(&self, instructions: &mut Vec<GroundEffectInstruction>) {
        if self.opacity <= 0.01 {
            return;
        }

        let position = self.center.to_position();

        for layer in &self.shader_layers {
            match layer {
                EffectLayerDef::GroundDecal {
                    color,
                    border_width,
                    transparency,
                    border_transparency,
                    ..
                } => {
                    for corners in &self.tile_corners {
                        instructions.push(GroundEffectInstruction::Decal {
                            upper_left: corners.upper_left,
                            upper_right: corners.upper_right,
                            lower_left: corners.lower_left,
                            lower_right: corners.lower_right,
                            color: *color,
                            border_width: *border_width,
                            transparency: *transparency,
                            border_transparency: *border_transparency,
                            animation_timer: self.total_time,
                            opacity: self.opacity,
                        });
                    }
                }
                EffectLayerDef::GroundGlow {
                    color,
                    tip_color,
                    height,
                    opacity: glow_opacity,
                    speed,
                } => {
                    for corners in &self.tile_corners {
                        instructions.push(GroundEffectInstruction::Glow {
                            upper_left: corners.upper_left,
                            upper_right: corners.upper_right,
                            lower_left: corners.lower_left,
                            lower_right: corners.lower_right,
                            color: *color,
                            tip_color: *tip_color,
                            height: *height,
                            glow_opacity: *glow_opacity,
                            speed: *speed,
                            animation_timer: self.total_time,
                            opacity: self.opacity,
                        });
                    }
                }
                EffectLayerDef::Dome { color, radius, height } => {
                    instructions.push(GroundEffectInstruction::Dome {
                        position,
                        color: *color,
                        radius: *radius,
                        height: *height,
                        animation_timer: self.total_time,
                        opacity: self.opacity,
                    });
                }
                // PointLight and LegacyStr are handled elsewhere.
                _ => {}
            }
        }
    }
}

/// A camera-facing textured billboard attached to an entity.
pub struct TexturedBillboardEffect {
    center: EffectCenter,
    texture: Arc<Texture>,
    color: Color,
    width: f32,
    height: f32,
    offset_y: f32,
    rotation_speed: f32,
    scale_from: f32,
    scale_to: f32,
    timing: timing::EffectTiming,
    total_time: f32,
    gets_deleted: bool,
}

impl TexturedBillboardEffect {
    pub fn new(
        center: EffectCenter,
        texture: Arc<Texture>,
        color: Color,
        width: f32,
        height: f32,
        offset_y: f32,
        rotation_speed: f32,
        scale_from: f32,
        scale_to: f32,
        timing: timing::EffectTiming,
    ) -> Self {
        Self {
            center,
            texture,
            color,
            width,
            height,
            offset_y,
            rotation_speed,
            scale_from,
            scale_to,
            timing,
            total_time: 0.0,
            gets_deleted: false,
        }
    }
}

impl EffectBase for TexturedBillboardEffect {
    fn update(&mut self, entities: &[crate::world::Entity], delta_time: f32) -> bool {
        if let EffectCenter::Entity(entity_id, position) = &mut self.center
            && let Some(entity) = entities.iter().find(|entity| entity.get_entity_id() == *entity_id)
        {
            *position = entity.get_position();
        }

        self.total_time += delta_time;

        if self.timing.is_finished(self.total_time) {
            self.gets_deleted = true;
        }

        !self.gets_deleted || self.timing.calculate_opacity(self.total_time) > 0.01
    }

    fn mark_for_deletion(&mut self) {
        self.gets_deleted = true;
    }

    fn register_point_lights(&self, _point_light_manager: &mut PointLightManager, _camera: &dyn Camera) {}

    fn render(&self, _renderer: &mut EffectRenderer, _camera: &dyn Camera) {}

    fn render_ground_effect(&self, instructions: &mut Vec<GroundEffectInstruction>) {
        let opacity = self.timing.calculate_opacity(self.total_time);
        if opacity <= 0.01 {
            return;
        }

        let progress = self.timing.calculate_progress(self.total_time);
        let scale = self.scale_from + (self.scale_to - self.scale_from) * progress;
        let rotation = self.total_time * self.rotation_speed;

        let mut pos = self.center.to_position();
        pos.y += self.offset_y;

        instructions.push(GroundEffectInstruction::Billboard {
            position: pos,
            color: self.color,
            texture: self.texture.clone(),
            width: self.width * scale,
            height: self.height * scale,
            rotation,
            opacity,
        });
    }
}

/// A dome/shield that rises up from the ground then fades out.
pub struct RisingShieldEffect {
    center: EffectCenter,
    color: Color,
    radius: f32,
    max_height: f32,
    rise_time: f32,
    duration: f32,
    total_time: f32,
    opacity: f32,
    gets_deleted: bool,
}

impl RisingShieldEffect {
    pub fn new(center: EffectCenter, color: Color, radius: f32, height: f32, rise_time: f32, duration: f32) -> Self {
        Self {
            center,
            color,
            radius,
            max_height: height,
            rise_time,
            duration,
            total_time: 0.0,
            opacity: 0.0,
            gets_deleted: false,
        }
    }
}

impl EffectBase for RisingShieldEffect {
    fn update(&mut self, entities: &[crate::world::Entity], delta_time: f32) -> bool {
        const FADE_SPEED: f32 = 5.0;

        if let EffectCenter::Entity(entity_id, position) = &mut self.center
            && let Some(entity) = entities.iter().find(|entity| entity.get_entity_id() == *entity_id)
        {
            *position = entity.get_position();
        }

        self.total_time += delta_time;

        if self.total_time >= self.duration {
            self.gets_deleted = true;
        }

        let (target, clamp_fn): (f32, fn(f32, f32) -> f32) = match self.gets_deleted {
            true => (0.0, f32::max),
            false => (1.0, f32::min),
        };
        self.opacity += (target - self.opacity) * FADE_SPEED * delta_time;
        self.opacity = clamp_fn(self.opacity, target);

        !self.gets_deleted || self.opacity > 0.01
    }

    fn mark_for_deletion(&mut self) {
        self.gets_deleted = true;
    }

    fn register_point_lights(&self, _point_light_manager: &mut PointLightManager, _camera: &dyn Camera) {}

    fn render(&self, _renderer: &mut EffectRenderer, _camera: &dyn Camera) {}

    fn render_ground_effect(&self, instructions: &mut Vec<GroundEffectInstruction>) {
        if self.opacity <= 0.01 {
            return;
        }

        let base_pos = self.center.to_position();

        // Ease-out rise: fast at start, slows down at the top.
        let rise_t = (self.total_time / self.rise_time).min(1.0);
        let eased = 1.0 - (1.0 - rise_t) * (1.0 - rise_t); // quadratic ease-out
        let current_height = self.max_height * eased;

        // Fade out during last 30% of duration.
        let fade_start = self.duration * 0.7;
        let fade = if self.total_time > fade_start {
            1.0 - ((self.total_time - fade_start) / (self.duration - fade_start)).min(1.0)
        } else {
            1.0
        };

        instructions.push(GroundEffectInstruction::Dome {
            position: base_pos,
            color: self.color,
            radius: self.radius,
            height: current_height,
            animation_timer: self.total_time,
            opacity: self.opacity * fade,
        });
    }
}

/// Flat ring around an entity's feet.
pub struct AuraRingEffect {
    center: EffectCenter,
    color: Color,
    inner_radius: f32,
    outer_radius: f32,
    rotation_speed: f32,
    ring_opacity: f32,
    total_time: f32,
    opacity: f32,
    gets_deleted: bool,
    auto_duration: Option<f32>,
}

impl AuraRingEffect {
    pub fn new(
        center: EffectCenter,
        color: Color,
        inner_radius: f32,
        outer_radius: f32,
        rotation_speed: f32,
        ring_opacity: f32,
        duration: f32,
    ) -> Self {
        Self {
            center,
            color,
            inner_radius,
            outer_radius,
            rotation_speed,
            ring_opacity,
            total_time: 0.0,
            opacity: 0.0,
            gets_deleted: false,
            auto_duration: Some(duration),
        }
    }
}

impl EffectBase for AuraRingEffect {
    fn update(&mut self, entities: &[crate::world::Entity], delta_time: f32) -> bool {
        const FADE_SPEED: f32 = 5.0;

        if let EffectCenter::Entity(entity_id, position) = &mut self.center
            && let Some(entity) = entities.iter().find(|entity| entity.get_entity_id() == *entity_id)
        {
            *position = entity.get_position();
        }

        self.total_time += delta_time;

        if let Some(duration) = self.auto_duration {
            if self.total_time >= duration {
                self.gets_deleted = true;
            }
        }

        let (target, clamp_fn): (f32, fn(f32, f32) -> f32) = match self.gets_deleted {
            true => (0.0, f32::max),
            false => (1.0, f32::min),
        };
        self.opacity += (target - self.opacity) * FADE_SPEED * delta_time;
        self.opacity = clamp_fn(self.opacity, target);

        !self.gets_deleted || self.opacity > 0.01
    }

    fn mark_for_deletion(&mut self) {
        self.gets_deleted = true;
    }

    fn register_point_lights(&self, _point_light_manager: &mut PointLightManager, _camera: &dyn Camera) {}

    fn render(&self, _renderer: &mut EffectRenderer, _camera: &dyn Camera) {}

    fn render_ground_effect(&self, instructions: &mut Vec<GroundEffectInstruction>) {
        if self.opacity <= 0.01 {
            return;
        }

        instructions.push(GroundEffectInstruction::Ring {
            position: self.center.to_position(),
            color: self.color,
            inner_radius: self.inner_radius,
            outer_radius: self.outer_radius,
            rotation_speed: self.rotation_speed,
            ring_opacity: self.ring_opacity,
            animation_timer: self.total_time,
            opacity: self.opacity,
        });
    }
}

/// Glowing spheres that orbit around an entity.
pub struct OrbitingSpheresEffect {
    center: EffectCenter,
    color: Color,
    count: u32,
    orbit_radius: f32,
    sphere_radius: f32,
    height: f32,
    speed: f32,
    total_time: f32,
    opacity: f32,
    gets_deleted: bool,
    auto_duration: Option<f32>,
}

impl OrbitingSpheresEffect {
    pub fn new(
        center: EffectCenter,
        color: Color,
        count: u32,
        orbit_radius: f32,
        sphere_radius: f32,
        height: f32,
        speed: f32,
        duration: f32,
    ) -> Self {
        Self {
            center,
            color,
            count,
            orbit_radius,
            sphere_radius,
            height,
            speed,
            total_time: 0.0,
            opacity: 0.0,
            gets_deleted: false,
            auto_duration: Some(duration),
        }
    }
}

impl EffectBase for OrbitingSpheresEffect {
    fn update(&mut self, entities: &[crate::world::Entity], delta_time: f32) -> bool {
        const FADE_SPEED: f32 = 5.0;

        if let EffectCenter::Entity(entity_id, position) = &mut self.center
            && let Some(entity) = entities.iter().find(|entity| entity.get_entity_id() == *entity_id)
        {
            *position = entity.get_position();
        }

        self.total_time += delta_time;

        if let Some(duration) = self.auto_duration {
            if self.total_time >= duration {
                self.gets_deleted = true;
            }
        }

        let (target, clamp_fn): (f32, fn(f32, f32) -> f32) = match self.gets_deleted {
            true => (0.0, f32::max),
            false => (1.0, f32::min),
        };
        self.opacity += (target - self.opacity) * FADE_SPEED * delta_time;
        self.opacity = clamp_fn(self.opacity, target);

        !self.gets_deleted || self.opacity > 0.01
    }

    fn mark_for_deletion(&mut self) {
        self.gets_deleted = true;
    }

    fn register_point_lights(&self, _point_light_manager: &mut PointLightManager, _camera: &dyn Camera) {}

    fn render(&self, _renderer: &mut EffectRenderer, _camera: &dyn Camera) {}

    fn render_ground_effect(&self, instructions: &mut Vec<GroundEffectInstruction>) {
        if self.opacity <= 0.01 {
            return;
        }

        let base_pos = self.center.to_position();
        let angle_step = std::f32::consts::TAU / self.count as f32;

        for i in 0..self.count {
            let angle = self.total_time * self.speed + angle_step * i as f32;
            // Each sphere also bobs up and down slightly.
            let bob = (self.total_time * 3.0 + i as f32 * 1.5).sin() * 0.5;

            let sphere_pos = Point3::new(
                base_pos.x + angle.cos() * self.orbit_radius,
                base_pos.y + self.height + bob,
                base_pos.z + angle.sin() * self.orbit_radius,
            );

            instructions.push(GroundEffectInstruction::Dome {
                position: sphere_pos,
                color: self.color,
                radius: self.sphere_radius,
                height: self.sphere_radius,
                animation_timer: self.total_time,
                opacity: self.opacity,
            });
        }
    }
}

#[derive(Default)]
pub struct EffectHolder {
    effects: Vec<(Box<dyn EffectBase + Send + Sync>, Option<EntityId>)>,
}

impl EffectHolder {
    pub fn add_effect(&mut self, effect: Box<dyn EffectBase + Send + Sync>) {
        self.effects.push((effect, None));
    }

    pub fn add_unit(&mut self, effect: Box<dyn EffectBase + Send + Sync>, entity_id: EntityId) {
        self.effects.push((effect, Some(entity_id)));
    }

    pub fn remove_unit(&mut self, removed_entity_id: EntityId) {
        self.effects
            .iter_mut()
            .filter(|(_, entity_id)| entity_id.is_some_and(|entity_id| entity_id == removed_entity_id))
            .for_each(|(effect, _)| effect.mark_for_deletion());
    }

    pub fn clear(&mut self) {
        self.effects.clear();
    }

    pub fn update(&mut self, entities: &[crate::world::Entity], delta_time: f32) {
        self.effects.retain_mut(|(effect, _)| effect.update(entities, delta_time));
    }

    pub fn register_point_lights(&self, point_light_manager: &mut PointLightManager, camera: &dyn Camera) {
        self.effects
            .iter()
            .for_each(|(effect, _)| effect.register_point_lights(point_light_manager, camera));
    }

    pub fn render(&self, renderer: &mut EffectRenderer, camera: &dyn Camera) {
        self.effects.iter().for_each(|(effect, _)| effect.render(renderer, camera));
    }

    pub fn render_ground_effects(&self, instructions: &mut Vec<GroundEffectInstruction>) {
        self.effects
            .iter()
            .for_each(|(effect, _)| effect.render_ground_effect(instructions));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn green() -> Color {
        Color::rgba(0.33, 0.86, 0.42, 0.5)
    }

    #[test]
    fn classify_layers_separates_shader_and_point_light() {
        let layers = vec![
            EffectLayerDef::GroundDecal {
                color: green(),
                border_width: 0.06,
                transparency: 0.2,
                border_transparency: 0.7,
                pattern: vec![(0, 0)],
            },
            EffectLayerDef::PointLight {
                color: green(),
                intensity: 40.0,
                offset_y: 6.0,
            },
            EffectLayerDef::Dome {
                color: green(),
                radius: 5.0,
                height: 4.0,
            },
        ];

        let (shader, lights, legacy) = classify_layers(&layers);
        assert_eq!(shader.len(), 2); // GroundDecal + Dome
        assert_eq!(lights.len(), 1);
        assert!(legacy.is_none());
    }

    #[test]
    fn classify_layers_extracts_legacy_str() {
        let layers = vec![
            EffectLayerDef::LegacyStr {
                file: "firewall.str".to_string(),
                repeating: true,
            },
            EffectLayerDef::PointLight {
                color: green(),
                intensity: 60.0,
                offset_y: 6.0,
            },
        ];

        let (shader, lights, legacy) = classify_layers(&layers);
        assert_eq!(shader.len(), 0);
        assert_eq!(lights.len(), 1);
        assert_eq!(legacy, Some(("firewall.str".to_string(), true)));
    }

    #[test]
    fn composed_effect_shader_only_no_legacy() {
        let layers = vec![
            EffectLayerDef::GroundDecal {
                color: green(),
                border_width: 0.06,
                transparency: 0.2,
                border_transparency: 0.7,
                pattern: vec![(0, 0)],
            },
            EffectLayerDef::Dome {
                color: green(),
                radius: 5.0,
                height: 4.0,
            },
        ];

        let effect = ComposedEffect::new(
            &layers,
            EffectCenter::Position(Point3::new(0.0, 0.0, 0.0)),
            PointLightId::new(1),
            Vec::new(),
            None,
        );

        assert!(effect.legacy_effect.is_none());
        assert_eq!(effect.shader_layers.len(), 2);
    }

    #[test]
    fn composed_effect_extracts_point_light() {
        let layers = vec![EffectLayerDef::PointLight {
            color: Color::rgba(0.33, 0.86, 0.42, 1.0),
            intensity: 40.0,
            offset_y: 6.0,
        }];

        let effect = ComposedEffect::new(
            &layers,
            EffectCenter::Position(Point3::new(0.0, 0.0, 0.0)),
            PointLightId::new(1),
            Vec::new(),
            None,
        );

        assert_eq!(effect.point_light_params.len(), 1);
        assert!((effect.point_light_params[0].intensity - 40.0).abs() < 0.01);
        assert!((effect.point_light_params[0].offset_y - 6.0).abs() < 0.01);
    }

    #[test]
    fn render_ground_effect_instruction_count() {
        let layers = vec![
            EffectLayerDef::GroundDecal {
                color: green(),
                border_width: 0.06,
                transparency: 0.2,
                border_transparency: 0.7,
                pattern: vec![(0, 0)],
            },
            EffectLayerDef::Dome {
                color: green(),
                radius: 5.0,
                height: 4.0,
            },
            EffectLayerDef::PointLight {
                color: green(),
                intensity: 40.0,
                offset_y: 6.0,
            },
        ];

        let test_corners = vec![TileCorners {
            upper_left: Point3::new(10.0, 5.0, 10.0),
            upper_right: Point3::new(15.0, 5.0, 10.0),
            lower_left: Point3::new(10.0, 5.0, 15.0),
            lower_right: Point3::new(15.0, 5.0, 15.0),
        }];

        let mut effect = ComposedEffect::new(
            &layers,
            EffectCenter::Position(Point3::new(10.0, 5.0, 10.0)),
            PointLightId::new(1),
            test_corners,
            None,
        );

        // Force opacity to 1.0 for testing.
        effect.opacity = 1.0;

        let mut instructions = Vec::new();
        effect.render_ground_effect(&mut instructions);

        // Should produce 2 instructions (decal + dome), not 3 (point light is skipped).
        assert_eq!(instructions.len(), 2);
    }

    #[test]
    fn render_ground_effect_skips_when_invisible() {
        let layers = vec![EffectLayerDef::GroundDecal {
            color: green(),
            border_width: 0.06,
            transparency: 0.2,
            border_transparency: 0.7,
            pattern: vec![(0, 0)],
        }];

        let effect = ComposedEffect::new(
            &layers,
            EffectCenter::Position(Point3::new(0.0, 0.0, 0.0)),
            PointLightId::new(1),
            Vec::new(),
            None,
        );

        // opacity starts at 0.0
        let mut instructions = Vec::new();
        effect.render_ground_effect(&mut instructions);
        assert_eq!(instructions.len(), 0);
    }

    #[test]
    fn deletion_fades_opacity() {
        let layers = vec![EffectLayerDef::GroundDecal {
            color: green(),
            border_width: 0.06,
            transparency: 0.2,
            border_transparency: 0.7,
            pattern: vec![(0, 0)],
        }];

        let mut effect = ComposedEffect::new(
            &layers,
            EffectCenter::Position(Point3::new(0.0, 0.0, 0.0)),
            PointLightId::new(1),
            Vec::new(),
            None,
        );

        // Simulate fade-in.
        for _ in 0..100 {
            effect.update(&[], 0.016);
        }
        assert!(effect.opacity > 0.9);

        // Mark for deletion and simulate fade-out.
        effect.mark_for_deletion();
        for _ in 0..100 {
            effect.update(&[], 0.016);
        }
        assert!(effect.opacity < 0.02);
    }
}
